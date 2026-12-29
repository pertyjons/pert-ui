//! Requests to the host about native windows, and what became of them.

use crate::{
    ReadSignal,
    runtime::{
        EventContext, Runtime, RuntimeError, Shared, WidgetId,
        native_windows::{
            DetachedClosePolicy, NativeWindowId, NativeWindowOptions, WindowError,
            movement::{ReturnFailure, permitted},
        },
    },
    signal::ReceiptStatus,
};
use std::rc::Rc;

/// Observable terminal result of a queued presentation operation.
#[derive(Clone, Debug, PartialEq)]
pub enum PresentationStatus {
    /// The host has not completed resource preparation/admission.
    Pending,
    /// Presentation now occupies this validated root.
    Presented(NativeWindowId),
    /// Native activation was requested, without an acknowledgement from the OS.
    ActivationRequested(NativeWindowId),
    /// Existing-window activation is unsupported by the native backend.
    ActivationUnsupported(NativeWindowId),
    /// The host accepted a close request and applied its configured policy.
    Closed,
    /// The host rejected closing, or the window uses KeepOpen policy.
    CloseRejected,
    /// The operation failed; prior successful editing cleanup is not rolled back.
    Failed(WindowError),
}
/// UI-local receipt for one native presentation request.
///
/// [`Self::status`] reads the owned status, which stays readable after runtime
/// shutdown: a request the shutdown discarded reports
/// `Failed(WindowError::Cancelled)`. [`Self::status_binding`] mirrors it as a
/// binding, so a component observes completion without polling while the
/// runtime lives. Retaining a receipt retains neither the request nor the
/// runtime.
///
/// Receipts compare equal when they report the same request: clones of one
/// receipt are equal, and two requests are different even when they end in the
/// same status. A signal holding the latest receipt therefore notifies its
/// readers for every new request.
#[derive(Clone, Eq, PartialEq)]
#[must_use = "the receipt is the only report of the request's result unless the host reports \
              window errors itself"]
