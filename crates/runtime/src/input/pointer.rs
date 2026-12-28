//! Backend-independent pointer events and handled propagation.
use crate::Point;

/// Physical pointer button identity, independent of application actions.
///
/// New buttons are named as platforms report them, so matches need a wildcard
/// arm.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum PointerButton {
    /// Primary activation/drag button.
    Primary,
    /// Secondary/context-menu button.
    Secondary,
    /// Middle button.
    Middle,
    /// The mouse's side button for going back, as in a web browser.
    /// `HistoryNavigator` and
    /// `HistoryButtons` can react to it.
    Back,
    /// The mouse's side button for going forward, as in a web browser.
    Forward,
    /// Additional native button identifier, for buttons with no name above.
    Other(u16),
}
/// Pointer transition translated by the platform adapter.
///
/// New kinds of pointer input are added as platforms report them, so matches
/// need a wildcard arm.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum PointerKind {
    /// Position changed within the window. The native `App` coalesces motion to
    /// the latest position before a frame or a discrete input boundary; consumers
    /// must not depend on receiving every physical sample or crossed hover target.
    /// Direct `Runtime::pointer_input` calls are dispatched individually.
    ///
    /// After a layout or stacking change, or the end of a pointer capture, the
    /// runtime also delivers a move at the last position, marked by [`PointerEvent::is_refresh`], so a handler
    /// can receive the same position more than once and must not invalidate
    /// again when nothing it derives from the event changed.
    Move,
    /// The pointer left the receiving component: the platform sends it when
    /// the pointer leaves the window, and the runtime delivers one to the
    /// previous target whenever the hit target changes within the window. Hover
    /// clears while capture may continue; the position is the last known one.
    Leave,
    /// A physical button went down.
    Press(PointerButton),
    /// A button went up. Controls must require a matching armed press.
    Release(PointerButton),
    /// Logical scroll displacement; positive values move toward later content.
    Scroll(Point),
    /// One step of a touchpad pinch at the pointer: content under the pointer
    /// should grow by this factor. It is routed like `Scroll`, to the component
    /// under the pointer and on to its ancestors until one handles it, and is
    /// the same in every local space, so a view transform does not convert it.
    /// Components that do not zoom ignore it. The native `App` delivers it where
    /// the windowing layer reports pinch gestures, which is macOS today; on
    /// Windows a precision touchpad's pinch arrives as a scroll with Control
    /// held instead.
    Pinch(Magnification),
}

impl PointerKind {
    pub(crate) const fn operation(self) -> crate::ProfileOperation {
        match self {
            Self::Move => crate::ProfileOperation::PointerMove,
            Self::Press(_) | Self::Release(_) => crate::ProfileOperation::PointerButton,
            Self::Leave => crate::ProfileOperation::PointerLeave,
            Self::Scroll(_) | Self::Pinch(_) => crate::ProfileOperation::Scroll,
        }
    }
}

/// A validated relative change of magnification: finite and positive, where 1
/// changes nothing, 1.1 grows by a tenth and 0.9 shrinks by a tenth.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::Magnification;
/// assert_eq!(Magnification::new(1.25)?.get(), 1.25);
/// assert!(Magnification::new(0.0).is_err());
/// assert!(Magnification::new(f32::NAN).is_err());
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Magnification(f32);

