//! State the runtime shares with contexts, signals and services.

use super::{
    Runtime,
    capture::PendingCapture,
    commands, drag,
    error::{FailureSite, RuntimeError},
    native_windows,
    node::Node,
    notify, reveal, settings, tasks, theme,
    weak_list::WeakList,
};
use crate::{live_data::series::Drainable, signal::Setting};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Phase {
    Idle,
    Update,
    Paint,
    Inspect,
    Layout,
    Delivery,
}

pub(crate) struct Shared {
    /// Where the latest failing flush or paint first failed in a component.
    pub(super) failure: RefCell<Option<FailureSite>>,
    pub(super) tasks: RefCell<std::collections::VecDeque<tasks::Queued>>,
    /// Set while deferred tasks are delivered, so a flush nested inside a task
    /// (an explicit flush, or one a reveal settles with) leaves the remaining
    /// and newly queued tasks to the delivering loop and the next flush.
    pub(super) task_dispatching: Cell<bool>,
    /// Interval timers whose tick runs now, out of `Runtime::intervals` but
    /// still counted.
    pub(super) intervals_ticking: Cell<usize>,
    pub(crate) computations: RefCell<BTreeMap<usize, Weak<dyn crate::signal::Computation>>>,
    pub(super) application_modal: Cell<Option<u64>>,
    pub(super) command_dispatching: Cell<bool>,
    pub(super) command_requests: RefCell<Vec<commands::QueuedCommand>>,
    pub(super) reveal_dispatching: Cell<bool>,
    pub(super) reveal_requests: RefCell<std::collections::VecDeque<reveal::QueuedReveal>>,
    pub(super) presentation_requests: RefCell<Vec<native_windows::PresentationRequest>>,
    pub(super) windows: WeakList<native_windows::WindowShared>,
    pub(super) modifiers: Cell<crate::Modifiers>,
    pub(super) zoom: Setting<settings::UiZoom>,
    pub(super) theme: RefCell<theme::State>,
    /// The mounted components, by serial.
    pub(super) nodes: RefCell<BTreeMap<u64, Weak<Node>>>,
    pub(super) requested_removals: RefCell<BTreeMap<u64, Weak<Node>>>,
    pub(super) requested_moves: RefCell<Vec<RequestedMove>>,
    pub(super) requested_children: RefCell<Vec<(Weak<Node>, Vec<crate::Element>)>>,
    pub(super) requested_text_commands: RefCell<Vec<(Weak<Node>, crate::TextCommand)>>,
    /// A source's `start_drag`, until the runtime adopts it after the callback.
    pub(super) drag_request: RefCell<Option<drag::DragRequest>>,
    /// Source of the requested or active drag session.
    pub(super) drag_source: Cell<Option<u64>>,
    /// The drag source lost its input context; the session cancels at the next
    /// opportunity with runtime access.
    pub(super) drag_lost: Cell<bool>,
    /// Prevents terminal callbacks from admitting another drag during teardown.
    pub(super) shutting_down: Cell<bool>,
    pub(super) history: RefCell<crate::tooling::diagnostics::History>,
    pub(super) overlay: Setting<crate::DebugOverlay>,
    pub(super) motion: Setting<settings::MotionPreference>,
    pub(super) text_rendering: Setting<settings::TextRenderingMode>,
    /// Observable views of the presentation settings, created on request.
    pub(super) settings_signals: settings::SettingsSignals,
    /// The installed table of library strings.
    pub(crate) strings: Setting<crate::UiStrings>,
    pub(crate) profiler: crate::tooling::profiling::Profiler,
    pub(super) phase: Cell<Phase>,
    pub(super) closed: Cell<bool>,
    pub(crate) now: Cell<Duration>,
    /// When the next component a continuous zoom stretched is prepared again;
    /// `None` while nothing is stretched. See [`VIEW_SCALE_SETTLE`].
    pub(super) scale_settle: Cell<Option<Duration>>,
    /// When unfinished font searches go on, once something asked.
    pub(super) font_search: Cell<Option<Duration>>,
    /// Since when no visible component waits for one, while a run is left.
    pub(super) font_search_rest: Cell<Option<Duration>>,
    /// Components drawn from coverage prepared at an earlier view scale, each at
    /// most once, in any window.
    pub(super) stretched: RefCell<Vec<Weak<Node>>>,
    pub(super) text: Rc<crate::text::TextCache>,
    pub(super) clipboard: RefCell<Option<Box<dyn crate::Clipboard>>>,
    pub(super) sources: WeakList<dyn Drainable>,
    pub(super) active_sources: RefCell<BTreeMap<usize, Weak<dyn Drainable>>>,
    pub(super) source_visibility_dirty: Cell<bool>,
    pub(super) source_serial: Cell<u64>,
    pub(crate) wake: crate::live_data::wake::Wake,
    /// A wake the application service took while a shown root waited to
    /// flush: live sources drain in that root's flush, so the wake is kept
    /// for it instead of being lost.
    pub(super) source_wake_carry: Cell<bool>,
    /// Mailboxes from other threads, delivered at the start of each flush and
    /// in the application service.
    pub(super) mailboxes: WeakList<dyn crate::live_data::mailbox::Deliverable>,
    /// Set while mailbox handlers run, so a flush nested in one delivers no
    /// further values and never reborrows a running handler.
    pub(super) mailbox_dispatching: Cell<bool>,
    pub(super) inspection_services: WeakList<crate::tooling::service::ServiceInner>,
    /// Depth of answering boundaries in progress: an outermost `flush` or
    /// `flush_windows`. Everything nested inside one, including the
    /// `flush_windows` a queued command runs before its action, answers
    /// nothing; the boundary answers once when it ends.
    pub(super) answer_depth: Cell<u32>,
    /// Whether a host renders capture jobs; without one, requests are refused.
    pub(super) capture_support: Cell<bool>,
    pub(super) captures: RefCell<Vec<PendingCapture>>,
    pub(super) next_capture: Cell<u64>,
    /// Parameters holding a terminal notification that could not be delivered
    /// synchronously, in the order they were queued.
    pub(super) deferred: RefCell<Vec<Weak<dyn crate::parameter_binding::Deferred>>>,
    /// One mounted incarnation per `deliver_notifications` request, in global
    /// request order; repeated requests intentionally keep separate entries.
    pub(super) notifications: RefCell<Vec<notify::NotificationRequest>>,
    /// Internal notification preparation must not replay external delivery frontiers.
    pub(super) notification_settlement: Cell<bool>,
    pub(super) notification_input: RefCell<Option<Rc<notify::InputNotificationState>>>,
    pub(super) notification_origin: RefCell<Option<Weak<notify::InputNotificationState>>>,
}

