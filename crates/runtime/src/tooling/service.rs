//! Reading the interface from outside the UI thread, and asking for parts of
//! it rather than all of it.
//!
//! [`InspectionQuery`] selects components by stable key path, incarnation, key
//! or semantics and names which sections of a snapshot it wants;
//! [`Runtime::query`](crate::Runtime::query) answers it on the UI thread. An
//! [`InspectionService`] carries such requests from an application's own
//! tooling thread to the runtime and the owned answers back, so that a
//! debugger, test driver or MCP adapter the application writes never holds a
//! live UI handle. [`docs/contracts.md`] records the contract.
//!
//! [`docs/contracts.md`]: https://github.com/pertyjons/pert-ui/blob/main/docs/contracts.md

mod query;
mod reply;

pub use query::{Depth, Detail, EventHistory, InspectionQuery, QueryResult, Selector};
pub(crate) use reply::ReplyHandle;
pub use reply::{InspectionReply, Pending, WaitError};

use crate::{
    Capture, CaptureError, CaptureRequest, DebugMode, DebugOverlay, InspectValue,
    InspectionSnapshot, LiveWaker, ProfileSnapshot, Runtime, RuntimeError, ValidationReport,
    Workspace, WorkspaceError,
};
use reply::Canceller;
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    fmt,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

/// A change to what the runtime records or draws for diagnosis.
///
/// These are the only commands an [`InspectionService`] carries, and only
/// when the application enabled them with
/// [`InspectionService::allow_diagnostic_commands`]. None touches a
/// parameter, a signal, a setting the application owns or its project.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum DiagnosticCommand {
    /// [`Runtime::set_debug_mode`].
    SetDebugMode(DebugMode),
    /// [`Runtime::clear_event_history`].
    ClearEventHistory,
    /// [`Runtime::set_debug_overlay`].
    SetOverlay(DebugOverlay),
    /// [`Runtime::set_profiling`].
    SetProfiling(bool),
    /// [`Runtime::clear_profile`].
    ClearProfile,
}

impl DiagnosticCommand {
    fn apply(self, runtime: &Runtime) {
        match self {
            Self::SetDebugMode(mode) => runtime.set_debug_mode(mode),
            Self::ClearEventHistory => runtime.clear_event_history(),
            Self::SetOverlay(overlay) => runtime.set_debug_overlay(overlay),
            // Profiling refuses only a closed runtime; a closed runtime has
            // already cancelled this request.
            Self::SetProfiling(enabled) => {
                let _ = runtime.set_profiling(enabled);
            }
            Self::ClearProfile => {
                let _ = runtime.clear_profile();
            }
        }
    }
}

/// Why an [`InspectionClient`] refused a request. Nothing was queued.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RequestError {
    /// The queue holds its capacity of requests. It empties when the next
    /// flush takes them to answer; dropping a pending reply does not
    /// withdraw its request. Wait for a reply, then ask again.
    #[error("the inspection service is full")]
    Full,
    /// The service was dropped or its runtime shut down; no later request
    /// can succeed.
    #[error("the inspection service has closed")]
    Closed,
    /// A command was sent to a service that has not enabled commands.
    #[error("diagnostic commands are disabled on this inspection service")]
    CommandsDisabled,
}

enum Request {
    Command(DiagnosticCommand, ReplyHandle<()>),
    Read(Read),
}

/// A request that changes nothing.
enum Read {
    Snapshot(ReplyHandle<InspectionSnapshot>),
    Query(InspectionQuery, ReplyHandle<QueryResult>),
    Profile(ReplyHandle<ProfileSnapshot>),
    Validation(ReplyHandle<ValidationReport>),
    Workspace(ReplyHandle<Result<Workspace, WorkspaceError>>),
    Capture(CaptureRequest, ReplyHandle<Result<Capture, CaptureError>>),
}

#[derive(Default)]
struct QueueState {
    items: VecDeque<Request>,
    closed: bool,
    /// Every capture request still waiting for its reply, including admitted
    /// ones whose handle the runtime holds until the host renders them.
    /// Closing cancels them at once, so a waiter never depends on the host
    /// listing or completing jobs again. Answered and dropped requests are
    /// pruned whenever another capture is requested, so the list stays
    /// bounded by the captures actually outstanding.
    captures: Vec<Canceller<Result<Capture, CaptureError>>>,
}

struct Shared {
    state: Mutex<QueueState>,
    capacity: usize,
    commands: AtomicBool,
}

