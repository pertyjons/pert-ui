//! Local parameter bindings of every family and their authoritative owners.
//!
//! Opt-in host notifications with retained delivery failures live in
//! `delivery`, the family-tagged wrappers in `erased` and external commit
//! acknowledgement in `remote`.
mod delivery;
mod erased;
mod host;
pub(crate) mod remote;
mod session;

pub use delivery::{
    DeliveryError, DeliveryMonitor, DeliveryResolution, DeliverySnapshot, DeliveryStatus,
    PreviewEvent, SinkError, SinkErrorKind, TerminalEvent,
};
use delivery::{Registration, Tracked};
pub use erased::{
    AnyDeliveryMonitor, AnyParameter, AnyParameterHost, AnyPreviewEvent, AnyTerminalEvent,
};

pub use host::ParameterHost;
pub use session::EditSession;

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use crate::{
    AnyParameterSnapshot, AnySpec, AnyValue, ChoiceId, EditError, EditOutcome, EditSequence,
    EditSource, EditToken, EventContext, EventKind, EventStatus, ParameterFamily, ParameterId,
    ParameterSnapshot, ParameterSpec, ParameterState, ParameterValue, PreviewOutcome,
    ProfileOperation, ReadSignal, Revision, Runtime, RuntimeError, Signal, runtime::Shared,
    tooling::profiling::Span,
};

/// A parameter binding refused an operation: its edit protocol, its family or
/// its host delivery.
///
/// This is a leaf error. Binding operations return
/// [`RuntimeError`], which holds it as [`RuntimeError::Binding`]; the runtime's
/// own refusals, such as [`RuntimeError::WriteDuringDelivery`] inside a delivery
/// callback or [`RuntimeError::Closed`], stay other `RuntimeError` variants. A
/// failure therefore has one form: a control can treat `RuntimeError::Binding`
/// as a refused edit it reports locally and every other variant as a failure of
/// the component.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{
///     AnySpec, AnyValue, BindingError, ParameterFamily, ParameterId, ParameterSpec, Runtime,
///     RuntimeError,
/// };
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let spec = AnySpec::from(ParameterSpec::new("Gain", 0.0, 1.0, 0.5)?);
/// let (_parameter, host) = ui.parameter_any(ParameterId::new(1, 1, "gain")?, spec)?;
/// assert_eq!(
///     host.write_base(AnyValue::from(true)),
///     Err(RuntimeError::Binding(BindingError::KindMismatch {
///         expected: ParameterFamily::Continuous,
///         found: ParameterFamily::Boolean,
///     }))
/// );
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// It is `Clone` but not `Copy`: [`Self::Edit`] can carry a choice identity.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum BindingError {
    /// The parameter edit protocol rejected the operation.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// This complete parameter incarnation was already registered in this runtime.
    #[error("parameter incarnation was already registered")]
    DuplicateParameter,
    /// An erased value or specification belongs to another family. Nothing changed.
    #[error("expected a {expected} parameter value, found {found}")]
    KindMismatch {
        /// The family of the parameter.
        expected: ParameterFamily,
        /// The family that was supplied.
        found: ParameterFamily,
    },
    /// Host notification registration or recovery rejected the operation.
    #[error(transparent)]
    Delivery(#[from] DeliveryError),
}

struct Inner<T: ParameterValue> {
    /// The external authority that decides commits, if one does.
    remote: Option<Rc<remote::RemoteState<T>>>,
    shared: Rc<Shared>,
    this: Weak<Inner<T>>,
    id: ParameterId,
    state: RefCell<ParameterState<T>>,
    snapshot: Signal<ParameterSnapshot<T>>,
    status: Signal<DeliveryStatus>,
    registration: RefCell<Option<Registration<T>>>,
    tracked: RefCell<Option<Tracked<T>>>,
    deferred: RefCell<Option<TerminalEvent<T>>>,
}

