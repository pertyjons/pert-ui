//! What each presentation root keeps: what its components share, and what only
//! the runtime uses.

use crate::runtime::{
    FocusRequest, Node, NodeSlot, PRESENTATION_INTERVAL, RuntimeError, Shared, WidgetId,
    native_windows::NativeWindowOptions,
    schedule::Schedule,
    surfaces::{self, HelpSides},
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::{Rc, Weak},
    time::Duration,
};

pub(in crate::runtime) struct WindowShared {
    /// The runtime that created this root, compared by address only, so a
    /// foreign identity is told apart from a retired one of this runtime.
    pub(in crate::runtime) runtime: Weak<Shared>,
    pub(in crate::runtime) presentation_rate: Cell<Option<crate::PresentationRate>>,
    pub(in crate::runtime) presentation_interval: Cell<Duration>,
    pub(in crate::runtime) serial: u64,
    pub(in crate::runtime) command_target: NodeSlot,
    pub(in crate::runtime) mounted: Cell<bool>,
    pub(in crate::runtime) visible: Cell<bool>,
    pub(in crate::runtime) native_viewport: Cell<crate::Viewport>,
    /// The title a detached window opened with, from its options; `None`
    /// for the main window.
    pub(in crate::runtime) opening_title: RefCell<Option<String>>,
    /// The title last asked for, by the options or a request.
    pub(in crate::runtime) title: RefCell<Option<String>>,
    pub(in crate::runtime) geometry_change: Cell<Option<f64>>,
    pub(in crate::runtime) theme_geometry_change: Cell<bool>,
    pub(in crate::runtime) scene_dirty: Cell<bool>,
    /// Optional host-supplied clear color overriding the active theme's
    /// `ColorRole::Background` when composing this window's `DisplayList`.
    pub(in crate::runtime) scene_background: Cell<Option<crate::Color>>,
    pub(in crate::runtime) stack_hover_pending: Cell<bool>,
    /// Whether the last pointer event went to a capture owner that the pointer
    /// was not over.
    pub(in crate::runtime) captured_elsewhere: Cell<bool>,
    pub(in crate::runtime) capture: Cell<Option<u64>>,
    pub(in crate::runtime) requested_focus: RefCell<Option<FocusRequest>>,
    pub(in crate::runtime) held_buttons: Cell<usize>,
    pub(in crate::runtime) pointer_position: Cell<Option<crate::Point>>,
    /// The focused component, as the handles that share this window see it.
    pub(in crate::runtime) focused: NodeSlot,
    pub(in crate::runtime) viewport: Cell<crate::Viewport>,
    pub(in crate::runtime) layout_pending: Cell<bool>,
    pub(in crate::runtime) pending: RefCell<BTreeMap<u64, Weak<Node>>>,
    /// The updates the window's components asked for with a delay.
    pub(in crate::runtime) deadlines: Schedule,
    /// The event-phase timers of the window's components.
    pub(in crate::runtime) timers: Schedule,
    /// The nodes of this window whose last measurement changed since its last
    /// successful layout, which development validation records after the
    /// next one. Bounded by the window's mounted nodes.
    #[cfg(debug_assertions)]
    pub(in crate::runtime) measure_changes: RefCell<std::collections::BTreeSet<u64>>,
}

