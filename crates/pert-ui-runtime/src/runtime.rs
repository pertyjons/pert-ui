//! The retained runtime: component tree, input, scheduling and presentation.

pub(crate) mod application;
mod capture;
pub(crate) mod commands;
mod component;
mod compose;
mod content_search;
mod context;
mod diagnostics;
mod drag;
mod error;
mod flush;
mod focus;
pub(crate) mod fonts;
pub(crate) mod held;
mod input;
mod inspect;
mod measurements;
pub(crate) mod native_windows;
mod node;
pub(crate) mod notify;
#[cfg(debug_assertions)]
mod overlay;
mod pointer;
pub(crate) mod presentation;
pub(crate) mod reveal;
pub(crate) mod settings;
mod shared;
pub(crate) mod surfaces;
pub(crate) mod tasks;
pub(crate) mod theme;
mod tree;
mod workspace;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    time::Duration,
};

use crate::signal::{ReadSignal, ReceiptStatus, Signal};
pub use component::{ChildInfo, Component, Invalidation};
pub use context::{EventContext, UpdateContext};
pub use error::{FailurePhase, FailureSite, RuntimeError};
pub(crate) use flush::AnswerBoundary;
pub use flush::FlushReport;
use flush::{FlushState, InspectionGuard};
use node::Entry;
pub(crate) use node::{ContextLoss, Node};
pub use node::{WeakWidgetId, WidgetId};
use shared::Phase;
pub(crate) use shared::Shared;

/// Fallback interval when a window has no supplied display rate, shared by
/// [`UpdateContext::animate`] and polled live-data sources.
pub(crate) const PRESENTATION_INTERVAL: Duration = Duration::from_nanos(16_666_667);

/// Highest physical-pixels-per-logical-pixel at which a magnifying view prepares
/// coverage. Beyond it the prepared coverage is stretched, which bounds cache
/// and mask sizes; a window whose own scale is higher keeps its own scale.
pub(crate) const MAX_VIEW_RASTER_SCALE: f64 = 8.0;

/// How long a component's view scale must rest before it is prepared again at
/// it, once the scale has changed at two different times within this interval.
///
/// A change of view scale invalidates the layout of every component under the
/// view, because text is prepared for the size it is shown at. A single change,
/// such as a zoom key or a restored workspace, is prepared at once, and so are
/// changes made at the same instant, such as nested views resolving in one
/// flush. A change that follows another at a later time within this interval is
/// part of a continuous zoom: the component keeps its prepared text and coverage,
/// which composition stretches to the new scale, and is prepared once when its
/// scale has rested this long. `docs/rendering-platform.md` records the measurement
/// behind it.
pub(crate) const VIEW_SCALE_SETTLE: Duration = Duration::from_millis(150);

pub(crate) fn raster_scale(window: f64, view: f32) -> f64 {
    let wanted = window * f64::from(view);
    if view <= 1.0 {
        wanted
    } else {
        wanted.min(window.max(MAX_VIEW_RASTER_SCALE))
    }
}