pub struct PresentationReceipt {
    status: ReceiptStatus<PresentationStatus>,
}
crate::signal::show_status!(PresentationReceipt);
impl PresentationReceipt {
    /// Pending or the retained terminal result, readable after shutdown.
    /// Reading creates no subscription or timer.
    #[must_use]
    pub fn status(&self) -> PresentationStatus {
        self.status.get()
    }
    /// The same status as a binding, so a component that reads it during
    /// update is invalidated when the request completes. Like every binding it
    /// reads `Err(RuntimeError::Closed)` after runtime shutdown; use
    /// [`Self::status`] then.
    pub fn status_binding(&self) -> ReadSignal<PresentationStatus> {
        self.status.binding()
    }
}
/// A native operation requested from a component or ordinary application action.
#[derive(Clone, Debug)]
pub enum PresentationAction {
    /// Detach the exact mounted view after preparing a native window and surface.
    Detach {
        /// Stable view incarnation retaining its lifetime owner.
        view: WidgetId,
        /// Validated native options.
        options: NativeWindowOptions,
    },
    /// Return the detached root to its original lifetime owner.
    Redock(NativeWindowId),
    /// Request access to an existing native window without duplicating content.
    Activate(NativeWindowId),
    /// Ask the host close/save policy before destroying any native resource.
    Close(NativeWindowId),
    /// Show `title` as the native title of an open window, for a view whose
    /// title changed after its window opened. Requests for one window
    /// coalesce while queued, so the host applies only the latest title. The
    /// host completes it with [`PresentationStatus::Presented`] once the title
    /// is applied. The window's [`NativeWindowOptions`] keep the title it
    /// opened with.
    Retitle {
        /// The open window to retitle.
        window: NativeWindowId,
        /// The new nonblank title.
        title: String,
    },
}
/// Queued operation for a native host. Dropping an unfinished request cancels it.
/// Hosts must prepare resources before committing movement and report the actual
/// result. The default App consumes these automatically on the UI thread.
#[must_use = "dropping an unfinished request cancels it"]
pub struct PresentationRequest {
    action: PresentationAction,
    state: Option<ReceiptStatus<PresentationStatus>>,
}
/// Shows the requested action and whether the request is still unfinished.
impl std::fmt::Debug for PresentationRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresentationRequest")
            .field("action", &self.action)
            .field("pending", &self.state.is_some())
            .finish()
    }
}
impl PresentationRequest {
    /// Requested operation and stable target identities.
    pub fn action(&self) -> &PresentationAction {
        &self.action
    }
    /// Completes a native operation with the actual result. Pending is rejected.
    /// Binding observers are invalidated automatically. Do not report success
    /// before committing runtime movement or claim observed OS activation.
    ///
    /// # Errors
    /// Returns [`RuntimeError::StalePresentation`] for
    /// [`PresentationStatus::Pending`], which cancels the request.
    pub fn complete(mut self, status: PresentationStatus) -> Result<(), RuntimeError> {
        if status == PresentationStatus::Pending {
            return Err(RuntimeError::StalePresentation);
        }
        if let Some(state) = self.state.take() {
            state.set(status);
        }
        Ok(())
    }
}
impl Drop for PresentationRequest {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            // The owned status records the cancellation even after shutdown,
            // when the binding's observers are already detached.
            state.set(PresentationStatus::Failed(WindowError::Cancelled));
        }
    }
}
/// Queues a retitle of `window`, or gives a retitle still queued for it the
/// new title.
fn queue_title(
    shared: &Rc<Shared>,
    window: &NativeWindowId,
    title: String,
) -> Result<PresentationReceipt, RuntimeError> {
    if title.trim().is_empty() {
        return Err(RuntimeError::EmptyWindowTitle);
    }
    open(shared, window)?;
    shared.writable()?;
    for request in shared.presentation_requests.borrow_mut().iter_mut() {
        if let PresentationAction::Retitle {
            window: queued,
            title: queued_title,
        } = &mut request.action
            && *queued == *window
            && let Some(status) = &request.state
        {
            window.0.title.replace(Some(title.clone()));
            *queued_title = title;
            let status = status.clone();
            return Ok(PresentationReceipt { status });
        }
    }
    let action = PresentationAction::Retitle {
        window: window.clone(),
        title: title.clone(),
    };
    let receipt = enqueue(shared, action)?;
    window.0.title.replace(Some(title));
    Ok(receipt)
}
/// Refuses a window that is closed or another runtime's.
fn open(shared: &Shared, window: &NativeWindowId) -> Result<(), RuntimeError> {
    if shared.has_window(window) {
        Ok(())
    } else {
        Err(RuntimeError::Unmounted)
    }
}
fn enqueue(
    shared: &Rc<Shared>,
    action: PresentationAction,
) -> Result<PresentationReceipt, RuntimeError> {
    shared.writable()?;
    if shared.presentation_requests.borrow().len() >= Runtime::MAX_WINDOW_REQUESTS {
        return Err(RuntimeError::WindowRequestFull);
    }
    let status = ReceiptStatus::new(shared.clone(), PresentationStatus::Pending);
    shared
        .presentation_requests
        .borrow_mut()
        .push(PresentationRequest {
            action,
            state: Some(status.clone()),
        });
    Ok(PresentationReceipt { status })
}

impl Runtime {
    /// Queues native activation of a mounted presentation root on behalf of a
    /// runtime operation, such as a reveal into another window.
    pub(in crate::runtime) fn request_window_activation(
        &self,
        window: &NativeWindowId,
    ) -> Result<PresentationReceipt, RuntimeError> {
        open(&self.shared, window)?;
        enqueue(&self.shared, PresentationAction::Activate(window.clone()))
    }

    /// Maximum number of native presentation requests waiting for the host.
    ///
    /// One queue holds every detach, re-dock, close, activation and retitle
    /// request, from
    /// [`Self::request_detach`], [`Self::request_redock`], [`Self::request_close`],
    /// [`Self::request_window_title`] and the [`EventContext`] methods [`EventContext::detach_view`],
    /// [`EventContext::redock_window`], [`EventContext::close_window`],
    /// [`EventContext::activate_window`] and [`EventContext::set_window_title`].
    /// A request beyond it is refused with
    /// [`RuntimeError::WindowRequestFull`] without being queued; taking the
    /// requests with
    /// [`HostIntegration::take_presentation_requests`](crate::host::HostIntegration::take_presentation_requests) frees the queue.
    pub const MAX_WINDOW_REQUESTS: usize = 64;