impl Shared {
    /// The queue only pushes, pops and takes under the lock, none of which can
    /// panic halfway, so a poisoned lock still guards consistent state.
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Refuses further requests and cancels waiting ones.
    fn close(&self) {
        let closed = QueueState {
            closed: true,
            ..QueueState::default()
        };
        let unanswered = std::mem::replace(&mut *self.lock(), closed);
        // Each queued handle cancels its waiter as it drops. An admitted
        // capture's handle stays with the runtime until the host lists or
        // completes jobs; its waiter is released here instead, and the
        // runtime's later answer changes nothing.
        drop(unanswered.items);
        for capture in unanswered.captures {
            capture.cancel();
        }
    }
    fn commands_allowed(&self) -> bool {
        self.commands.load(Ordering::Acquire)
    }
    fn pending(&self) -> usize {
        self.lock().items.len()
    }
}

/// A `Send` handle that carries inspection requests to the UI thread.
///
/// Created by [`InspectionService::client`]; clones share one queue. Each
/// request takes a short lock and, once accepted, wakes the host's event loop
/// the way a [`UiSender`](crate::UiSender) does, so it belongs on ordinary
/// threads: a tooling adapter, a test driver, an I/O task. Never request from
/// a time-critical producer callback.
///
/// Requests from one client are answered in the order they were accepted, at
/// the end of the runtime's next flush; see [`InspectionService`].
#[derive(Clone)]
pub struct InspectionClient {
    shared: Arc<Shared>,
    waker: LiveWaker,
}

impl fmt::Debug for InspectionClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InspectionClient")
            .field("capacity", &self.shared.capacity)
            .field("closed", &self.is_closed())
            .finish()
    }
}

impl InspectionClient {
    /// Queues the request that `make` builds around the handle of its reply.
    fn request<T>(
        &self,
        make: impl FnOnce(ReplyHandle<T>) -> Request,
    ) -> Result<Pending<T>, RequestError> {
        let (handle, pending) = ReplyHandle::new();
        let request = make(handle);
        {
            let mut state = self.shared.lock();
            if state.closed {
                return Err(RequestError::Closed);
            }
            if matches!(request, Request::Command(..)) && !self.shared.commands_allowed() {
                return Err(RequestError::CommandsDisabled);
            }
            if state.items.len() >= self.shared.capacity {
                return Err(RequestError::Full);
            }
            if let Request::Read(Read::Capture(_, handle)) = &request {
                state.captures.retain(Canceller::is_waiting);
                state.captures.push(handle.canceller());
            }
            state.items.push_back(request);
        }
        // A failed wake means the event loop has exited; the runtime closes the
        // service when it shuts down, which the next request reports.
        let _ = self.waker.notify();
        Ok(pending)
    }

    /// Asks for a whole [`InspectionSnapshot`], as [`Runtime::inspect_with`]
    /// captures it with the service's application provider.
    ///
    /// # Errors
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn snapshot(&self) -> Result<Pending<InspectionSnapshot>, RequestError> {
        self.request(|handle| Request::Read(Read::Snapshot(handle)))
    }

    /// Asks for the parts of the interface a query selects, as
    /// [`Runtime::query_with`] answers it.
    ///
    /// # Errors
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn query(&self, query: InspectionQuery) -> Result<Pending<QueryResult>, RequestError> {
        self.request(|handle| Request::Read(Read::Query(query, handle)))
    }

    /// Asks for [`Runtime::profile`].
    ///
    /// # Errors
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn profile(&self) -> Result<Pending<ProfileSnapshot>, RequestError> {
        self.request(|handle| Request::Read(Read::Profile(handle)))
    }

    /// Asks for [`Runtime::validation_report`].
    ///
    /// # Errors
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn validation(&self) -> Result<Pending<ValidationReport>, RequestError> {
        self.request(|handle| Request::Read(Read::Validation(handle)))
    }

    /// Asks for [`Runtime::capture_workspace`]; the reply carries its result,
    /// since a capture can be refused.
    ///
    /// # Errors
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn workspace(&self) -> Result<Pending<Result<Workspace, WorkspaceError>>, RequestError> {
        self.request(|handle| Request::Read(Read::Workspace(handle)))
    }

    /// Asks for a screenshot, as [`Runtime::request_capture`] does. The
    /// reply arrives once the host has rendered the frame, which is after the
    /// flush that admitted the request, or at once with the
    /// [`CaptureError`] that refused it. Closing the service cancels an
    /// admitted capture too, releasing its waiter at once rather than when
    /// the host next lists or completes capture jobs.
    ///
    /// # Errors
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn capture(
        &self,
        request: CaptureRequest,
    ) -> Result<Pending<Result<Capture, CaptureError>>, RequestError> {
        self.request(|handle| Request::Read(Read::Capture(request, handle)))
    }