// A validated factor is finite, so equality is total.
impl Eq for Magnification {}
impl PartialOrd for Magnification {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Magnification {
    /// Numeric order. `total_cmp` agrees with `<` and `==` here, because
    /// a factor is finite and positive, so never NaN or zero.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}
impl std::hash::Hash for Magnification {
    /// Hashes the bit pattern, which is unique per value because a factor is finite and positive, so never NaN or zero.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

impl Magnification {
    /// Validates a factor.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`](crate::GeometryError::NonFinite)
    /// for a non-finite factor and
    /// [`GeometryError::NonPositiveScale`](crate::GeometryError::NonPositiveScale)
    /// for zero or a negative one.
    pub fn new(factor: f32) -> Result<Self, crate::GeometryError> {
        if !factor.is_finite() {
            return Err(crate::GeometryError::NonFinite);
        }
        if factor <= 0.0 {
            return Err(crate::GeometryError::NonPositiveScale);
        }
        Ok(Self(factor))
    }
    /// The factor.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
}

impl TryFrom<f32> for Magnification {
    type Error = crate::GeometryError;
    /// Validates like [`Magnification::new`].
    fn try_from(factor: f32) -> Result<Self, Self::Error> {
        Self::new(factor)
    }
}

impl From<Magnification> for f32 {
    /// The factor, as [`Magnification::get`] returns it.
    fn from(factor: Magnification) -> Self {
        factor.0
    }
}
/// Owned pointer event with a validated logical window-coordinate position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    position: Point,
    kind: PointerKind,
    outside: bool,
    refresh: bool,
}
impl PointerEvent {
    /// Creates an event from validated coordinates and displacement.
    #[must_use]
    pub const fn new(position: Point, kind: PointerKind) -> Self {
        Self {
            position,
            kind,
            outside: false,
            refresh: false,
        }
    }
    /// The move the runtime repeats at the last position after a layout or
    /// stacking change, or the end of a pointer capture.
    pub(crate) const fn refreshed(mut self) -> Self {
        self.refresh = true;
        self
    }
    /// Whether the runtime generated this [`PointerKind::Move`] after a layout
    /// or stacking change or the end of a pointer capture, at the last position
    /// the host reported, rather than the host reporting motion. Always false for an event made with
    /// [`Self::new`], which is how every host-supplied event is made.
    ///
    /// The runtime repeats the last position so that a component under a
    /// stationary pointer can follow geometry that changed beneath it: a hover
    /// subregion that moved, a held scrollbar thumb whose content grew, a
    /// text selection whose layout changed, a control that a drag from elsewhere
    /// ended over. It is delivered like any move: to
    /// the capture owner while one exists, otherwise to the component under
    /// the pointer, bubbling as usual. It is not delivered during a drag
    /// session ([`EventContext::start_drag`](crate::EventContext::start_drag)).
    ///
    /// A handler must converge on it: when the state it derives from the event
    /// (a local position, a resolved drag offset, a hit subregion) is
    /// unchanged, it must not invalidate again, or the layout it requests
    /// produces the next refresh and the flush ends in
    /// [`RuntimeError::UpdateLimit`](crate::RuntimeError::UpdateLimit).
    /// Ignoring refreshes altogether is right only for a component whose
    /// result depends on the window position alone; see
    /// [`Component::pointer_input`](crate::Component::pointer_input) for a
    /// drag that converges.
    #[must_use]
    pub const fn is_refresh(self) -> bool {
        self.refresh
    }
    /// Marks coordinates as last-known while the pointer is outside the window.
    /// Capture still receives transitions, but hit testing and activation stay outside.
    #[must_use]
    pub const fn outside(mut self) -> Self {
        self.outside = true;
        self
    }
    /// The event for a recipient drawn at `scale`. A scroll displacement is a
    /// distance, which it receives in its own local pixels: what is seen moves by
    /// what was scrolled.
    pub(crate) fn for_scale(self, scale: f32) -> Self {
        let PointerKind::Scroll(delta) = self.kind else {
            return self;
        };
        let local = Point::new(delta.x() / scale, delta.y() / scale).unwrap_or(delta);
        Self {
            kind: PointerKind::Scroll(local),
            ..self
        }
    }
    /// The position, unless it is history.
    pub(crate) fn inside(self) -> Option<Point> {
        (!self.is_outside()).then_some(self.position)
    }
    /// Whether the position is history rather than a current hit on the
    /// receiver: true for an event marked [`Self::outside`] and for every
    /// [`PointerKind::Leave`], including one delivered within the window.
    #[must_use]
    pub const fn is_outside(self) -> bool {
        self.outside || matches!(self.kind, PointerKind::Leave)
    }
    /// Logical position; last known position for `Leave`.
    #[must_use]
    pub const fn position(self) -> Point {
        self.position
    }
    /// Pointer transition.
    #[must_use]
    pub const fn kind(self) -> PointerKind {
        self.kind
    }
}
/// Whether an input callback consumed an event.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum InputOutcome {
    /// Continue bubbling through logical ancestors.
    #[default]
    Ignored,
    /// Stop propagation; do not activate another target underneath.
    Handled,
}

/// Widest active modal dialog restriction affecting the selected window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum ModalScope {
    /// No active modal dialog restricts the selected window.
    #[default]
    None,
    /// A view-modal dialog restricts only its owning view inside the window.
    View,
    /// A window-modal dialog blocks input outside the dialog in this window.
    Window,
    /// An application-modal dialog (in this window or another native window)
    /// blocks input outside the dialog across the runtime.
    Application,
}