    /// Queues a native detach; the default App prepares resources before movement.
    /// Observe the receipt for typed native/cleanup
    /// failures. Headless hosts consume
    /// [`HostIntegration::take_presentation_requests`](crate::host::HostIntegration::take_presentation_requests).
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `ForeignRuntime` or `Unmounted` for a foreign or unmounted view; `Hidden` for a
    /// hidden view; `NotDetachable` when its description forbids its own window;
    /// `ModalBlocked` when the subtree holds an open modal dialog; and
    /// [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued.
    pub fn request_detach(
        &self,
        view: &WidgetId,
        options: NativeWindowOptions,
    ) -> Result<PresentationReceipt, RuntimeError> {
        self.check(view)?;
        permitted(view)?;
        self.validate_move(view)?;
        enqueue(
            &self.shared,
            PresentationAction::Detach {
                view: view.clone(),
                options,
            },
        )
    }

    /// Queues return to the original owner; failure leaves the detached root open.
    ///
    /// # Errors
    /// Returns `Unmounted` for a window identity that is not an available presentation
    /// root, [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued.
    pub fn request_redock(
        &self,
        window: &NativeWindowId,
    ) -> Result<PresentationReceipt, RuntimeError> {
        open(&self.shared, window)?;
        enqueue(&self.shared, PresentationAction::Redock(window.clone()))
    }

    // Documented on `crate::host::HostIntegration::take_presentation_requests`.
    pub(crate) fn take_presentation_requests(
        &self,
    ) -> Result<Vec<PresentationRequest>, RuntimeError> {
        self.shared.writable()?;
        Ok(std::mem::take(
            &mut *self.shared.presentation_requests.borrow_mut(),
        ))
    }

    /// Requests close/save admission. The main window asks for application exit;
    /// detached windows use their configured close policy after acceptance.
    ///
    /// The request reaches the host through
    /// [`HostIntegration::take_presentation_requests`](crate::host::HostIntegration::take_presentation_requests)
    /// as [`PresentationAction::Close`]. The facade's `App` admits it with its
    /// close policy; a host other than `App` completes it in these steps:
    ///
    /// 1. take the `Close` request;
    /// 2. run its own admission, in `App::on_close`'s order: release focus in
    ///    every window the close would discard (the detached window's own, or
    ///    every window for the main window) with
    ///    [`HostIntegration::clear_focus`](crate::host::HostIntegration::clear_focus),
    ///    flush them, run its policy, and on a synchronous refusal focus the
    ///    released components again;
    /// 3. on a refusal, complete the request with
    ///    [`PresentationStatus::CloseRejected`]; on an error, with
    ///    [`PresentationStatus::Failed`] and the error as a [`WindowError`];
    /// 4. on a deferred decision, keep the request and read the decision
    ///    signal with [`Self::read_signal`] after each flush; when its window
    ///    is gone before a decision arrives, drop the request, so it reports
    ///    `Failed(WindowError::Cancelled)`, as `App` does;
    /// 5. on acceptance of the main window, end the application;
    /// 6. on acceptance of a detached window, select it and call
    ///    [`HostIntegration::close_detached_window`](crate::host::HostIntegration::close_detached_window),
    ///    which may still answer
    ///    `CloseRejected` under [`DetachedClosePolicy::KeepOpen`];
    /// 7. complete the request with the resulting status.
    ///
    /// # Errors
    /// Returns `Unmounted` for a window identity that is not an available presentation
    /// root, [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued.
    pub fn request_close(
        &self,
        window: &NativeWindowId,
    ) -> Result<PresentationReceipt, RuntimeError> {
        open(&self.shared, window)?;
        enqueue(&self.shared, PresentationAction::Close(window.clone()))
    }

    /// Queues `title` as the native title of the open window `window`, with the
    /// coalescing and errors of [`EventContext::set_window_title`], for
    /// application code outside a component, such as a main window title that
    /// names the open document.
    ///
    /// # Errors
    /// Returns [`RuntimeError::EmptyWindowTitle`] for a blank title, `Unmounted`
    /// for a window identity that is not an available presentation root,
    /// [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown,
    /// the phase errors of [`Self::request_close`], and
    /// [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull)
    /// when [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued and
    /// none of them retitles this window.
    pub fn request_window_title(
        &self,
        window: &NativeWindowId,
        title: impl Into<String>,
    ) -> Result<PresentationReceipt, RuntimeError> {
        queue_title(&self.shared, window, title.into())
    }

    // Documented on `crate::host::HostIntegration::detached_close_refusal`.
    pub(crate) fn detached_close_refusal(&self) -> Option<RuntimeError> {
        let view = self.detached_view()?;
        if self.native_window_options()?.closing_policy() != DetachedClosePolicy::Redock {
            return None;
        }
        self.validate_move(&view)
            .and_then(|()| self.admit_return(&view, &self.return_destination(&view)))
            .err()
    }