/// How an operation on a parameter reads in the event history.
trait OperationStatus {
    fn status(&self) -> EventStatus {
        EventStatus::Succeeded
    }
}
impl OperationStatus for () {}
impl OperationStatus for EditToken {}
impl OperationStatus for PreviewOutcome {}
impl<T> OperationStatus for EditOutcome<T> {
    fn status(&self) -> EventStatus {
        match self {
            Self::Committed { .. } | Self::Submitted { .. } => EventStatus::Succeeded,
            Self::Cancelled => EventStatus::Cancelled,
            Self::Rejected(error) => EventStatus::Failed(error.to_string()),
            // `EditOutcome` is non-exhaustive; its documented reading of an
            // unknown outcome is a terminal result that did not commit.
            _ => EventStatus::Cancelled,
        }
    }
}
impl<R: OperationStatus> OperationStatus for Result<R, EditError> {
    fn status(&self) -> EventStatus {
        match self {
            Ok(value) => value.status(),
            Err(error) => EventStatus::Failed(error.to_string()),
        }
    }
}

/// Read-only registry view kept weakly by the runtime, not by adapters, UI or workers.
pub(crate) trait Registered {
    fn inspect(&self) -> crate::ParameterInspection;
    fn shut_down(&self);
}

/// A parameter whose terminal notification waits for the next safe point.
pub(crate) trait Deferred {
    fn dispatch_deferred(&self);
    fn pending(&self) -> bool;
}

impl<T: ParameterValue> Registered for Inner<T> {
    fn inspect(&self) -> crate::ParameterInspection {
        let state = self.state.borrow();
        crate::ParameterInspection {
            id: self.id.clone(),
            parameter: AnyParameterSnapshot::new(state.spec().clone(), self.current_snapshot()),
            delivery: self.delivery_status(),
        }
    }
    fn shut_down(&self) {
        self.remove_and_release();
    }
}

impl<T: ParameterValue> Deferred for Inner<T> {
    fn dispatch_deferred(&self) {
        let event = self.deferred.borrow_mut().take();
        if let Some(event) = event {
            self.deliver_terminal(event);
        }
    }
    fn pending(&self) -> bool {
        self.deferred.borrow().is_some()
    }
}