/// Read-only snapshot of active UI interaction state for the selected window.
///
/// Returned by
/// [`HostIntegration::interaction_state`](crate::host::HostIntegration::interaction_state)
/// from the currently arranged state without flushing updates or mutating
/// state (it invokes read-only component inspection queries such as
/// `text_input_state` under inspection phase). Embedded hosts combine this with
/// [`HostIntegration::pointer_hits_ui`](crate::host::HostIntegration::pointer_hits_ui)
/// and [`HostIntegration::dispatch_pointer`](crate::host::HostIntegration::dispatch_pointer)
/// to arbitrate pointer and keyboard input with an underlying scene.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct InteractionState {
    /// A component currently holds active pointer capture in this window.
    pub pointer_captured: bool,
    /// One or more held pointer buttons are currently claimed by the UI in
    /// this window (presses on non-pass-through UI, captures, drags, or
    /// outside-press popup/modal dismissals).
    pub pointer_buttons_claimed: bool,
    /// A drag session is currently active in this window.
    pub dragging: bool,
    /// Widest active modal dialog restriction affecting this window.
    pub modal_scope: ModalScope,
    /// A component currently has keyboard focus in this window.
    pub focused: bool,
    /// The focused component currently has an active text-input / IME session,
    /// including while its candidate caret is clipped out of the viewport.
    pub text_input_active: bool,
}

/// Result of dispatching one pointer event through
/// [`HostIntegration::dispatch_pointer`](crate::host::HostIntegration::dispatch_pointer).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct PointerDispatch {
    /// Whether a component or interactive surface handled the event.
    pub outcome: InputOutcome,
    /// Whether the UI claimed ownership of this pointer transition.
    ///
    /// Unlike [`Self::outcome`], this is `true` for presses on visible
    /// non-pass-through panels whose component returned [`InputOutcome::Ignored`],
    /// for outside presses that dismiss a popup or are blocked by a modal
    /// dialog, for the entire drag and matching release of any UI-claimed
    /// button (including final capture release), and for hover/scroll/pinch
    /// over non-pass-through UI or a blocking modal. Release ownership is
    /// determined solely by the matching press's ownership (never by an
    /// unarmed control returning [`InputOutcome::Handled`] or by an unrelated
    /// capture/drag on another button). When both the host and the UI hold
    /// different buttons at once, motion reports `true` while each button's
    /// release reports that button's own press ownership.
    pub claimed_by_ui: bool,
}
/// Platform-independent pointer appearance for a component's current hit region.
/// Native adapters map these to their OS cursors; no OS handles enter the runtime.
///
/// Cursors are added as components need them, so a custom host's mapping needs
/// a wildcard arm, typically to [`Self::Default`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum CursorIcon {
    /// Text selection and insertion (I-beam).
    Text,
    /// Ordinary pointing arrow.
    #[default]
    Default,
    /// A pointing hand over a link or another navigation target.
    Pointer,
    /// Left/right resizing across a vertical boundary.
    ResizeHorizontal,
    /// Up/down resizing across a horizontal boundary.
    ResizeVertical,
    /// Northwest/southeast resizing, such as a bottom-right size grip.
    ResizeDiagonal,
    /// Northeast/southwest resizing, such as a top-right or bottom-left size grip.
    ResizeAntiDiagonal,
    /// Moving a freely positioned component.
    Move,
    /// Holding something that is being dragged, with no different outcome to show.
    Grabbing,
    /// Releasing here would copy what is being dragged.
    Copy,
    /// Releasing here would link to what is being dragged.
    Alias,
    /// What is being dragged cannot be dropped here.
    NoDrop,
}