    // Documented on `crate::host::HostIntegration::close_detached_window`.
    pub(crate) fn close_detached_window(&mut self) -> Result<PresentationStatus, RuntimeError> {
        let policy = self
            .native_window_options()
            .ok_or(RuntimeError::NotDetached)?
            .closing_policy();
        match policy {
            DetachedClosePolicy::Redock => match self.return_view(&self.current_window()) {
                Ok(()) => {}
                Err(ReturnFailure::Refused(error)) => {
                    return Ok(PresentationStatus::Failed(error.into()));
                }
                Err(ReturnFailure::Failed(error)) => return Err(error),
            },
            DetachedClosePolicy::RemoveView => {
                let view = self.detached_view().ok_or(RuntimeError::NotDetached)?;
                self.unmount(&view)?;
            }
            DetachedClosePolicy::KeepOpen => return Ok(PresentationStatus::CloseRejected),
        }
        Ok(PresentationStatus::Closed)
    }

    // Documented on `crate::host::HostIntegration::has_presentation_requests`.
    pub(crate) fn has_presentation_requests(&self) -> bool {
        !self.shared.presentation_requests.borrow().is_empty()
    }
}

impl EventContext {
    /// Window receiving this component event, independent of lifetime ownership.
    pub fn native_window(&self) -> NativeWindowId {
        NativeWindowId(self.node.window())
    }
    /// Queues detachment of a retained view. Its lifetime owner is unchanged.
    /// Observe the receipt for native failure; no GPU work runs inside the callback.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` or `Unmounted` for a foreign or unmounted view,
    /// `NotDetachable` when its description forbids its own window,
    /// [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued. Hidden views and modal
    /// subtrees are refused later, through the receipt.
    pub fn detach_view(
        &self,
        view: &WidgetId,
        options: NativeWindowOptions,
    ) -> Result<PresentationReceipt, RuntimeError> {
        self.node.shared.check_same(&view.0.shared)?;
        if !view.0.mounted.get() {
            return Err(RuntimeError::Unmounted);
        }
        permitted(view)?;
        enqueue(
            &self.node.shared,
            PresentationAction::Detach {
                view: view.clone(),
                options,
            },
        )
    }
    /// Requests host close/save admission for this native window. The main window
    /// requests application exit; detached windows apply their configured policy.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued.
    pub fn close_window(&self) -> Result<PresentationReceipt, RuntimeError> {
        enqueue(
            &self.node.shared,
            PresentationAction::Close(self.native_window()),
        )
    }
    /// Queues return of this event's detached window to its original owner.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued. A window that is not
    /// detached is refused later, through the receipt.
    pub fn redock_window(&self) -> Result<PresentationReceipt, RuntimeError> {
        enqueue(
            &self.node.shared,
            PresentationAction::Redock(self.native_window()),
        )
    }
    /// Queues `title` as the native title of the open window `window`, such as
    /// a detached view whose title changed. A request still queued for the
    /// same window takes the new title instead of queuing another, and the
    /// returned receipt observes that request. Tabs and tool windows call this
    /// for their detached views; an application can call it for its own.
    ///
    /// # Errors
    /// Returns [`RuntimeError::EmptyWindowTitle`] for a blank title, `Unmounted`
    /// for a window identity that is not a mounted presentation root of this
    /// runtime, [`RuntimeError::Closed`](crate::RuntimeError::Closed) after
    /// shutdown, `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside
    /// that phase, and [`RuntimeError::WindowRequestFull`] when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued and none of
    /// them retitles this window.
    pub fn set_window_title(
        &self,
        window: &NativeWindowId,
        title: impl Into<String>,
    ) -> Result<PresentationReceipt, RuntimeError> {
        queue_title(&self.node.shared, window, title.into())
    }
    /// Requests native access without assuming OS focus or restoration succeeds.
    ///
    /// # Errors
    /// Returns `Unmounted` for a window identity that is not a mounted presentation root of
    /// this runtime, [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown,
    /// and `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::WindowRequestFull`](crate::RuntimeError::WindowRequestFull) when
    /// [`Runtime::MAX_WINDOW_REQUESTS`] requests are already queued.
    pub fn activate_window(
        &self,
        window: &NativeWindowId,
    ) -> Result<PresentationReceipt, RuntimeError> {
        open(&self.node.shared, window)?;
        enqueue(
            &self.node.shared,
            PresentationAction::Activate(window.clone()),
        )
    }
}