    /// Asks the UI thread to apply a diagnostic command. The reply arrives
    /// once it was applied, before any read a later request gets.
    ///
    /// Permission is checked when the command is accepted and again when it
    /// would run: a command still queued when the application disables
    /// commands is not applied, and waiting for it reports
    /// [`WaitError::Cancelled`].
    ///
    /// # Errors
    /// [`RequestError::CommandsDisabled`] unless the service enabled commands,
    /// [`RequestError::Full`] or [`RequestError::Closed`].
    pub fn command(&self, command: DiagnosticCommand) -> Result<Pending<()>, RequestError> {
        self.request(|handle| Request::Command(command, handle))
    }

    /// Whether the service has closed, so no request can succeed.
    pub fn is_closed(&self) -> bool {
        self.shared.lock().closed
    }

    /// The number of accepted requests still in the queue. Requests being
    /// answered right now have left it.
    pub fn pending(&self) -> usize {
        self.shared.pending()
    }
}

type Provider = Rc<dyn Fn() -> BTreeMap<String, InspectValue>>;

/// The UI-thread state of one service; the runtime keeps a weak reference.
pub(crate) struct ServiceInner {
    shared: Arc<Shared>,
    application: RefCell<Option<Provider>>,
}

impl Drop for ServiceInner {
    fn drop(&mut self) {
        self.shared.close();
    }
}

impl ServiceInner {
    /// Takes every request queued now; later ones wait for the next answer.
    fn take_batch(&self) -> VecDeque<Request> {
        std::mem::take(&mut self.shared.lock().items)
    }
    /// Whether requests are waiting.
    pub(crate) fn has_pending(&self) -> bool {
        self.shared.pending() > 0
    }
    /// See [`Shared::close`].
    pub(crate) fn close(&self) {
        self.shared.close();
    }
}

/// Answers every request queued at every service when the call begins.
///
/// The batches are taken first, across all services, so a request made while
/// answering, by any thread or by an application provider, waits for the
/// next flush. Every command is then applied before any read is answered,
/// whichever service it came from; among commands, and among reads, each
/// service's order is kept. A handle dropped unanswered, for example while a
/// provider unwinds, cancels its waiter.
pub(crate) fn answer(
    services: &[Rc<ServiceInner>],
    runtime: &mut Runtime,
    flush_error: Option<&RuntimeError>,
) {
    let batches: Vec<_> = services
        .iter()
        .map(|service| (service, service.take_batch()))
        .collect();
    let mut reads = Vec::new();
    for (service, batch) in batches {
        for request in batch {
            match request {
                Request::Read(read) => reads.push((service, read)),
                Request::Command(command, handle) => {
                    // Permission is checked again when the command would run:
                    // one queued before the application disabled commands is
                    // dropped unapplied, which cancels its waiter.
                    if service.shared.commands_allowed() {
                        command.apply(runtime);
                        handle.answer((), flush_error);
                    }
                }
            }
        }
    }
    for (service, read) in reads {
        // Cloned out, so that the provider may install another one.
        let provider = service.application.borrow().clone();
        let application = || provider.map_or_else(BTreeMap::new, |provide| provide());
        match read {
            Read::Snapshot(handle) => {
                handle.answer(runtime.inspect_with(application), flush_error);
            }
            Read::Query(query, handle) => {
                handle.answer(runtime.query_with(&query, application), flush_error);
            }
            Read::Profile(handle) => handle.answer(runtime.profile(), flush_error),
            Read::Validation(handle) => handle.answer(runtime.validation_report(), flush_error),
            Read::Workspace(handle) => handle.answer(runtime.capture_workspace(), flush_error),
            Read::Capture(request, handle) => runtime.admit_capture(request, handle, flush_error),
        }
    }
}

