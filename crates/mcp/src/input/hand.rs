//! Presses keys and buttons, and always lets go of them.

use super::{Key, Stop};
use pert_ui::{
    CommandKey, InputOutcome, KeyAction, KeyCode, Modifiers, Point, PointerButton, PointerEvent,
    PointerKind, Runtime, RuntimeError,
    host::{CommandKeyInput, HostIntegration},
};

/// Input to the selected window, each event followed by what it leads to.
pub(super) struct Hand<'a> {
    pub(super) ui: &'a mut Runtime,
    /// Whether anything has been sent.
    pub(super) sent: bool,
    pub(super) handled: Option<bool>,
    /// The button that is down, and the pointer's last place.
    held: Option<(PointerButton, Point)>,
}

impl<'a> Hand<'a> {
    pub(super) const fn new(ui: &'a mut Runtime) -> Self {
        Self {
            ui,
            sent: false,
            handled: None,
            held: None,
        }
    }

    pub(super) fn failed(&self, error: RuntimeError) -> Stop {
        Stop::Failed {
            sent: self.sent,
            error,
        }
    }

    /// Corrects an error that is reported as if nothing had been sent. A
    /// refusal stays one: moving the pointer is no action.
    pub(super) fn moved(&self, stop: Stop) -> Stop {
        match stop {
            Stop::Failed { error, .. } => self.failed(error),
            stop => stop,
        }
    }

    fn note(&mut self, handled: bool) {
        self.handled = Some(self.handled.unwrap_or(false) || handled);
    }

    fn pointer(&mut self, at: Point, kind: PointerKind) -> Result<(), RuntimeError> {
        self.sent = true;
        let outcome = self.ui.pointer_input(PointerEvent::new(at, kind))?;
        // A move over a component that ignores it says nothing about the step.
        if kind != PointerKind::Move {
            self.note(outcome == InputOutcome::Handled);
        }
        self.ui.flush(self.ui.now())?;
        Ok(())
    }

    pub(super) fn move_to(&mut self, at: Point) -> Result<(), RuntimeError> {
        if let Some((_, last)) = &mut self.held {
            *last = at;
        }
        self.pointer(at, PointerKind::Move)
    }

    pub(super) fn press(&mut self, at: Point, button: PointerButton) -> Result<(), RuntimeError> {
        // Before the press: one that fails can still have been admitted.
        self.held = Some((button, at));
        self.pointer(at, PointerKind::Press(button))
    }

    pub(super) fn release(&mut self, at: Point, button: PointerButton) -> Result<(), RuntimeError> {
        self.pointer(at, PointerKind::Release(button))?;
        self.held = None;
        Ok(())
    }

    pub(super) fn scroll(&mut self, at: Point, by: Point) -> Result<(), RuntimeError> {
        self.pointer(at, PointerKind::Scroll(by))
    }

    pub(super) fn text(&mut self, text: &str) -> Result<(), RuntimeError> {
        self.sent = true;
        self.ui.text_input(text)
    }

    fn key(
        &mut self,
        code: KeyCode,
        key: CommandKey,
        action: KeyAction,
    ) -> Result<bool, RuntimeError> {
        self.sent = true;
        let input = CommandKeyInput::new(code, action, key);
        Ok(self.ui.command_key_input(input)?.handled)
    }

    /// Presses and releases a key.
    pub(super) fn tap(&mut self, key: Key) -> Result<(), RuntimeError> {
        let pressed = self.key(key.code, key.key, KeyAction::Press);
        let released = self.key(key.code, key.key, KeyAction::Release);
        let handled = pressed?;
        released?;
        self.note(handled);
        self.ui.flush(self.ui.now())?;
        Ok(())
    }

    /// Runs `act` with `modifiers` held. Afterwards nothing is held, whatever
    /// happened.
    pub(super) fn holding(
        &mut self,
        modifiers: Modifiers,
        act: impl FnOnce(&mut Self) -> Result<(), RuntimeError>,
    ) -> Result<(), Stop> {
        let keys = [
            (modifiers.control, KeyCode::ControlLeft),
            (modifiers.alt, KeyCode::AltLeft),
            (modifiers.shift, KeyCode::ShiftLeft),
            (modifiers.super_key, KeyCode::SuperLeft),
        ];
        let wanted: Vec<_> = keys
            .into_iter()
            .filter_map(|(wanted, code)| wanted.then_some(code))
            .collect();
        let mut pressed = 0;
        let mut result = Ok(());
        for &code in &wanted {
            pressed += 1;
            result = self.modifier(code, KeyAction::Press, &wanted[..pressed]);
            if result.is_err() {
                break;
            }
        }
        let mut result = result.and_then(|()| act(self));
        if self.held.is_some() {
            // The error that left the button down is the one to report.
            let abandoned = self.abandon();
            result = result.and(abandoned);
        }
        for count in (0..pressed).rev() {
            let released = self.modifier(wanted[count], KeyAction::Release, &wanted[..count]);
            result = result.and(released);
        }
        result.map_err(|error| self.failed(error))
    }

    /// Presses or releases a modifier key, after which `held` are down.
    fn modifier(
        &mut self,
        code: KeyCode,
        action: KeyAction,
        held: &[KeyCode],
    ) -> Result<(), RuntimeError> {
        let key = self.key(code, CommandKey::Named(code), action).map(drop);
        let modifiers = self.ui.native_modifiers(Modifiers {
            control: held.contains(&KeyCode::ControlLeft),
            alt: held.contains(&KeyCode::AltLeft),
            shift: held.contains(&KeyCode::ShiftLeft),
            super_key: held.contains(&KeyCode::SuperLeft),
        });
        key.and(modifiers)
    }

    /// Ends a gesture without completing it. The release is outside the window,
    /// where no control takes it for a click.
    fn abandon(&mut self) -> Result<(), RuntimeError> {
        let Some((button, at)) = self.held.take() else {
            return Ok(());
        };
        let cancelled = self.ui.cancel_input();
        let release = PointerEvent::new(at, PointerKind::Release(button)).outside();
        let released = self.ui.pointer_input(release).map(drop);
        cancelled.and(released)
    }
}