impl Shared {
    pub(super) fn new(text: Rc<crate::text::TextCache>) -> Self {
        Self {
            failure: RefCell::new(None),
            tasks: RefCell::new(std::collections::VecDeque::new()),
            task_dispatching: Cell::new(false),
            intervals_ticking: Cell::new(0),
            computations: RefCell::new(BTreeMap::new()),
            application_modal: Cell::new(None),
            command_dispatching: Cell::new(false),
            command_requests: RefCell::new(Vec::new()),
            reveal_dispatching: Cell::new(false),
            reveal_requests: RefCell::new(std::collections::VecDeque::new()),
            presentation_requests: RefCell::new(Vec::new()),
            windows: WeakList::default(),
            modifiers: Cell::new(crate::Modifiers::default()),
            zoom: Setting::default(),
            settings_signals: settings::SettingsSignals::default(),
            theme: RefCell::new(theme::State::default()),
            nodes: RefCell::new(BTreeMap::new()),
            requested_removals: RefCell::new(BTreeMap::new()),
            requested_moves: RefCell::new(Vec::new()),
            requested_children: RefCell::new(Vec::new()),
            requested_text_commands: RefCell::new(Vec::new()),
            drag_request: RefCell::new(None),
            drag_source: Cell::new(None),
            drag_lost: Cell::new(false),
            shutting_down: Cell::new(false),
            overlay: Setting::default(),
            motion: Setting::default(),
            text_rendering: Setting::default(),
            strings: Setting::default(),
            history: RefCell::new(crate::tooling::diagnostics::History::default()),
            profiler: crate::tooling::profiling::Profiler::default(),
            phase: Cell::new(Phase::Idle),
            closed: Cell::new(false),
            now: Cell::new(Duration::ZERO),
            scale_settle: Cell::new(None),
            font_search: Cell::new(None),
            font_search_rest: Cell::new(None),
            stretched: RefCell::new(Vec::new()),
            text,
            clipboard: RefCell::new(None),
            sources: WeakList::default(),
            active_sources: RefCell::new(BTreeMap::new()),
            source_visibility_dirty: Cell::new(false),
            source_serial: Cell::new(0),
            wake: crate::live_data::wake::Wake::default(),
            source_wake_carry: Cell::new(false),
            mailboxes: WeakList::default(),
            mailbox_dispatching: Cell::new(false),
            inspection_services: WeakList::default(),
            answer_depth: Cell::new(0),
            capture_support: Cell::new(false),
            captures: RefCell::new(Vec::new()),
            next_capture: Cell::new(1),
            deferred: RefCell::new(Vec::new()),
            notifications: RefCell::new(Vec::new()),
            notification_settlement: Cell::new(false),
            notification_input: RefCell::new(None),
            notification_origin: RefCell::new(None),
        }
    }
    /// Reads the clipboard service's text; see `Runtime::clipboard_text`.
    pub(crate) fn clipboard_read(&self) -> Result<String, RuntimeError> {
        self.with_clipboard(|clipboard| clipboard.read_text())
    }
    /// Writes text to the clipboard service; see `Runtime::set_clipboard_text`.
    pub(crate) fn clipboard_write(&self, text: &str) -> Result<(), RuntimeError> {
        self.with_clipboard(|clipboard| clipboard.write_text(text))
    }
    fn with_clipboard<R>(
        &self,
        call: impl FnOnce(&mut dyn crate::Clipboard) -> Result<R, crate::ClipboardError>,
    ) -> Result<R, RuntimeError> {
        self.writable()?;
        let mut clipboard = self
            .clipboard
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)?;
        let clipboard = clipboard
            .as_mut()
            .ok_or(crate::ClipboardError::Unavailable)?;
        Ok(call(clipboard.as_mut())?)
    }
    /// Notes that no drag is active or requested.
    pub(super) fn forget_drag(&self) {
        self.drag_source.set(None);
        self.drag_lost.set(false);
    }
    /// Whether a component asked for a removal, move, child description or
    /// text command that the next flush of a shown window applies.
    pub(super) fn component_requests_pending(&self) -> bool {
        !self.requested_removals.borrow().is_empty()
            || !self.requested_moves.borrow().is_empty()
            || !self.requested_children.borrow().is_empty()
            || !self.requested_text_commands.borrow().is_empty()
    }
    /// Whether `window` is an open presentation root of this runtime.
    pub(super) fn has_window(&self, window: &native_windows::NativeWindowId) -> bool {
        window.0.mounted.get() && std::ptr::eq(window.0.runtime.as_ptr(), self)
    }
    /// Selects the development drawing over every window. Returns whether it changed.
    pub(super) fn set_overlay(&self, overlay: crate::DebugOverlay) -> bool {
        let changed = self.overlay.set(overlay);
        if changed {
            self.damage_scenes();
        }
        changed
    }
    /// Marks every live window's composed scene stale, for a change that alters
    /// pixels without touching any component.
    pub(super) fn damage_scenes(&self) {
        for window in self.windows.live() {
            window.scene_dirty.set(true);
        }
    }
    pub(crate) fn activate_source(&self, source: Weak<dyn Drainable>) {
        let key = source.as_ptr() as *const () as usize;
        self.active_sources.borrow_mut().insert(key, source);
    }
    fn scheduled_sources(&self) -> Vec<Rc<dyn Drainable>> {
        if self.source_visibility_dirty.replace(false) {
            for source in self.sources.live() {
                self.activate_source(Rc::downgrade(&source));
            }
        }
        let mut active = self.active_sources.borrow_mut();
        active.retain(|_, weak| weak.upgrade().is_some_and(|s| s.eligible()));
        active.values().filter_map(Weak::upgrade).collect()
    }
    pub(super) fn repace_sources(&self) {
        for source in self.scheduled_sources() {
            source.repace(self.now.get());
        }
    }
    pub(crate) fn check_evaluation(&self) -> Result<(), RuntimeError> {
        if self.phase.get() == Phase::Update {
            self.readable()
        } else {
            self.writable()
        }
    }
    /// Puts the runtime in `phase`, which decides what is refused meanwhile,
    /// until the returned guard drops.
    pub(super) fn enter(self: &Rc<Self>, phase: Phase) -> Held<Phase> {
        self.hold(|shared| &shared.phase, phase)
    }
    /// Sets a value of the runtime until the returned guard drops, which puts
    /// back what it was.
    pub(super) fn hold<T: Copy>(self: &Rc<Self>, cell: fn(&Self) -> &Cell<T>, value: T) -> Held<T> {
        Held {
            previous: cell(self).replace(value),
            shared: self.clone(),
            cell,
        }
    }
    /// Marks a delivery that does not run inside itself, or `None` during it.
    pub(super) fn begin(self: &Rc<Self>, running: fn(&Self) -> &Cell<bool>) -> Option<Held<bool>> {
        (!running(self).get()).then(|| self.hold(running, true))
    }
    /// Marks an answering boundary; see [`Self::answer_depth`].
    pub(super) fn answer_boundary(self: &Rc<Self>) -> Held<u32> {
        self.hold(|shared| &shared.answer_depth, self.answer_depth.get() + 1)
    }
    /// Marks an evaluation of a derived binding; see [`Self::enter`].
    pub(crate) fn evaluating(self: &Rc<Self>) -> Held<Phase> {
        self.enter(Phase::Update)
    }
    pub(crate) fn settle_computations(&self) -> Result<(), RuntimeError> {
        for _ in 0..Runtime::MAX_FLUSH_WAVES {
            let pending = std::mem::take(&mut *self.computations.borrow_mut());
            if pending.is_empty() {
                return Ok(());
            }
            for (key, weak) in &pending {
                if let Some(computation) = weak.upgrade()
                    && let Err(error) = computation.refresh()
                {
                    self.computations
                        .borrow_mut()
                        .extend(pending.range(*key..).map(|(k, v)| (*k, v.clone())));
                    return Err(error);
                }
            }
        }
        if self.computations.borrow().is_empty() {
            Ok(())
        } else {
            Err(RuntimeError::UpdateLimit)
        }
    }
    pub(crate) fn register_source(&self, source: Weak<dyn Drainable>) {
        self.sources.add(source);
    }
    pub(crate) fn next_source_id(&self) -> u64 {
        let id = self.source_serial.get().wrapping_add(1);
        self.source_serial.set(id);
        id
    }
    /// Drains every due live-data source once for this flush time. Runs before
    /// the update waves so subscribers read what arrived.
    pub(super) fn service_sources(&self, now: Duration, woke: bool) {
        for source in self.scheduled_sources() {
            source.service(now, woke);
        }
    }
    /// Takes the pending wake for this flush's live sources, with one the
    /// application service kept for it.
    pub(super) fn take_source_wake(&self) -> bool {
        let woke = self.wake.reset();
        self.source_wake_carry.replace(false) || woke
    }
    pub(crate) fn mailbox_pending(&self) -> bool {
        self.mailboxes.any(|mailbox| mailbox.pending_len() > 0)
    }
    pub(crate) fn inspection_pending(&self) -> bool {
        self.inspection_services
            .any(|service| service.has_pending())
    }
    /// Answers every inspection request queued at every service.
    pub(super) fn answer_inspection(
        &self,
        runtime: &mut Runtime,
        flush_error: Option<&crate::RuntimeError>,
    ) {
        crate::tooling::service::answer(&self.inspection_services.live(), runtime, flush_error);
    }
    /// When a component a continuous zoom stretched is due to be prepared, or
    /// `None` when none is still mounted. Drops what was removed, so a removed
    /// view leaves no deadline behind.
    pub(crate) fn scale_settle_deadline(&self) -> Option<Duration> {
        let due = self.scale_settle.get()?;
        let mut stretched = self.stretched.borrow_mut();
        stretched.retain(|node| node.upgrade().is_some_and(|node| node.mounted.get()));
        if stretched.is_empty() {
            self.scale_settle.set(None);
            return None;
        }
        Some(due)
    }
    /// The earliest drain any active source needs, or `now` when a wake is
    /// pending or a source has a visible subscriber but is not yet active.
    pub(crate) fn source_deadline(&self, now: Duration) -> Option<Duration> {
        if self.wake.is_pending()
            || self.source_wake_carry.get()
            || self.mailbox_pending()
            || self.inspection_pending()
        {
            return Some(now);
        }
        self.scheduled_sources()
            .into_iter()
            .filter_map(|source| source.deadline(now))
            .min()
    }
    pub(super) fn source_inspections(&self) -> Vec<crate::SourceInspection> {
        let sources = self.sources.live();
        sources.iter().map(|source| source.inspect()).collect()
    }
    pub(crate) fn record(
        &self,
        kind: crate::EventKind,
        component: Option<u64>,
        parameter: Option<&crate::ParameterId>,
        status: impl FnOnce() -> crate::EventStatus,
    ) {
        if self.history.borrow().mode == crate::DebugMode::Off {
            return;
        }
        let status = status();
        self.history
            .borrow_mut()
            .record(self.now.get(), kind, component, parameter, || status);
    }
    pub(crate) fn writable(&self) -> Result<(), RuntimeError> {
        self.readable()?;
        match self.phase.get() {
            Phase::Idle => Ok(()),
            Phase::Update => Err(RuntimeError::WriteDuringUpdate),
            Phase::Paint => Err(RuntimeError::WriteDuringPaint),
            Phase::Inspect => Err(RuntimeError::WriteDuringInspection),
            Phase::Layout => Err(RuntimeError::WriteDuringLayout),
            Phase::Delivery => Err(RuntimeError::WriteDuringDelivery),
        }
    }
    /// Whether the runtime was shut down.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.get()
    }
    /// Whether a parameter sink may run now: an open runtime outside every
    /// evaluation, paint, inspection and delivery phase.
    pub(crate) fn can_deliver(&self) -> bool {
        self.writable().is_ok()
    }
    /// Marks a delivery callback; writes fail until the guard drops.
    pub(crate) fn enter_delivery(self: &Rc<Self>) -> Held<Phase> {
        self.enter(Phase::Delivery)
    }
    pub(crate) fn defer(&self, parameter: Weak<dyn crate::parameter_binding::Deferred>) {
        let mut queue = self.deferred.borrow_mut();
        if !queue.iter().any(|queued| queued.ptr_eq(&parameter)) {
            queue.push(parameter);
        }
    }
    /// Whether a queued notification is still undelivered; entries whose
    /// parameter was dropped or already delivered are pruned.
    pub(super) fn has_deferred(&self) -> bool {
        let mut queue = self.deferred.borrow_mut();
        queue.retain(|weak| weak.upgrade().is_some_and(|parameter| parameter.pending()));
        !queue.is_empty()
    }
    /// Delivers queued terminal notifications when a sink may run, in queue order.
    /// A delivery that queues further work is settled in the same call; the
    /// queue holds each live parameter at most once, with at most one event each.
    pub(crate) fn dispatch_deferred(&self) {
        while self.can_deliver() {
            let queued = std::mem::take(&mut *self.deferred.borrow_mut());
            if queued.is_empty() {
                break;
            }
            for parameter in queued.iter().filter_map(Weak::upgrade) {
                parameter.dispatch_deferred();
            }
        }
    }
    /// Forgets the failure site of an earlier operation, at the start of an
    /// outermost flush, paint or interval service.
    pub(crate) fn reset_failure(&self) {
        self.failure.replace(None);
    }
    /// Refuses a handle of another runtime, whose state is `other`.
    pub(crate) fn check_same(&self, other: &Self) -> Result<(), RuntimeError> {
        if std::ptr::eq(self, other) {
            Ok(())
        } else {
            Err(RuntimeError::ForeignRuntime)
        }
    }
    pub(crate) fn readable(&self) -> Result<(), RuntimeError> {
        if self.closed.get() {
            Err(RuntimeError::Closed)
        } else {
            Ok(())
        }
    }
}

/// What [`Shared::hold`] changed, until this drops; restored on unwinding too,
/// so a caught panic leaves no operation marked as running.
#[must_use = "the value is restored when the guard drops"]
pub(crate) struct Held<T: Copy> {
    shared: Rc<Shared>,
    cell: fn(&Shared) -> &Cell<T>,
    previous: T,
}
impl<T: Copy> Drop for Held<T> {
    fn drop(&mut self) {
        (self.cell)(&self.shared).set(self.previous);
    }
}

/// One queued `UpdateContext::request_reparent`: the child, its new owner and the
/// insertion position among that owner's children.
pub(super) type RequestedMove = (Weak<Node>, Weak<Node>, usize);
