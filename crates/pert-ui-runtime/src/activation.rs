//! Press-and-release activation shared by buttons and choice controls.
use crate::*;

/// Normalized keyboard step fraction for continuous value controls (arrows).
pub(crate) const VALUE_STEP: f32 = 0.01;
/// Normalized fine keyboard step fraction for continuous value controls (Shift+arrows).
pub(crate) const VALUE_FINE_STEP: f32 = 0.001;
/// Normalized page keyboard step fraction for continuous value controls (PageUp/PageDown).
pub(crate) const VALUE_PAGE_STEP: f32 = 0.1;

/// Hover, focus and armed press/key state of one activatable control.
///
/// Built-in buttons, checkboxes, toggles, links, chips and dropdown triggers
/// use this state machine, and custom activatable components can embed it to
/// share the exact gesture rules:
///
/// - A primary pointer press or an unmodified `Enter` / `Space` press arms
///   the control.
/// - The matching release activates once: a pointer release only while the
///   pointer stays inside the control, a key release only for the key that
///   armed it.
/// - Whichever input arms first owns the gesture; the other is ignored until
///   it ends, so interleaving pointer and keyboard cannot activate twice.
/// - OS repeats of the arming key neither re-arm nor activate.
/// - `Escape` and [`Self::reset`] (focus loss, hiding, unmount, disabled)
///   cancel without activating.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{
///     ActivationState, Component, Constraints, ControlBox, ControlBoxKind, ControlState,
///     DrawError, Element, EventContext, InputOutcome, KeyEvent, KeyboardState,
///     MeasureContext, Painter, Point, PointerButton, PointerEvent, PointerKind, Rect,
///     Runtime, RuntimeError, Size, UpdateContext, Viewport,
/// };
/// use std::cell::Cell;
/// use std::rc::Rc;
/// use std::time::Duration;
///
/// #[derive(Debug)]
/// struct CustomButton {
///     input: ActivationState,
///     clicks: Rc<Cell<usize>>,
/// }
/// impl Component for CustomButton {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
///         Ok(ControlBox::new(cx, ControlBoxKind::Framed).size(Size::from([40, 20]))?)
///     }
///     fn focusable(&self) -> bool { true }
///     fn focus_gained(&mut self, cx: &mut EventContext) {
///         self.input.set_focused(true);
///         cx.invalidate(pert_ui::Invalidation::Paint);
///     }
///     fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
///         self.input.set_focused(false);
///         cx.invalidate(pert_ui::Invalidation::Paint);
///         Ok(())
///     }
///     fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
///         self.input.set_hovered(hovered);
///         cx.invalidate(pert_ui::Invalidation::Paint);
///     }
///     fn pointer_input(&mut self, cx: &mut EventContext, event: PointerEvent) -> Result<InputOutcome, RuntimeError> {
///         if self.input.pointer(cx, event)? {
///             self.clicks.set(self.clicks.get() + 1);
///         }
///         Ok(ActivationState::pointer_outcome(event.kind()))
///     }
///     fn keyboard_event(&mut self, cx: &mut EventContext, event: KeyEvent, keys: &KeyboardState) -> Result<InputOutcome, RuntimeError> {
///         let control = keys.control_key(event);
///         let outcome = self.input.key_outcome(control, cx.modifiers());
///         if self.input.keyboard(cx, event, control) {
///             self.clicks.set(self.clicks.get() + 1);
///         }
///         Ok(outcome)
///     }
///     fn input_reset(&mut self) { self.input.reset(); }
///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
///         let state = ControlState::new()
///             .hovered(self.input.hovered())
///             .pressed(self.input.pressed())
///             .focused(self.input.focused());
///         p.control_frame(Rect::from_size(p.size()), state.button_paint_role(), state.is_focused())
///     }
/// }
///
/// let clicks = Rc::new(Cell::new(0));
/// let mut ui = Runtime::new();
/// ui.set_viewport(Viewport::new(160.0, 80.0, 1.0)?)?;
/// ui.mount_tree(Element::new("btn", CustomButton { input: ActivationState::new(), clicks: clicks.clone() }))?;
/// ui.flush(Duration::ZERO)?;
/// let hit = Point::new(10.0, 10.0)?;
/// ui.pointer_input(PointerEvent::new(hit, PointerKind::Press(PointerButton::Primary)))?;
/// ui.pointer_input(PointerEvent::new(hit, PointerKind::Release(PointerButton::Primary)))?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(clicks.get(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ActivationState {
    pub(crate) hovered: bool,
    pub(crate) focused: bool,
    pointer: bool,
    key: Option<KeyCode>,
}
impl ActivationState {
    /// Creates an idle, unfocused, unhovered activation state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            hovered: false,
            focused: false,
            pointer: false,
            key: None,
        }
    }
    /// Clears hover, focus and any armed pointer or key gesture. Call from
    /// [`Component::input_reset`]. Does not release pointer capture by itself;
    /// when disabling an enabled control during `update`, pair with
    /// [`UpdateContext::cancel_input`] (or call [`Self::cancel`] if the
    /// control stays focusable, such as when switching to read-only).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// Cancels any armed pointer or key gesture without clearing `focused` or
    /// `hovered`. Pair with [`UpdateContext::cancel_input`] or
    /// [`EventContext::release_pointer`] when a gesture is cancelled outside
    /// [`Component::input_reset`] while focus remains.
    pub fn cancel(&mut self) {
        self.pointer = false;
        self.key = None;
    }
    /// Whether the pointer is currently inside the control.
    #[must_use]
    pub const fn hovered(&self) -> bool {
        self.hovered
    }
    /// Updates the tracked hover flag, typically from
    /// [`Component::hover_changed`] so hover clears even when focus or layout
    /// moves the pointer out without a `Leave` event.
    pub fn set_hovered(&mut self, hovered: bool) {
        self.hovered = hovered;
    }
    /// Whether the control currently holds keyboard focus.
    #[must_use]
    pub const fn focused(&self) -> bool {
        self.focused
    }
    /// Updates the tracked focus flag, typically from [`Component::focus_gained`]
    /// and [`Component::focus_lost`].
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }
    /// Whether a pointer press or an activation key is currently armed.
    #[must_use]
    pub const fn pressed(&self) -> bool {
        self.pointer || self.key.is_some()
    }
    /// Whether an Enter or Space press, rather than the pointer, armed the
    /// gesture. Its release acts on whatever the control has chosen by then,
    /// so a list that highlights rows under the pointer reads this to keep
    /// pointer input from moving that choice until the key ends the gesture.
    #[must_use]
    pub const fn key_armed(&self) -> bool {
        self.key.is_some()
    }
    /// Tracks hover and primary-button press/release, capturing and releasing
    /// the pointer as needed; returns `Ok(true)` on the releasing event that
    /// activates the control.
    ///
    /// # Errors
    /// Propagates [`EventContext::capture_pointer`] errors.
    pub fn pointer(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<bool, RuntimeError> {
        let hovered = event.kind() != PointerKind::Leave && cx.pointer_inside();
        if hovered != self.hovered {
            self.hovered = hovered;
            cx.invalidate(Invalidation::Paint);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) if self.key.is_none() => {
                cx.capture_pointer()?;
                self.pointer = true;
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Release(PointerButton::Primary) => {
                let activate = self.pointer && cx.pointer_inside();
                self.pointer = false;
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
                return Ok(activate);
            }
            _ => {}
        }
        Ok(false)
    }
    /// Tracks `Enter`, `Space` and `Escape` using `control` (typically
    /// [`KeyboardState::control_key`]); returns `true` on the releasing event
    /// that activates the control.
    ///
    /// OS repeats of the arming key neither re-arm nor activate. `Escape`
    /// cancels an armed input and does nothing while the control is idle.
    #[must_use]
    pub fn keyboard(&mut self, cx: &mut EventContext, event: KeyEvent, control: KeyCode) -> bool {
        if control == KeyCode::Escape {
            if event.transition != KeyTransition::Pressed || !self.pressed() {
                return false;
            }
            self.pointer = false;
            self.key = None;
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
            return false;
        }
        if !matches!(control, KeyCode::Enter | KeyCode::Space) {
            return false;
        }
        if key_result(control, self.pressed(), cx.modifiers()) == InputOutcome::Ignored {
            return false;
        }
        match event.transition {
            KeyTransition::Pressed if self.key.is_none() && !self.pointer => {
                self.key = Some(event.code)
            }
            KeyTransition::Released if self.key == Some(event.code) => {
                self.key = None;
                cx.invalidate(Invalidation::Paint);
                return true;
            }
            _ => {}
        }
        cx.invalidate(Invalidation::Paint);
        false
    }
    /// Whether `control` with `modifiers` belongs to this activation state.
    ///
    /// Call before [`Self::keyboard`], which clears an armed gesture on release
    /// or `Escape`. Non-activation keys return [`InputOutcome::Ignored`].
    #[must_use]
    pub fn key_outcome(&self, control: KeyCode, modifiers: Modifiers) -> InputOutcome {
        if activation_key(control) {
            key_result(control, self.pressed(), modifiers)
        } else {
            InputOutcome::Ignored
        }
    }
    /// Whether a pointer event reaching an enabled activatable control belongs
    /// to it: primary presses and releases, motion and leaving stop
    /// propagation, while secondary/middle buttons and scroll wheels pass to
    /// ancestors.
    #[must_use]
    pub const fn pointer_outcome(kind: PointerKind) -> InputOutcome {
        pointer_result(kind)
    }
}
/// Whether a key event reaching an activatable control belongs to it.
///
/// Unmodified Enter and Space do. While armed, the control owns every Enter,
/// Space and Escape event, including after modifiers change. Escape cancels the
/// gesture; an idle control leaves Escape to its ancestors and to
/// View, Window and Application commands. Call this before
/// [`ActivationState::keyboard`], which clears the armed state.
pub(crate) fn key_result(code: KeyCode, armed: bool, modifiers: Modifiers) -> InputOutcome {
    if armed || (code != KeyCode::Escape && modifiers == Modifiers::default()) {
        InputOutcome::Handled
    } else {
        InputOutcome::Ignored
    }
}
/// Whether a navigation key with `modifiers` steps a value control: plain or
/// with Shift, the fine step. Control, Alt and Super chords belong to command
/// bindings.
pub(crate) fn steps_with(modifiers: Modifiers) -> bool {
    !modifiers.control && !modifiers.alt && !modifiers.super_key
}
/// The arrow a divider's resize key acts as, and whether it is the coarse
/// page step: PageUp moves a divider like the arrow toward the start of its
/// axis and PageDown like the arrow toward the end. `sideways` says whether
/// the divider moves left and right.
pub(crate) fn divider_key(code: KeyCode, sideways: bool) -> (KeyCode, bool) {
    match (code, sideways) {
        (KeyCode::PageUp, true) => (KeyCode::ArrowLeft, true),
        (KeyCode::PageDown, true) => (KeyCode::ArrowRight, true),
        (KeyCode::PageUp, false) => (KeyCode::ArrowUp, true),
        (KeyCode::PageDown, false) => (KeyCode::ArrowDown, true),
        _ => (code, false),
    }
}
/// Whether a divider handles its resize key with these modifiers: Shift is
/// the fine step of an arrow and no part of the page step, and Control, Alt
/// and Super chords are left to command bindings.
pub(crate) fn divider_chord(coarse: bool, modifiers: Modifiers) -> bool {
    steps_with(modifiers) && !(coarse && modifiers.shift)
}
/// Logical pixels one key press moves a divider: the step of an arrow, the
/// fine step of an arrow with Shift, as on value controls, and the coarse
/// step of PageUp and PageDown.
pub(crate) fn divider_step(coarse: bool, modifiers: Modifiers) -> f32 {
    if coarse {
        32.0
    } else if modifiers.shift {
        1.0
    } else {
        8.0
    }
}
/// The index one place after or before `current` in a short closed set of
/// `len` items, wrapping past either end as menus, tabs and radio groups do.
/// `len` must not be zero.
pub(crate) fn wrapping_step(current: usize, len: usize, forward: bool) -> usize {
    if forward {
        (current + 1) % len
    } else {
        (current + len - 1) % len
    }
}
/// Whether `modifiers` are Alt alone, the documented reorder chord of lists,
/// trees, tables and tabs; chords that add Shift, Control or Super belong to
/// command bindings.
pub(crate) fn alt_only(modifiers: Modifiers) -> bool {
    modifiers.alt && !modifiers.shift && !modifiers.control && !modifiers.super_key
}
/// Whether `code` is one of the keys [`ActivationState::keyboard`] handles.
pub(crate) fn activation_key(code: KeyCode) -> bool {
    matches!(code, KeyCode::Enter | KeyCode::Space | KeyCode::Escape)
}
/// Whether a pointer event reaching an enabled activatable control belongs to
/// it: primary presses and releases, motion and leaving stop propagation, and
/// every other button and wheel input is left to ancestors.
pub(crate) const fn pointer_result(kind: PointerKind) -> InputOutcome {
    if matches!(
        kind,
        PointerKind::Press(PointerButton::Primary)
            | PointerKind::Release(PointerButton::Primary)
            | PointerKind::Move
            | PointerKind::Leave
    ) {
        InputOutcome::Handled
    } else {
        InputOutcome::Ignored
    }
}