impl<T: ParameterValue> Inner<T> {
    /// Whether an external authority decides commits and cannot be reached.
    fn disconnected(&self) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|remote| !remote.connected.get())
    }
    /// The value of `token`'s edit while an external authority decides it.
    fn submitted(&self, token: &EditToken) -> Option<T> {
        self.remote.as_ref()?.submitted(token)
    }
    fn is_editing(&self) -> bool {
        self.state.borrow().snapshot().edit_source.is_some()
    }
    fn current_snapshot(&self) -> ParameterSnapshot<T> {
        let mut snapshot = self.state.borrow().snapshot();
        snapshot.available &= !self.disconnected();
        snapshot
    }
    fn publish(&self) {
        let snapshot = self.current_snapshot();
        // Library-owned values: equality and drop run no user code, and callers
        // never receive a Ref into this cell, so publication cannot fail.
        self.snapshot.publish_trusted(snapshot);
    }
    /// Times `operation` until the returned span drops.
    fn time(&self, operation: ProfileOperation) -> Option<Span> {
        self.shared.profiler.span(operation, None, "")
    }
    fn record(&self, kind: EventKind, status: impl FnOnce() -> EventStatus) {
        self.shared.record(kind, None, Some(&self.id), status);
    }
    /// Passes `result` on, and records it when the operation was refused.
    fn admitted<R, E: std::fmt::Display>(
        &self,
        kind: EventKind,
        result: Result<R, E>,
    ) -> Result<R, E> {
        result.inspect_err(|error| self.record(kind, || EventStatus::Failed(error.to_string())))
    }
    fn change<R: OperationStatus>(
        &self,
        kind: EventKind,
        change: impl FnOnce(&mut ParameterState<T>) -> Result<R, EditError>,
    ) -> Result<R, RuntimeError> {
        self.admitted(kind, self.shared.writable())?;
        Ok(self.apply(kind, change)?)
    }
    /// Makes one transition in any phase: publishes it, records it, and
    /// reports the edit it ended.
    fn apply<R: OperationStatus>(
        &self,
        kind: EventKind,
        change: impl FnOnce(&mut ParameterState<T>) -> Result<R, EditError>,
    ) -> Result<R, EditError> {
        // A queued notification for an earlier edit is delivered first.
        self.dispatch_deferred();
        let result = change(&mut self.state.borrow_mut());
        self.publish();
        self.record(kind, || result.status());
        let terminal = self.take_terminal();
        if let Some(remote) = &self.remote {
            remote.synchronize(self);
        }
        if let Some(event) = terminal {
            self.deliver_terminal(event);
        }
        result
    }
    /// Changes what is known of the edit `token` names, while it is tracked.
    fn track<R>(&self, token: &EditToken, change: impl FnOnce(&mut Tracked<T>) -> R) -> Option<R> {
        let mut tracked = self.tracked.borrow_mut();
        let tracked = tracked.as_mut().filter(|tracked| tracked.token == *token)?;
        Some(change(tracked))
    }
    /// Releases the active edit's facts once its outcome is known.
    fn take_terminal(&self) -> Option<TerminalEvent<T>> {
        let outcome = {
            let tracked = self.tracked.borrow();
            let token = &tracked.as_ref()?.token;
            self.state.borrow().outcome(token).ok().flatten()?
        };
        let tracked = self.tracked.borrow_mut().take()?;
        Some(TerminalEvent {
            token: tracked.token,
            begin_revision: tracked.begin_revision,
            begin_value: tracked.begin_value,
            last_preview_sequence: tracked.last_preview,
            commit_sequence: tracked.commit_sequence,
            outcome,
            state: self.current_snapshot(),
        })
    }
    /// Removes the incarnation, reporting an edit that ends with it, and then
    /// releases the sinks.
    fn remove_and_release(&self) {
        if let Some(remote) = &self.remote {
            remote.retire();
        }
        let removed = self.apply(EventKind::ParameterRemoved, |state| {
            state.remove();
            Ok(())
        });
        debug_assert!(removed.is_ok(), "removal is never refused");
        self.release();
    }
}

/// UI-local editable binding for canonical values of family `T`.
///
/// Created with its [`ParameterHost`] by [`Runtime::parameter`]. Clones share one
/// local state. Controls read [`Self::snapshot`] and begin gestures in an event
/// context; they cannot perform authoritative external writes. Built-in and
/// custom controls use the same public session, snapshot and
/// [`Self::delivery_status`] interfaces. This handle is not `Send`/`Sync`; there
/// is no worker or callback-safe bridge.
///
/// Operations of a binding, its host and its sessions return [`RuntimeError`].
/// Each operation that changes state first checks the runtime; their `# Errors`
/// sections call that check's failures *a runtime phase error*:
/// [`RuntimeError::Closed`] after shutdown, or
/// [`RuntimeError::WriteDuringUpdate`], `WriteDuringLayout`,
/// `WriteDuringPaint`, `WriteDuringInspection` or `WriteDuringDelivery` from
/// inside that phase, including `WriteDuringDelivery` inside any host sink.
/// A phase error changes nothing. The edit, delivery and family refusals the
/// sections name arrive as [`RuntimeError::Binding`]: an [`EditError`] as
/// [`BindingError::Edit`], a [`DeliveryError`] as [`BindingError::Delivery`].
/// A control can therefore tell a refused edit, which it reports itself, from
/// any other runtime failure.
///
/// The handle stays on the UI thread; moving it to another thread does not
/// compile:
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{ParameterId, ParameterSpec, Runtime};
/// let runtime = Runtime::with_fonts(pert_ui::FontSource::none());
/// let (parameter, _host) = runtime
///     .parameter(ParameterId::new(1, 1, "gain").unwrap(), ParameterSpec::new("Gain", 0.0, 1.0, 0.5).unwrap())
///     .unwrap();
/// std::thread::spawn(move || drop(parameter));
/// ```
pub struct Parameter<T: ParameterValue> {
    inner: Rc<Inner<T>>,
}

