//! A press on a control that activates it on release.

use crate::{shared::ended::Ended, *};

/// What a control runs when it is activated.
pub(crate) type ActivateFn = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;

/// A pointer or key press that activates its control on release, with the
/// control's hover and focus.
///
/// A press can end while the control is described again, where nothing can be
/// told to the runtime. [`Self::settle`] then releases its pointer in the
/// update the description requests.
///
/// A control with several parts names the part a press started on with `P`,
/// and is activated only by a release on the same part.
#[derive(Debug)]
pub(crate) struct Press<P = ()> {
    input: ActivationState,
    part: Option<P>,
    ended: Ended,
}

impl<P> Default for Press<P> {
    fn default() -> Self {
        Self {
            input: ActivationState::default(),
            part: None,
            ended: Ended::default(),
        }
    }
}

impl<P: PartialEq> Press<P> {
    /// Follows a pointer event over `part` as [`Self::pointer`] does, and
    /// returns the part it activates.
    pub(crate) fn pointer_on(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
        usable: bool,
        part: Option<P>,
    ) -> Result<(Option<P>, InputOutcome), RuntimeError> {
        let (released, outcome) = self.pointer(cx, event, usable)?;
        if !usable || self.key_armed() {
            return Ok((None, outcome));
        }
        if event.kind() == PointerKind::Press(PointerButton::Primary) {
            self.part = part;
            return Ok((None, outcome));
        }
        let activated = self
            .part
            .take_if(|_| event.kind() == PointerKind::Release(PointerButton::Primary))
            .filter(|started| released && part.as_ref() == Some(started));
        Ok((activated, outcome))
    }
    /// Follows a key event on `part` as [`Self::keyboard`] does, and returns
    /// the part it activates. Without a part, no press starts.
    pub(crate) fn keyboard_on(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
        usable: bool,
        part: Option<P>,
    ) -> (Option<P>, InputOutcome) {
        // A press in progress may be on no part, and ends as any other.
        let armed = self.pressed();
        let pressed = if armed { self.part.take() } else { part };
        let usable = usable && (armed || pressed.is_some());
        let (released, outcome) = self.keyboard(cx, event, keys, usable);
        if released {
            return (pressed, outcome);
        }
        self.part = pressed.filter(|_| self.pressed());
        (None, outcome)
    }
}

impl<P> Press<P> {
    /// The part that is pressed.
    pub(crate) fn part(&self) -> Option<&P> {
        self.part.as_ref()
    }
    /// Ends a press by another input, such as a key that moves away from it.
    pub(crate) fn cancel(&mut self, cx: &mut EventContext) {
        if self.input.pressed() {
            self.input.cancel();
            self.part = None;
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
    }
    pub(crate) fn pressed(&self) -> bool {
        self.input.pressed()
    }
    pub(crate) fn hovered(&self) -> bool {
        self.input.hovered()
    }
    pub(crate) fn focused(&self) -> bool {
        self.input.focused()
    }
    /// Whether a key press started it.
    pub(crate) fn key_armed(&self) -> bool {
        self.input.key_armed()
    }
    /// Ends a press, and another gesture of the control when `active`, whose
    /// pointer or timer is released with it.
    pub(crate) fn end_with(&mut self, active: bool) {
        self.end();
        self.ended.note(active);
    }
    /// Ends a press outside an update, such as when the control is given
    /// another target. The pointer may still rest on the control.
    pub(crate) fn end(&mut self) {
        self.ended.note(self.input.pressed());
        self.input.cancel();
        self.part = None;
    }
    /// Releases the pointer of a press that has ended. An update that can fail
    /// before it settles the press does this first.
    pub(crate) fn release_ended(&mut self, cx: &mut UpdateContext) {
        if self.ended.release(cx) {
            // A press that started since loses the pointer with the ended one.
            self.input.cancel();
            self.part = None;
        }
    }
    /// Reads focus, and ends the press unless `keep`.
    pub(crate) fn settle(&mut self, cx: &mut UpdateContext, keep: bool) {
        if !keep {
            self.end();
        }
        self.release_ended(cx);
        self.input.set_focused(cx.focused());
    }
    pub(crate) fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.input.hovered() {
            self.input.set_hovered(false);
            cx.invalidate(Invalidation::Paint);
        }
    }
    /// Follows a pointer event on a control that is `usable`, and returns
    /// whether it activates the control and how the event was answered.
    pub(crate) fn pointer(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
        usable: bool,
    ) -> Result<(bool, InputOutcome), RuntimeError> {
        if !usable {
            // It shows no hover, but does once it becomes usable under a
            // pointer that rests.
            let hovered = event.kind() != PointerKind::Leave && cx.pointer_inside();
            self.input.set_hovered(hovered);
            return Ok((false, InputOutcome::Ignored));
        }
        let activated = self.input.pointer(cx, event)?;
        Ok((activated, ActivationState::pointer_outcome(event.kind())))
    }
    /// Follows a key event as [`Self::pointer`] follows a pointer event.
    pub(crate) fn keyboard(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
        usable: bool,
    ) -> (bool, InputOutcome) {
        let control = keys.control_key(event);
        let outcome = self.input.key_outcome(control, cx.modifiers());
        if !usable {
            return (false, InputOutcome::Ignored);
        }
        let activated = self.input.keyboard(cx, event, control);
        if !self.input.pressed() {
            self.part = None;
        }
        (activated, outcome)
    }
    /// Ends a press and focus when the control's input context is lost. The
    /// pointer may still rest on it; [`Self::hover_changed`] tells when not.
    pub(crate) fn reset(&mut self) {
        let hovered = self.input.hovered();
        self.input.reset();
        self.input.set_hovered(hovered);
        self.part = None;
    }
}