/// The UI-thread end of an inspection channel from other threads.
///
/// Created by [`Runtime::inspection_service`]. The application keeps it for
/// as long as tools may connect and hands [`InspectionClient`]s to the threads
/// that ask. At the end of every outermost flush, after tasks, mailboxes,
/// component updates and layout, the runtime answers the requests that were
/// queued when answering began, so a reply describes the state that flush
/// presents. A request that arrives while the runtime is idle wakes the host
/// for that one flush; nothing polls, and no thread, listener or timer is
/// started. A flush that fails still answers, from the state it left behind,
/// with its owned runtime cause in [`InspectionReply::flush_error`]. A host that
/// withholds flushes, such as the native `App` while a window is minimized,
/// answers from the last flushed state with
/// [`HostIntegration::service_inspection`](crate::host::HostIntegration::service_inspection), so a
/// request is never stranded.
///
/// Dropping the service, calling [`Self::close`] or shutting the runtime down
/// closes it: queued requests resolve as [`WaitError::Cancelled`] and later
/// ones are refused as [`RequestError::Closed`]. The service is UI-local and
/// not `Send`.
///
/// A tool thread holds only the `Send` client and the owned replies. It
/// handles every [`WaitError`]: a timeout leaves the request queued, so it may
/// wait again.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{
///     Capacity, Component, DebugOverlay, Depth, Detail, DiagnosticCommand, Element,
///     InspectionQuery, Runtime, RuntimeError, Selector, UpdateContext, WaitError,
/// };
/// use std::time::Duration;
///
/// type ToolError = Box<dyn std::error::Error + Send + Sync>;
///
/// struct Title;
/// impl Component for Title {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.mount_tree(Element::new("title", Title))?;
/// let service = ui.inspection_service(Capacity::new(8)?)?;
/// service.set_application(|| Default::default()); // optional, as `inspect_with` takes one
/// service.allow_diagnostic_commands(true); // read-only unless enabled
/// let client = service.client();
///
/// let tool = std::thread::spawn(move || -> Result<usize, ToolError> {
///     let query = InspectionQuery::components(Selector::key("title"))
///         .depth(Depth::Children)
///         .detail(Detail::Semantics);
///     // Refused as Full, Closed or, for a command, CommandsDisabled.
///     let pending = client.query(query)?;
///     let found = loop {
///         match pending.wait_timeout(Duration::from_secs(2)) {
///             Ok(reply) => break reply.value.components.len(),
///             Err(WaitError::Timeout) => continue, // still queued; wait again or drop it
///             Err(WaitError::Cancelled) => return Err("the service closed".into()),
///             Err(WaitError::Taken) => return Err("the reply was already taken".into()),
///             Err(error) => return Err(error.into()),
///         }
///     };
///     client
///         .command(DiagnosticCommand::SetOverlay(DebugOverlay::Boxes))?
///         .wait()?;
///     Ok(found)
/// });
/// // A request wakes the host's event loop for the flush that answers it;
/// // here the flushes are driven by hand.
/// while !tool.is_finished() {
///     ui.flush(Duration::ZERO)?;
///     std::thread::yield_now();
/// }
/// let found = tool.join().expect("the tool thread does not panic")?;
/// assert_eq!(found, 1);
/// # Ok::<(), ToolError>(())
/// ```
#[must_use = "dropping the service closes it"]
pub struct InspectionService {
    inner: Rc<ServiceInner>,
    waker: LiveWaker,
}

impl fmt::Debug for InspectionService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InspectionService")
            .field("capacity", &self.inner.shared.capacity)
            .field("pending", &self.pending())
            .field("commands", &self.commands_allowed())
            .finish()
    }
}

impl InspectionService {
    pub(crate) fn new(capacity: crate::Capacity, waker: LiveWaker) -> (Self, Weak<ServiceInner>) {
        let inner = Rc::new(ServiceInner {
            shared: Arc::new(Shared {
                state: Mutex::default(),
                capacity: capacity.get(),
                commands: AtomicBool::new(false),
            }),
            application: RefCell::new(None),
        });
        let weak = Rc::downgrade(&inner);
        (Self { inner, waker }, weak)
    }

    /// Returns a new `Send` handle for this service's queue.
    pub fn client(&self) -> InspectionClient {
        InspectionClient {
            shared: Arc::clone(&self.inner.shared),
            waker: self.waker.clone(),
        }
    }

    /// Installs the application-state provider that snapshots and queries
    /// asking for `application` use, as [`Runtime::inspect_with`] takes one.
    /// It runs on the UI thread while answering, with signal and parameter
    /// writes forbidden; report only what the connected tool should see.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    pub fn set_application(&self, provider: impl Fn() -> BTreeMap<String, InspectValue> + 'static) {
        let provider: Provider = Rc::new(provider);
        drop(self.inner.application.replace(Some(provider)));
    }

    /// Whether clients may send [`DiagnosticCommand`]s. Off by default: a
    /// service is read-only until the application decides otherwise.
    /// Disabling takes effect for commands already queued too: they are
    /// cancelled rather than applied at the next flush.
    pub fn allow_diagnostic_commands(&self, allowed: bool) {
        self.inner.shared.commands.store(allowed, Ordering::Release);
    }

    /// Whether diagnostic commands are enabled.
    pub fn commands_allowed(&self) -> bool {
        self.inner.shared.commands_allowed()
    }

    /// The number of accepted requests still in the queue; see
    /// [`InspectionClient::pending`].
    pub fn pending(&self) -> usize {
        self.inner.shared.pending()
    }

    /// The most requests the queue holds before a client reports full. A
    /// request leaves the queue when answering begins, not when its reply is
    /// dropped, so a client that hit `Full` waits for a flush.
    pub fn capacity(&self) -> usize {
        self.inner.shared.capacity
    }

    /// Closes the service now, as dropping it would: clients report
    /// [`RequestError::Closed`] and waiting requests are cancelled.
    pub fn close(&self) {
        self.inner.close();
    }
}