pub(in crate::runtime) struct WindowData {
    pub(in crate::runtime) detached_root: Option<WidgetId>,
    /// What a redock of this detached window focuses: what was focused last in
    /// it, at first what was focused when the view was detached.
    pub(in crate::runtime) return_focus: Option<WidgetId>,
    pub(in crate::runtime) options: Option<NativeWindowOptions>,
    pub(in crate::runtime) shared: Rc<WindowShared>,
    pub(in crate::runtime) focus_errors: std::collections::VecDeque<RuntimeError>,
    /// Ancestors last told that focus is within them, innermost first. A
    /// cancellation that clears focus leaves the ones it did not cancel, hide
    /// or remove here, so focus returning inside them tells them nothing new.
    pub(in crate::runtime) focus_within: Vec<u64>,
    /// Components currently marked `hover_within == true`, innermost first.
    /// Diffed in `update_hover_path` so hiding, unmounting or reparenting a
    /// hovered leaf still clears surviving former ancestors.
    pub(in crate::runtime) hover_within: Vec<u64>,
    /// Visible opt-ins in navigation order at the last surface synchronization.
    pub(in crate::runtime) unfocused_keys: Vec<u64>,
    pub(in crate::runtime) surfaces: Vec<surfaces::ActiveSurface>,
    /// Whether hiding this window suspended a modal, which gets focus again
    /// once the window is shown.
    pub(in crate::runtime) resume_modal: bool,
    /// What had focus in an open modal when focus was last cleared.
    pub(in crate::runtime) resume_focus: Option<WidgetId>,
    pub(in crate::runtime) surface_error: Option<RuntimeError>,
    pub(in crate::runtime) deferred_surface_dismissals: BTreeMap<u64, crate::SurfaceDismissal>,
    pub(in crate::runtime) help_sides: HelpSides,
    /// Failed help dismissals of the current pointer press, kept out of the
    /// flushes inside its dispatch and reported once it is complete.
    pub(in crate::runtime) help_errors: Vec<RuntimeError>,
    pub(in crate::runtime) surface_focus: Option<u64>,
    pub(in crate::runtime) dismissed_buttons: std::collections::BTreeSet<crate::PointerButton>,
    /// Held pointer buttons whose press was claimed by the UI (hit on a
    /// non-pass-through component, active capture/drag, popup/modal outside
    /// press, or blocking application modal), latched until release or input
    /// cancellation so an embedded host never receives orphaned drags or
    /// releases.
    pub(in crate::runtime) claimed_buttons: std::collections::BTreeSet<crate::PointerButton>,
    /// Held pointer buttons, each with the number of its press.
    pub(in crate::runtime) buttons: BTreeMap<crate::PointerButton, u64>,
    /// How many presses the window has been given.
    pub(in crate::runtime) presses: u64,
    pub(in crate::runtime) pointer_target: Option<WidgetId>,
    pub(in crate::runtime) restore_focus: bool,
    /// Presentation ancestors, innermost first, of the component whose focus
    /// a cancellation cleared; `restore_focus` tries them before moving on.
    pub(in crate::runtime) focus_fallback: Vec<Weak<Node>>,
    /// Whether the focused component was focusable when it received focus;
    /// explicit focus on a non-focusable component is left alone.
    pub(in crate::runtime) focus_was_focusable: bool,
    pub(in crate::runtime) focus: Option<WidgetId>,
}
impl WindowData {
    /// The data of a root that presents nothing yet.
    pub(in crate::runtime) fn new(shared: Rc<WindowShared>) -> Self {
        Self {
            shared,
            detached_root: None,
            return_focus: None,
            options: None,
            focus_errors: VecDeque::new(),
            focus_within: Vec::new(),
            hover_within: Vec::new(),
            unfocused_keys: Vec::new(),
            surfaces: Vec::new(),
            resume_modal: false,
            resume_focus: None,
            surface_error: None,
            deferred_surface_dismissals: BTreeMap::new(),
            help_sides: HelpSides::default(),
            help_errors: Vec::new(),
            surface_focus: None,
            dismissed_buttons: BTreeSet::new(),
            claimed_buttons: BTreeSet::new(),
            buttons: BTreeMap::new(),
            presses: 0,
            pointer_target: None,
            restore_focus: false,
            focus_fallback: Vec::new(),
            focus_was_focusable: false,
            focus: None,
        }
    }
    /// Whether this window's next flush has presentation to settle, a queued
    /// callback error to return or focus to restore.
    pub(in crate::runtime) fn unsettled(&self) -> bool {
        self.shared.presentation_pending()
            || !self.focus_errors.is_empty()
            || self.surface_error.is_some()
            || self.restore_focus
    }
    // Focus failures retain FIFO order, followed by the earliest coalesced
    // surface failure. This does not imply cross-window chronological ordering.
    pub(in crate::runtime) fn drain_cleanup_errors(
        &mut self,
    ) -> impl Iterator<Item = RuntimeError> + '_ {
        self.focus_errors.drain(..).chain(self.surface_error.take())
    }
    /// When this window's work is due, `now` for work that waits already.
    pub(in crate::runtime) fn deadline(&self, now: Duration) -> Option<Duration> {
        if !self.shared.visible.get() {
            return None;
        }
        if self.unsettled() {
            Some(now)
        } else {
            self.shared.scheduled()
        }
    }
}