/// UI-local retained component runtime with a deterministic elapsed-time clock.
///
/// Create with defaults. `signal` creates local state;
/// [`mount_tree`](Self::mount_tree) registers a keyed component tree. `flush`
/// evaluates only pending visible components, not every mount.
/// The clock starts at zero and advances through flush operations. Each native
/// root has independent presentation state; the default App waits for eligible
/// deadlines or native events. Custom hosts select a root before local input,
/// flush and paint, and coordinate roots through
/// [`application_deadline`](crate::host::HostIntegration::application_deadline)
/// and [`flush_windows`](crate::host::HostIntegration::flush_windows) of
/// [`HostIntegration`](crate::host::HostIntegration).
/// This runtime records drawing without OS windows, GPUs or background threads.
///
/// Input is delivered to its component at once, and the component writes what
/// its own rules write: a plain editor writes its binding immediately, while a
/// draft, a parameter proposal and a notification for a hidden window are not
/// written yet. The tree, derived bindings and layout show the result after
/// the next [`Self::flush`], so a test flushes before it inspects;
/// [`testing::Driver`](crate::testing::Driver) settles after every action.
///
/// Methods that change state first check the runtime. Their `# Errors`
/// sections call that check's failures *a runtime phase error*:
/// [`RuntimeError::Closed`] after [`Self::shutdown`], or
/// [`RuntimeError::WriteDuringUpdate`], [`RuntimeError::WriteDuringLayout`],
/// [`RuntimeError::WriteDuringPaint`], [`RuntimeError::WriteDuringInspection`]
/// or [`RuntimeError::WriteDuringDelivery`] from inside that phase. These are
/// the refusals of [`Signal::set`](crate::Signal::set) apart from its
/// `BorrowConflict`, and a refused call changes nothing.
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// let runtime = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
/// std::thread::spawn(move || drop(runtime)); // UI ownership cannot cross threads.
/// ```
///
/// # Methods by audience
///
/// The methods are listed by who calls them. An application needs the first
/// group; tests and tools add the second, which includes the host methods a
/// headless test uses to stand in for a host; a custom host also needs the
/// trait the third names. Each method's own page holds its contract.
///
/// **Applications.** What an application's own code calls.
///
/// - Content and state: [`with_fonts`](Self::with_fonts), [`signal`](Self::signal),
///   [`mount_tree`](Self::mount_tree), [`unmount`](Self::unmount),
///   [`reconcile_children`](Self::reconcile_children),
///   [`reparent`](Self::reparent), [`set_visible`](Self::set_visible),
///   [`keep_alive`](Self::keep_alive).
/// - Appearance: [`theme`](Self::theme), [`ui_settings`](Self::ui_settings),
///   [`fonts`](Self::fonts), [`icons`](Self::icons).
/// - Parameters: [`parameter`](Self::parameter),
///   [`parameter_any`](Self::parameter_any),
///   [`remote_parameter`](Self::remote_parameter).
/// - Work and timing: [`spawn`](Self::spawn), [`mailbox`](Self::mailbox),
///   [`defer`](Self::defer), [`start_interval`](Self::start_interval),
///   [`series_source`](Self::series_source), [`live_waker`](Self::live_waker).
/// - Commands and keys: [`register_command`](Self::register_command),
///   [`unregister_command`](Self::unregister_command),
///   [`rebind_command`](Self::rebind_command),
///   [`command_enabled`](Self::command_enabled),
///   [`command_enabled_signal`](Self::command_enabled_signal),
///   [`command_enabled_binding`](Self::command_enabled_binding),
///   [`command_in_modals`](Self::command_in_modals),
///   [`command_repeats`](Self::command_repeats),
///   [`command_name`](Self::command_name),
///   [`command_shortcuts`](Self::command_shortcuts),
///   [`command_info`](Self::command_info),
///   [`commands_for`](Self::commands_for),
///   [`command_context`](Self::command_context),
///   [`set_command_target`](Self::set_command_target),
///   [`invoke_command`](Self::invoke_command),
///   [`register_held_input`](Self::register_held_input),
///   [`unregister_held_input`](Self::unregister_held_input).
/// - Focus, reveal and search: [`focus`](Self::focus),
///   [`focus_next`](Self::focus_next), [`focused`](Self::focused),
///   [`can_focus`](Self::can_focus), [`reveal`](Self::reveal),
///   [`reveal_and_focus`](Self::reveal_and_focus),
///   [`reveal_child`](Self::reveal_child),
///   [`content_search`](Self::content_search),
///   [`jump_to_content`](Self::jump_to_content),
///   [`resume_content_jump`](Self::resume_content_jump).
/// - Windows: [`request_detach`](Self::request_detach),
///   [`request_redock`](Self::request_redock),
///   [`request_close`](Self::request_close),
///   [`request_window_title`](Self::request_window_title),
///   [`window_of`](Self::window_of), [`native_windows`](Self::native_windows),
///   [`primary_window`](Self::primary_window),
///   [`detached_view`](Self::detached_view),
///   [`contains_window`](Self::contains_window).
/// - Workspace: [`capture_workspace`](Self::capture_workspace),
///   [`restore_workspace`](Self::restore_workspace),
///   [`workspace_report`](Self::workspace_report).
/// - Clipboard and text: [`clipboard_text`](Self::clipboard_text),
///   [`set_clipboard_text`](Self::set_clipboard_text),
///   [`text_command`](Self::text_command).
/// - Lookups: [`find`](Self::find), [`find_descendant`](Self::find_descendant),
///   [`children`](Self::children), [`key`](Self::key).
/// - Failures and shutdown: [`last_failure`](Self::last_failure),
///   [`shutdown`](Self::shutdown).
///
/// **Tests and inspection.** What tests and tools add; a test also calls the
/// application methods.
///
/// - Driving: [`flush`](Self::flush), [`now`](Self::now),
///   [`next_deadline`](Self::next_deadline), [`event`](Self::event),
///   [`try_event`](Self::try_event), [`key_input`](Self::key_input),
///   [`text_input`](Self::text_input), [`pointer_input`](Self::pointer_input).
/// - Standing in for a host, which a host calls as well:
///   [`set_viewport`](Self::set_viewport),
///   [`viewport`](Self::viewport),
///   [`command_key_input`](Self::command_key_input),
///   [`native_modifiers`](Self::native_modifiers),
///   [`keyboard`](Self::keyboard), [`paint`](Self::paint),
///   [`set_capture_support`](Self::set_capture_support).
/// - Inspection: [`inspect`](Self::inspect),
///   [`inspect_with`](Self::inspect_with), [`query`](Self::query),
///   [`query_with`](Self::query_with), [`inspection_id`](Self::inspection_id),
///   [`inspection_service`](Self::inspection_service),
///   [`validation_report`](Self::validation_report), [`bounds`](Self::bounds),
///   [`drag_active`](Self::drag_active), [`read_signal`](Self::read_signal).
/// - Diagnostics and capture: [`set_debug_mode`](Self::set_debug_mode),
///   [`clear_event_history`](Self::clear_event_history),
///   [`set_debug_overlay`](Self::set_debug_overlay),
///   [`debug_overlay`](Self::debug_overlay),
///   [`set_profiling`](Self::set_profiling), [`profile`](Self::profile),
///   [`clear_profile`](Self::clear_profile),
///   [`request_capture`](Self::request_capture).
///
/// **Hosts.** A host that drives the runtime in place of `App` imports
/// [`host::HostIntegration`](crate::host::HostIntegration), whose page lists
/// the methods only a host calls, by duty. It calls the methods above as
/// well, the "Standing in for a host" group in particular; a headless test
/// that stands in for a host reaches the trait through
/// [`testing`](crate::testing).
pub struct Runtime {
    held_registrations: BTreeMap<u64, held::Registration>,
    held_owners: BTreeMap<crate::KeyCode, held::Owner>,
    held_serial: u64,
    suppressed_keys: std::collections::BTreeSet<crate::KeyCode>,
    command_presses: BTreeMap<crate::KeyCode, commands::CommandPress>,
    commands: BTreeMap<u64, commands::RegisteredCommand>,
    command_serial: u64,
    window: native_windows::WindowData,
    parked_windows: BTreeMap<u64, native_windows::WindowData>,
    primary_window: native_windows::NativeWindowId,
    /// Counts surface admissions in every window.
    surface_admissions: u64,
    window_serial: u64,
    flush_state: Rc<FlushState>,
    text: Rc<crate::text::TextCache>,
    #[cfg(debug_assertions)]
    validator: crate::tooling::validation::development::Validator,
    pub(crate) parameters: RefCell<Vec<Weak<dyn crate::parameter_binding::Registered>>>,
    keyboard: crate::KeyboardState,
    pub(crate) parameter_ids: std::collections::HashSet<crate::ParameterId>,
    pub(crate) shared: Rc<Shared>,
    entries: BTreeMap<u64, Entry>,
    keys: BTreeMap<(Option<u64>, String), u64>,
    /// Children moved deeper inside their description parent's subtree, by
    /// that parent and key: reconciling the parent matches them there. Every
    /// entry's component is owned by its home through lifetime parents.
    homes: BTreeMap<(u64, String), u64>,
    serial: u64,
    /// Advances whenever a component mounts or unmounts, so a resumable
    /// content search can tell that the tree it walks has changed.
    structure_generation: u64,
    /// The active drag session, at most one per runtime.
    drag: Option<drag::DragSession>,
    /// Decoded entries whose view was not mounted when the restore ran. They
    /// apply when a matching path mounts, at most once each.
    workspace_pending: Vec<(crate::WorkspacePath, crate::ViewState)>,
    workspace_report: crate::WorkspaceReport,
    /// Set while `set_window_visible(false)` hides the selected root: native
    /// hiding suspends presentation, so modal sessions stay open.
    native_hiding: bool,
    /// Cleanup failures retained independently of retired native windows.
    shutdown_errors: Vec<RuntimeError>,
    /// Values kept until shutdown (`Runtime::keep_alive`), dropped last-kept first.
    kept: Vec<Box<dyn std::any::Any>>,
    /// Background work started with `Runtime::spawn`, created on first use.
    background: Option<application::Background>,
    /// Running interval timers (`Runtime::start_interval`), by serial.
    intervals: BTreeMap<u64, application::Interval>,
    interval_serial: u64,
    /// Timers whose tick runs now, out of `intervals` but still counted.
    intervals_ticking: Rc<Cell<usize>>,
}