/// Shows the identity only; reading the state needs a live runtime, so use
/// [`Parameter::snapshot`] for values.
impl<T: ParameterValue> core::fmt::Debug for Parameter<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Parameter")
            .field("id", &self.inner.id)
            .finish_non_exhaustive()
    }
}

impl<T: ParameterValue> Clone for Parameter<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: ParameterValue> Parameter<T> {
    /// Returns the complete immutable host-assigned identity.
    pub fn id(&self) -> &ParameterId {
        &self.inner.id
    }

    /// Returns a read-only observable snapshot of base, preview and effective values.
    ///
    /// The returned signal is live: it is not a copy taken now. Each `get()` or
    /// `with()` captures the snapshot current at that read, so a signal kept from
    /// before an edit reads the value after it. Call `get()` at once to keep a
    /// point-in-time [`ParameterSnapshot`]. [`AnyParameter::snapshot`] differs:
    /// it returns an owned copy.
    ///
    /// Metadata replacements advance its revision too. Read this binding through
    /// the update context to invalidate only dependent controls automatically.
    #[must_use]
    pub fn snapshot(&self) -> ReadSignal<ParameterSnapshot<T>> {
        self.inner.snapshot.read_only()
    }

    /// Returns the read-only delivery health, [`DeliveryStatus::Unobserved`]
    /// unless the host registered a terminal sink.
    ///
    /// Every built-in parameter control observes [`DeliveryStatus::Faulted`] to
    /// stop interaction and show itself disabled; begins are refused while it
    /// lasts. Custom controls read the same signal.
    #[must_use]
    pub fn delivery_status(&self) -> ReadSignal<DeliveryStatus> {
        self.inner.status.read_only()
    }

    /// Clones the current specification. Observe the snapshot revision for changes.
    ///
    /// # Errors
    /// Returns `Closed` after the runtime is dropped.
    pub fn spec(&self) -> Result<ParameterSpec<T>, RuntimeError> {
        self.inner.shared.readable()?;
        Ok(self.inner.state.borrow().spec().clone())
    }

    /// Begins editing the currently observed base revision in this component event.
    ///
    /// Retain the returned guard for the gesture. Dropping it cancels unfinished
    /// work and releases its receipt; context loss cancels even if it is retained.
    /// A terminal notification caused by context loss or a dropped session is
    /// delivered at the next safe point: the next operation on this parameter or
    /// the next flush, which [`Runtime::next_deadline`] reports as due at once.
    ///
    /// # Errors
    /// Returns [`RuntimeError::ForeignRuntime`] for a context of another
    /// runtime; a runtime phase error (see [`Parameter`]); [`EditError::Unavailable`] for a
    /// removed parameter or a disconnected remote one;
    /// [`DeliveryError::Faulted`] while a delivery fault is retained; and the
    /// admission refusals of [`ParameterState::begin`]: [`EditError::ReadOnly`],
    /// [`EditError::StaleRevision`] when `expected` is not the current
    /// revision, [`EditError::Busy`], [`EditError::Capacity`] and
    /// [`EditError::Exhausted`]. A refused begin changes nothing.
    pub fn begin_edit(
        &self,
        context: &mut EventContext,
        expected: Revision,
    ) -> Result<EditSession<T>, RuntimeError> {
        let _timing = self.inner.time(ProfileOperation::EditBegin);
        let preflight = (|| {
            if !Rc::ptr_eq(&self.inner.shared, &context.node.shared) {
                return Err(RuntimeError::ForeignRuntime);
            }
            self.inner.shared.writable()?;
            self.inner.dispatch_deferred();
            if self.inner.disconnected() {
                return Err(EditError::Unavailable.into());
            }
            if self.inner.delivery_status() == DeliveryStatus::Faulted {
                return Err(DeliveryError::Faulted.into());
            }
            Ok::<(), RuntimeError>(())
        })();
        self.inner.admitted(EventKind::EditBegin, preflight)?;
        let token = self.inner.change(EventKind::EditBegin, |state| {
            state.begin(expected, EditSource::new(context.source()))
        })?;
        *self.inner.tracked.borrow_mut() = Some(Tracked {
            token: token.clone(),
            begin_revision: expected,
            begin_value: self.inner.state.borrow().snapshot().base,
            last_preview: None,
            commit_sequence: None,
        });
        Ok(EditSession::attach(self.inner.clone(), token, context))
    }
}