impl WindowShared {
    pub(in crate::runtime) fn new(serial: u64, runtime: Weak<Shared>) -> Rc<Self> {
        Rc::new(Self {
            runtime,
            serial,
            presentation_rate: Cell::new(None),
            presentation_interval: Cell::new(PRESENTATION_INTERVAL),
            command_target: NodeSlot::default(),
            mounted: Cell::new(true),
            visible: Cell::new(true),
            native_viewport: Cell::default(),
            opening_title: RefCell::default(),
            title: RefCell::default(),
            geometry_change: Cell::new(None),
            theme_geometry_change: Cell::new(false),
            scene_dirty: Cell::new(false),
            scene_background: Cell::new(None),
            stack_hover_pending: Cell::new(false),
            captured_elsewhere: Cell::new(false),
            capture: Cell::new(None),
            requested_focus: RefCell::default(),
            held_buttons: Cell::new(0),
            pointer_position: Cell::new(None),
            focused: NodeSlot::default(),
            viewport: Cell::default(),
            layout_pending: Cell::new(false),
            pending: RefCell::default(),
            deadlines: Schedule::new(|node| &node.deadline),
            timers: Schedule::new(|node| &node.timer),
            #[cfg(debug_assertions)]
            measure_changes: RefCell::default(),
        })
    }
    pub(in crate::runtime) fn focused_serial(&self) -> Option<u64> {
        Some(self.focused.get()?.serial)
    }
    /// Asks for focus after pending updates and layout, instead of any earlier
    /// request.
    pub(in crate::runtime) fn request_focus(&self, node: &Rc<Node>, within: bool) {
        self.requested_focus
            .replace(Some(FocusRequest::new(node, within)));
    }
    /// The component that a pending request asks focus for.
    pub(in crate::runtime) fn requested_focus(&self) -> Option<Rc<Node>> {
        self.requested_focus.borrow().as_ref()?.target()
    }
    /// Forgets a requested focus on one of the components that `gone` names.
    pub(in crate::runtime) fn withdraw_focus_request(&self, gone: &BTreeSet<u64>) {
        if self
            .requested_focus()
            .is_some_and(|node| gone.contains(&node.serial))
        {
            self.requested_focus.take();
        }
    }
    /// The component that commands apply to, while it is shown here.
    pub(in crate::runtime) fn current_command_target(self: &Rc<Self>) -> Option<Rc<Node>> {
        self.command_target
            .get()
            .filter(|node| node.mounted.get() && node.visible.get() && node.in_window(self))
    }
    /// When the first of this window's components that wait for a time is due.
    pub(in crate::runtime) fn scheduled(&self) -> Option<Duration> {
        self.deadlines
            .next()
            .into_iter()
            .chain(self.timers.next())
            .min()
    }
    /// Ends the pointer capture. What the pointer rests on, if not the owner,
    /// has not heard of it meanwhile, and does with the next hover refresh.
    pub(in crate::runtime) fn end_capture(&self) {
        if self.capture.take().is_some() && self.captured_elsewhere.get() {
            self.stack_hover_pending.set(true);
        }
    }
    /// Whether this window's components wait for update, layout or the hover
    /// refresh that follows layout.
    pub(in crate::runtime) fn presentation_pending(&self) -> bool {
        !self.pending.borrow().is_empty()
            || self.layout_pending.get()
            || self.stack_hover_pending.get()
    }
}