/// Shows the primary window, not the component tree or the application's
/// state. Inspect the tree with [`Runtime::inspect`].
impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("primary_window", &self.primary_window)
            .finish_non_exhaustive()
    }
}

impl Runtime {
    /// Current elapsed scheduler time, advanced by `flush`. Reading does not
    /// capture inspection state, perform I/O or schedule work.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.shared.now.get()
    }
    pub(crate) fn layout_density(&self, node: &Rc<Node>) -> crate::Density {
        let mut theme = self.shared.theme.borrow_mut();
        theme.track_metrics(node);
        theme.density
    }
    pub(crate) fn metric(&self, node: &Rc<Node>, role: crate::MetricRole) -> f32 {
        let mut theme = self.shared.theme.borrow_mut();
        theme.track_metrics(node);
        theme.active_metrics().metric(role)
    }
    /// Prepares plain text at `node`'s raster scale, replacing the request's.
    pub(crate) fn prepare_text(
        &self,
        node: &Node,
        text: &str,
        request: crate::text::TextRequest<'_>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Text, None, "");
        self.text.prepare(text, request.scale(node.raster_scale()))
    }
    pub(crate) fn prepare_paragraph(
        &self,
        node: &Node,
        text: &str,
        request: crate::text::TextRequest<'_>,
        direction: crate::ParagraphDirection,
    ) -> Result<crate::ParagraphLayout, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Text, None, "");
        self.text
            .with_service(|s| s.paragraph(text, request.scale(node.raster_scale()), direction))
    }
    /// Prepares plain text to fit a width at `node`'s raster scale.
    pub(crate) fn prepare_fitted_text(
        &self,
        node: &Node,
        text: &str,
        request: crate::text::TextRequest<'_>,
        width: f32,
        overflow: crate::TextOverflow,
    ) -> Result<crate::FittedText, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Text, None, "");
        self.text
            .fit(text, request.scale(node.raster_scale()), width, overflow)
    }
    /// Prepares rich text at `node`'s raster scale, replacing the request's.
    pub(crate) fn prepare_rich_text(
        &self,
        node: &Node,
        text: &crate::RichText,
        request: crate::text::TextRequest<'_>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Text, None, "");
        self.text
            .prepare_rich(text, request.scale(node.raster_scale()))
    }

    /// Most marker outlines [`DebugOverlay::Issues`](crate::DebugOverlay::Issues)
    /// draws in one window; the badge counts the rest.
    pub const MAX_OVERLAY_MARKERS: usize = 64;

    /// Most components [`DebugOverlay::Boxes`](crate::DebugOverlay::Boxes)
    /// outlines in one window.
    pub const MAX_OVERLAY_BOXES: usize = 1024;

    /// Runs a fallible application event and records its reported success/failure.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// Unlike `event`, this can inspect the closure's Result. Delivery failures
    /// remain the outer runtime error; application failures remain the inner error.
    /// Generic `event` records only `Dispatched`, not an invented success result.
    ///
    /// # Errors
    /// Those of [`Self::event`]: target refusals before anything changes, and
    /// later focus-transfer errors after focus has moved, in both cases without
    /// calling the closure or recording its outcome.
    pub fn try_event<R, E: std::fmt::Display>(
        &mut self,
        id: &WidgetId,
        event: impl FnOnce(&mut EventContext) -> Result<R, E>,
    ) -> Result<Result<R, E>, RuntimeError> {
        let result = self.event(id, event)?;
        self.shared.record(
            crate::EventKind::Application,
            Some(id.0.serial),
            None,
            || match &result {
                Ok(_) => crate::EventStatus::Succeeded,
                Err(error) => crate::EventStatus::Failed(error.to_string()),
            },
        );
        Ok(result)
    }

    /// Supplies native logical window size and DPI scale before application zoom.
    /// Changes invalidate layout at the next flush; active gestures cancel before
    /// geometry changes. Do not pass an already zoomed viewport back to this method.
    ///
    /// A host presenting to a native surface builds the viewport with
    /// [`Viewport::from_physical`](crate::Viewport::from_physical), which retains
    /// the operating system's physical extent; zoom leaves that extent unchanged,
    /// and [`Viewport::physical`](crate::Viewport::physical) is what the surface is
    /// sized from.
    ///
    /// The desktop adapter calls this automatically, before it first flushes.
    /// Headless callers can supply a viewport to test custom drawing; until
    /// they do, layout runs against an empty one. Hidden components retain
    /// dirtiness.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown; `WriteDuringInspection` from a
    /// [`command_enabled`](Self::command_enabled) predicate, which runs during
    /// inspection;
    /// `WriteDuringDelivery` from inside a parameter delivery callback; and
    /// `Geometry(GeometryError::NonFinite)` when the viewport divided by the
    /// UI zoom overflows. Update, layout and paint run inside the runtime's
    /// own `&mut self` methods, so their phase errors cannot reach this
    /// `&self` method.
    pub fn set_viewport(&self, viewport: crate::Viewport) -> Result<(), RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Viewport, None, "");
        self.shared.writable()?;
        self.native_viewport(viewport)?;
        if self.entries.is_empty() {
            self.window.shared.geometry_change.set(None);
            self.window.shared.layout_pending.set(false);
        }
        Ok(())
    }

    /// Creates an empty runtime configured with `fonts` for its entire lifetime,
    /// with no scheduled work, workers or timers.
    ///
    /// Changing the font source later requires a new runtime; within one runtime,
    /// register additional fonts and override semantic roles through
    /// [`Self::fonts`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{FontRole, FontSource, Runtime, RuntimeError, TextError};
    /// let ui = Runtime::with_fonts(FontSource::none());
    /// assert_eq!(
    ///     ui.fonts().default_font(FontRole::Body),
    ///     Err(RuntimeError::Text(TextError::NoFont)),
    /// );
    /// ```
    #[must_use]
    pub fn with_fonts(fonts: crate::FontSource) -> Self {
        let text = Rc::new(crate::text::TextCache::new(fonts));
        let shared = Rc::new(Shared {
            failure: RefCell::new(None),
            tasks: RefCell::new(std::collections::VecDeque::new()),
            task_dispatching: Cell::new(false),
            computations: RefCell::new(BTreeMap::new()),
            application_modal: Cell::new(None),
            command_dispatching: Cell::new(false),
            command_requests: RefCell::new(Vec::new()),
            reveal_dispatching: Cell::new(false),
            reveal_requests: RefCell::new(std::collections::VecDeque::new()),
            presentation_requests: RefCell::new(Vec::new()),
            windows: RefCell::new(Vec::new()),
            modifiers: Cell::new(crate::Modifiers::default()),
            zoom: Cell::new(settings::UiZoom::default()),
            settings_signals: settings::SettingsSignals::default(),
            theme: RefCell::new(theme::State::default()),
            font_subscribers: RefCell::new(fonts::FontSubscribers::default()),
            requested_removals: RefCell::new(BTreeMap::new()),
            requested_moves: RefCell::new(Vec::new()),
            requested_children: RefCell::new(Vec::new()),
            requested_text_commands: RefCell::new(Vec::new()),
            drag_request: RefCell::new(None),
            drag_source: Cell::new(None),
            drag_lost: Cell::new(false),
            shutting_down: Cell::new(false),
            overlay: Cell::new(crate::DebugOverlay::Off),
            motion: Cell::new(settings::MotionPreference::default()),
            text_rendering: Cell::new(settings::TextRenderingMode::default()),
            motion_subscribers: RefCell::new(Vec::new()),
            strings: RefCell::new(crate::UiStrings::english()),
            history: RefCell::new(crate::tooling::diagnostics::History::default()),
            profiler: crate::tooling::profiling::Profiler::default(),
            phase: Cell::new(Phase::Idle),
            closed: Cell::new(false),
            now: Cell::new(Duration::ZERO),
            scale_settle: Cell::new(None),
            font_search: Cell::new(None),
            font_search_rest: Cell::new(None),
            stretched: RefCell::new(Vec::new()),
            text: text.clone(),
            clipboard: RefCell::new(None),
            sources: RefCell::new(Vec::new()),
            active_sources: RefCell::new(BTreeMap::new()),
            source_visibility_dirty: Cell::new(false),
            source_serial: Cell::new(0),
            wake: crate::live_data::series::Wake::default(),
            source_wake_carry: Cell::new(false),
            mailboxes: RefCell::new(Vec::new()),
            mailbox_dispatching: Cell::new(false),
            inspection_services: RefCell::new(Vec::new()),
            answer_depth: Cell::new(0),
            capture_support: Cell::new(false),
            captures: RefCell::new(Vec::new()),
            next_capture: Cell::new(1),
            deferred: RefCell::new(Vec::new()),
            notifications: RefCell::new(Vec::new()),
            notification_settlement: Cell::new(false),
            notification_input: RefCell::new(None),
            notification_origin: RefCell::new(None),
        });
        let window = native_windows::WindowData::new(1, Rc::downgrade(&shared));
        let primary_window = native_windows::NativeWindowId(window.shared.clone());
        shared
            .windows
            .borrow_mut()
            .push(Rc::downgrade(&primary_window.0));
        Self {
            held_registrations: BTreeMap::new(),
            held_owners: BTreeMap::new(),
            held_serial: 0,
            suppressed_keys: std::collections::BTreeSet::new(),
            command_presses: BTreeMap::new(),
            commands: BTreeMap::new(),
            command_serial: 0,
            primary_window: primary_window.clone(),
            window,
            parked_windows: BTreeMap::new(),
            surface_admissions: 0,
            window_serial: 1,
            flush_state: Rc::default(),
            text,
            #[cfg(debug_assertions)]
            validator: crate::tooling::validation::development::Validator::default(),
            parameters: RefCell::new(Vec::new()),
            keyboard: crate::KeyboardState::default(),
            parameter_ids: std::collections::HashSet::new(),
            shared,
            entries: BTreeMap::new(),
            keys: BTreeMap::new(),
            homes: BTreeMap::new(),
            serial: 0,
            structure_generation: 0,
            drag: None,
            workspace_pending: Vec::new(),
            workspace_report: crate::WorkspaceReport::default(),
            native_hiding: false,
            shutdown_errors: Vec::new(),
            kept: Vec::new(),
            background: None,
            intervals: BTreeMap::new(),
            interval_serial: 0,
            intervals_ticking: Rc::new(Cell::new(0)),
        }
    }

    /// Creates a signal owned by this runtime. Values may be general application data.
    #[must_use]
    pub fn signal<T>(&self, value: T) -> Signal<T> {
        Signal::new(self.shared.clone(), value)
    }

    /// Adopts the consumer half of a series bridge as a UI-thread source.
    ///
    /// The runtime drains it while a visible component subscribes through
    /// [`UpdateContext::read_series`]; see [`SeriesSource`](crate::SeriesSource) for
    /// the schedule.
    /// The endpoint half goes to the producer thread.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Capacity, Delivery, Runtime, SeriesConfig, Timestamp, series_bridge};
    ///
    /// let runtime = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let config = SeriesConfig::new(Capacity::new(256)?);
    /// let (mut endpoint, consumer) = series_bridge::<f32>(config);
    /// let source = runtime.series_source(consumer, Delivery::Polled);
    /// let producer = std::thread::spawn(move || {
    ///     let _ = endpoint.publish(0.5, Timestamp::new(1));
    /// });
    /// producer.join().expect("producer");
    /// // Nothing subscribes yet, so nothing was drained and nothing is scheduled.
    /// assert_eq!(runtime.next_deadline(), None);
    /// assert!(source.telemetry()?.latest.is_none());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use = "dropping the last clone of the source closes the bridge"]
    pub fn series_source<T: crate::LiveItem>(
        &self,
        consumer: crate::SeriesConsumer<T>,
        delivery: crate::Delivery,
    ) -> crate::SeriesSource<T> {
        crate::SeriesSource::new(&self.shared, consumer, delivery)
    }

    /// Returns a `Send` handle that asks the runtime to drain notified sources.
    ///
    /// Without
    /// [`HostIntegration::set_wake_delivery`](crate::host::HostIntegration::set_wake_delivery) a
    /// notification only marks the
    /// runtime due, which [`Self::next_deadline`] reports; a host that sleeps
    /// on an event loop installs delivery so the notification also wakes it.
    #[must_use]
    pub fn live_waker(&self) -> crate::LiveWaker {
        self.shared.wake.waker()
    }

    /// Creates a bounded mailbox that delivers owned values from other threads to
    /// `handler` on this runtime's thread.
    ///
    /// Timing class: [at the next flush](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#at-the-next-flush).
    ///
    /// Hand [`Mailbox::sender`](crate::Mailbox::sender) handles to workers; each
    /// accepted value wakes the host like a [`LiveWaker`](crate::LiveWaker) and
    /// reaches `handler`, in order, with `&mut Runtime`, at the start of a
    /// later [`Self::flush`], after live-data sources are drained and before
    /// components update, so values the handler writes to signals are shown by
    /// that flush. While no window can flush, for example while every window is
    /// hidden, the host delivers them in
    /// [`HostIntegration::service_application`](crate::host::HostIntegration::service_application)
    /// instead; there live sources drain first only when no root is shown.
    ///
    /// The handler may call any runtime operation, including those that flush,
    /// such as reconciling children or invoking a command; a flush nested in a
    /// handler delivers no further mailbox values. A delivery hands over only
    /// what was queued when it began: all inbox frontiers are captured before
    /// any handler runs, so sends between handlers wait for the next delivery
    /// regardless of mailbox registration order. Concurrent worker sends are
    /// included only if accepted before their inbox's frontier is captured. A
    /// handler that selects another window has the previous one selected again
    /// afterwards, if it is still open. A handler error is returned from that
    /// flush or service; the value it was given is consumed and the rest stay
    /// queued for the next delivery. The contract is in `docs/contracts.md`.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Capacity, Component, Element, ReadSignal, Runtime, RuntimeError, UpdateContext};
    /// use std::time::Duration;
    /// struct Leaf;
    /// impl Component for Leaf {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Account(ReadSignal<bool>);
    /// impl Component for Account {
    ///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         let key = if cx.read(&self.0)? { "greeting" } else { "sign-in" };
    ///         cx.request_children(vec![Element::new(key, Leaf)]);
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let signed_in = ui.signal(false);
    /// let root = ui.mount_tree(Element::new("account", Account(signed_in.read_only())))?;
    /// let (answers, replies) = std::sync::mpsc::channel();
    /// // A tool thread signs in and asks whether the greeting is now shown.
    /// let mailbox = ui.mailbox(Capacity::new(4)?, move |ui, sign_in: bool| {
    ///     signed_in.set(sign_in)?;
    ///     ui.flush(ui.now())?;
    ///     let _ = answers.send(ui.find(&root, &["greeting"])?.is_some());
    ///     Ok(())
    /// })?;
    /// let sender = mailbox.sender();
    /// std::thread::spawn(move || sender.send(true)).join().unwrap()?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(replies.try_recv()?, true);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns `Closed` after shutdown, `WriteDuringInspection` from a
    /// [`command_enabled`](Self::command_enabled) predicate and
    /// `WriteDuringDelivery` from inside a parameter delivery callback. The other phase errors cannot reach this
    /// `&self` method, as for [`Self::set_viewport`].
    pub fn mailbox<T: Send + 'static>(
        &self,
        capacity: crate::Capacity,
        handler: impl FnMut(&mut Runtime, T) -> Result<(), RuntimeError> + 'static,
    ) -> Result<crate::Mailbox<T>, RuntimeError> {
        self.shared.writable()?;
        let (mailbox, deliverable) =
            crate::Mailbox::new(capacity, handler, self.shared.wake.waker());
        let mut mailboxes = self.shared.mailboxes.borrow_mut();
        mailboxes.retain(|weak| weak.strong_count() > 0);
        mailboxes.push(deliverable);
        Ok(mailbox)
    }

    /// Creates an [`InspectionService`](crate::InspectionService) whose
    /// clients ask this runtime for snapshots, queries, profiles, validation
    /// reports and workspace captures from other threads.
    ///
    /// The queue holds at most `capacity` unanswered requests; nothing is
    /// preallocated and no thread or timer starts. Requests are answered at
    /// the end of each flush, and an accepted request makes the runtime due
    /// in [`next_deadline`](Self::next_deadline) and wakes the host through
    /// the same delivery a [`UiSender`](crate::UiSender) uses.
    ///
    /// # Errors
    /// Returns `Closed` after shutdown, `WriteDuringInspection` from a
    /// [`command_enabled`](Self::command_enabled) predicate and
    /// `WriteDuringDelivery` from inside a parameter delivery callback. The other phase errors cannot reach this
    /// `&self` method, as for [`Self::set_viewport`].
    pub fn inspection_service(
        &self,
        capacity: crate::Capacity,
    ) -> Result<crate::InspectionService, RuntimeError> {
        self.shared.writable()?;
        let (service, weak) = crate::InspectionService::new(capacity, self.shared.wake.waker());
        let mut services = self.shared.inspection_services.borrow_mut();
        services.retain(|weak| weak.strong_count() > 0);
        services.push(weak);
        Ok(service)
    }

    // Documented on `crate::host::HostIntegration::service_inspection`.
    pub(crate) fn service_inspection(&mut self) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        if self.flush_state.depth.get() > 0 || self.shared.answer_depth.get() > 0 {
            return Err(RuntimeError::BorrowConflict);
        }
        // Consume the wake that triggered this service call so subsequent
        // cross-thread inspection requests observe a fresh wake edge; if a
        // root is shown, carry the wake so live sources still drain on flush.
        let woke = self.shared.wake.reset();
        if woke && self.any_root_shown() {
            self.shared.source_wake_carry.set(true);
        }
        let shared = self.shared.clone();
        shared.answer_inspection(self, None);
        Ok(())
    }

    // Documented on `crate::host::HostIntegration::set_wake_delivery`.
    pub(crate) fn set_wake_delivery(&self, deliver: impl Fn() -> bool + Send + Sync + 'static) {
        self.shared.wake.set_delivery(Box::new(deliver));
    }

    fn check(&self, id: &WidgetId) -> Result<(), RuntimeError> {
        if !Rc::ptr_eq(&self.shared, &id.0.shared) {
            return Err(RuntimeError::ForeignRuntime);
        }
        if !id.0.mounted.get() {
            return Err(RuntimeError::Unmounted);
        }
        Ok(())
    }

    /// Dispatches a general event closure to a visible mount and focuses it.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// Switching focus first cancels the old component's active gestures. The
    /// closure may write signals or begin/edit parameter gestures. Its return
    /// value is passed through; fallible closures therefore yield a nested result.
    ///
    /// # Errors
    /// The refusals of [`Self::focus`] (a runtime phase error,
    /// [`RuntimeError::ForeignRuntime`], [`RuntimeError::Unmounted`],
    /// [`RuntimeError::Hidden`] or [`RuntimeError::ModalBlocked`]) come before
    /// executing user code, leaving focus and the selected window unchanged.
    /// The errors [`Self::focus`] forwards after the transfer, from
    /// [`Component::focus_lost`], [`Component::focus_within_changed`],
    /// [`Component::reveal`] or the flush that settles a scrolled ancestor,
    /// are returned after focus has moved to the target, without running the
    /// closure.
    pub fn event<R>(
        &mut self,
        id: &WidgetId,
        event: impl FnOnce(&mut EventContext) -> R,
    ) -> Result<R, RuntimeError> {
        let _timing = self.profile_target(id, crate::ProfileOperation::Application);
        self.focus(id).inspect_err(|error| {
            self.shared
                .record(crate::EventKind::Dispatch, None, None, || {
                    crate::EventStatus::Failed(error.to_string())
                })
        })?;
        id.0.input_cancelled.set(false);
        let result = event(&mut EventContext { node: id.0.clone() });
        self.shared
            .record(crate::EventKind::Dispatch, Some(id.0.serial), None, || {
                crate::EventStatus::Dispatched
            });
        Ok(result)
    }

    /// Changes presentation visibility, retaining component state and subscriptions.
    ///
    /// Hidden dirtiness accumulates but never schedules evaluation. Hiding cancels
    /// edit ownership and deadlines. Showing schedules one layout/paint refresh
    /// with current binding values; a component may then resume live scheduling.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime, `Unmounted` for an
    /// unmounted ID, which every ID is after shutdown, and
    /// `WriteDuringDelivery` from inside a parameter delivery callback, such as
    /// a sink that holds the runtime in a shared cell.
    pub fn set_visible(&mut self, id: &WidgetId, visible: bool) -> Result<(), RuntimeError> {
        let previous = self.current_window();
        self.select_window(&self.window_of(id)?)?;
        let result = self.set_visible_selected(id, visible);
        self.select_window(&previous)?;
        result
    }
    fn set_visible_selected(&mut self, id: &WidgetId, visible: bool) -> Result<(), RuntimeError> {
        let _timing = self.profile_target(id, crate::ProfileOperation::Visibility);
        self.shared.writable()?;
        self.check(id)?;
        id.0.local_visible.set(visible);
        let parent_visible = id.0.presentation_parent().map_or_else(
            || self.window.shared.visible.get(),
            |parent| parent.visible.get(),
        );
        let allowed = id.0.presentation_parent_serial().is_none_or(|serial| {
            self.entries[&serial]
                .component
                .child_visible(&self.entries[&id.0.serial].key)
        });
        self.refresh_visibility(id.0.serial, parent_visible && allowed);
        if let Some(parent) = id.0.presentation_parent() {
            parent.invalidate(Invalidation::Layout);
        }
        #[cfg(debug_assertions)]
        self.refresh_validation();
        Ok(())
    }

    /// Recursively releases a mount and descendants, children before their parent.
    ///
    /// Teardown, including the dismissal of a transient surface the subtree owns,
    /// completes inside this call. Failed cleanup callbacks retain typed errors
    /// for later flushes on a surviving window, or the shutdown report; they
    /// keep a visible surviving window due until consumed and never retry
    /// the removed owner.
    /// [`Runtime::next_deadline`] reports work afterwards only for what survives:
    /// a remaining parent that must arrange its other children, or focus that was
    /// inside the subtree and has to be restored, or a retained cleanup error.
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Runtime`]), [`RuntimeError::ForeignRuntime`]
    /// for an ID of another runtime or [`RuntimeError::Unmounted`] for an
    /// already unmounted one. Its old identity remains invalid after another
    /// component is mounted using the same logical key.
    pub fn unmount(&mut self, id: &WidgetId) -> Result<(), RuntimeError> {
        let _timing = self.profile_target(id, crate::ProfileOperation::Unmount);
        self.shared.writable()?;
        self.check(id)?;
        if let Some(parent) = id.0.logical_parent() {
            if let Some(entry) = self.entries.get_mut(&parent.serial) {
                entry.children.retain(|serial| *serial != id.0.serial);
                entry
                    .raised_children
                    .retain(|serial| *serial != id.0.serial);
            }
            parent.invalidate(Invalidation::Layout);
        }
        self.remove_subtree(id.0.serial);
        #[cfg(debug_assertions)]
        self.refresh_validation();
        Ok(())
    }

    // Documented on `crate::host::HostIntegration::invalidate`.
    pub(crate) fn invalidate(&self, id: &WidgetId, kind: Invalidation) -> Result<(), RuntimeError> {
        self.check(id)?;
        id.0.invalidate(kind);
        Ok(())
    }
}

impl Runtime {
    /// Permanently closes the runtime, canceling input and unmounting all lifetime
    /// roots before native resources are destroyed. Idempotent; subsequent runtime
    /// mutations fail with Closed. Signal observers and host services are released.
    /// Active and pending drags deliver cancellation while participants are mounted;
    /// targets are told to leave before the source receives its terminal outcome.
    /// Cleanup continues after callback failure. The first error per cancelled drag
    /// operation and other queued cleanup errors remain available through
    /// [`HostIntegration::take_shutdown_errors`](crate::host::HostIntegration::take_shutdown_errors). New drags are refused during teardown.
    pub fn shutdown(&mut self) {
        if self.shared.closed.get() {
            return;
        }
        self.shared.shutting_down.set(true);
        self.retain_shutdown_errors();
        self.cancel_drag_infallibly();
        self.retain_shutdown_errors();
        self.shared.wake.close();
        self.shared.tasks.borrow_mut().clear();
        self.shared.scale_settle.set(None);
        self.shared.stretched.borrow_mut().clear();
        self.shared.computations.borrow_mut().clear();
        let mailboxes: Vec<_> = self
            .shared
            .mailboxes
            .borrow_mut()
            .drain(..)
            .filter_map(|weak| weak.upgrade())
            .collect();
        let services: Vec<_> = self
            .shared
            .inspection_services
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for service in services {
            service.close();
        }
        // Each unanswered capture cancels its waiter as it drops.
        self.shared.captures.borrow_mut().clear();
        for mailbox in mailboxes {
            mailbox.close();
        }

        self.cancel_held(crate::HeldCancellation::Shutdown);
        self.held_registrations.clear();
        let roots: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, e)| e.node.logical_parent_serial().is_none())
            .map(|(id, _)| *id)
            .collect();
        for serial in roots {
            self.remove_subtree(serial);
        }
        for window in self.native_windows() {
            window.0.mounted.set(false);
        }
        self.window.shared.pending.borrow_mut().clear();
        self.shared.presentation_requests.borrow_mut().clear();
        let requests = std::mem::take(&mut *self.shared.command_requests.borrow_mut());
        for request in requests {
            request.cancel();
        }
        let reveals = std::mem::take(&mut *self.shared.reveal_requests.borrow_mut());
        for request in reveals {
            request.cancel();
        }
        self.commands.clear();
        self.command_presses.clear();
        // Parameters end their edits and deliver the terminal notifications
        // while reads still work, then release their sinks.
        self.shared.dispatch_deferred();
        let parameters: Vec<_> = self
            .parameters
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for parameter in parameters {
            parameter.shut_down();
        }
        self.retain_shutdown_errors();
        self.window.restore_focus = false;
        self.window.shared.layout_pending.set(false);
        self.window.shared.stack_hover_pending.set(false);
        self.shared.source_wake_carry.set(false);
        self.shared.closed.set(true);
        self.shared.font_subscribers.borrow_mut().0.clear();
        self.text.clear();
        let clipboard = self.shared.clipboard.borrow_mut().take();
        drop(clipboard);
        self.shut_down_application_services();
    }

    // Documented on `crate::host::HostIntegration::take_shutdown_errors`.
    #[must_use]
    pub(crate) fn take_shutdown_errors(&mut self) -> Vec<RuntimeError> {
        if !self.shared.closed.get() {
            return Vec::new();
        }
        std::mem::take(&mut self.shutdown_errors)
    }

    fn retain_shutdown_errors(&mut self) {
        self.shutdown_errors
            .extend(self.window.drain_cleanup_errors());
        for window in self.parked_windows.values_mut() {
            self.shutdown_errors.extend(window.drain_cleanup_errors());
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod active_source_tests;

#[cfg(test)]
mod clipboard_tests;