impl Runtime {
    /// Creates one synchronous local parameter of family `T` and its authoritative owner.
    ///
    /// The parameter starts at the specification's default and revision zero.
    /// Controls clone the returned binding. Retain the host owner for as long as
    /// the parameter exists. Registered identities, including removed ones, remain
    /// reserved until runtime drop; recreate using `next_incarnation`, not the old
    /// ID. Registration prunes dead inspection references in a linear pass over
    /// the retained registry. Inspection also prunes; neither operation schedules
    /// work.
    ///
    /// Registers a parameter and returns its UI-facing [`Parameter`] handle and
    /// its authoritative [`ParameterHost`].
    ///
    /// **Keep the returned [`ParameterHost`] alive** (for example in your
    /// application state or with [`Runtime::keep_alive`]): dropping it—including
    /// via a discarded `let (param, _host) = ui.parameter(...)` binding—immediately
    /// removes the parameter, leaving controls bound to `param` unavailable.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ParameterId, ParameterSpec, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let (amount, host) = ui.parameter(
    ///     ParameterId::new(1, 1, "amount")?,
    ///     ParameterSpec::new("Amount", 0.0, 1.0, 0.5)?,
    /// )?;
    /// host.write_base(0.75)?; // an authoritative application update
    /// assert_eq!(amount.snapshot().get()?.base, 0.75);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Parameter`]), or [`BindingError::DuplicateParameter`]
    /// for a complete incarnation this runtime registered before, even one
    /// since removed.
    pub fn parameter<T: ParameterValue>(
        &mut self,
        id: ParameterId,
        spec: ParameterSpec<T>,
    ) -> Result<(Parameter<T>, ParameterHost<T>), RuntimeError> {
        self.shared.writable()?;
        self.register_parameter(id, spec, None)
    }
    fn register_parameter<T: ParameterValue>(
        &mut self,
        id: ParameterId,
        spec: ParameterSpec<T>,
        remote: Option<Rc<remote::RemoteState<T>>>,
    ) -> Result<(Parameter<T>, ParameterHost<T>), RuntimeError> {
        if !self.parameter_ids.insert(id.clone()) {
            return Err(BindingError::DuplicateParameter.into());
        }
        let state = ParameterState::new(id.clone(), spec);
        let inner = Rc::new_cyclic(|this| Inner {
            remote,
            shared: self.shared.clone(),
            this: this.clone(),
            id,
            snapshot: self.signal(state.snapshot()),
            status: self.signal(DeliveryStatus::Unobserved),
            state: RefCell::new(state),
            registration: RefCell::new(None),
            tracked: RefCell::new(None),
            deferred: RefCell::new(None),
        });
        let registered: Rc<dyn Registered> = inner.clone();
        self.parameters.add(Rc::downgrade(&registered));
        let parameter = Parameter {
            inner: inner.clone(),
        };
        Ok((parameter, ParameterHost { inner }))
    }
}

#[cfg(test)]
mod tests;
