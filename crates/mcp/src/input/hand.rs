//! Presses keys and buttons, and knows which are down.

use super::{
    Key, Stop,
    hold::without,
    keys::{HeldKey, is_modifier, modifier_keys, modifiers_of},
};
use pert_ui::{
    CommandKey, InputOutcome, KeyAction, KeyCode, Modifiers, Point, PointerButton, PointerEvent,
    PointerKind, Runtime, RuntimeError, WidgetId,
    host::{CommandKeyInput, HostIntegration},
};

/// The keys and the button that are down.
#[derive(Clone, Debug, Default)]
pub(super) struct Grasp {
    /// The button, and the pointer's last place.
    pub(super) button: Option<(PointerButton, Point)>,
    /// In the order they were pressed.
    pub(super) keys: Vec<HeldKey>,
}

impl Grasp {
    pub(super) fn is_empty(&self) -> bool {
        self.button.is_none() && self.keys.is_empty()
    }

    pub(super) fn modifiers(&self) -> Modifiers {
        modifiers_of(self.keys.iter().map(|key| key.0))
    }
}

/// Input to the selected window, each event followed by what it leads to.
pub(super) struct Hand<'a> {
    pub(super) ui: &'a mut Runtime,
    /// Whether anything has been sent.
    pub(super) sent: bool,
    /// Whether some of that was more than moving the pointer.
    acted: bool,
    pub(super) handled: Option<bool>,
    pub(super) grasp: Grasp,
}

impl<'a> Hand<'a> {
    pub(super) const fn new(ui: &'a mut Runtime, grasp: Grasp) -> Self {
        Self {
            ui,
            sent: false,
            acted: false,
            handled: None,
            grasp,
        }
    }

    pub(super) fn failed(&self, error: RuntimeError) -> Stop {
        Stop::Failed {
            sent: self.sent,
            error,
        }
    }

    /// Corrects what is reported as if nothing had been sent. A refusal stays
    /// one after a move, which is no action.
    pub(super) fn stopped(&self, stop: Stop) -> Stop {
        match stop {
            Stop::Failed { error, .. } => self.failed(error),
            Stop::Refused(refusal) if self.acted => Stop::Broken(refusal),
            stop => stop,
        }
    }

    pub(super) fn note(&mut self, handled: bool) {
        self.handled = Some(self.handled.unwrap_or(false) || handled);
    }

    /// Carries out what the input has led to.
    pub(super) fn flush(&mut self) -> Result<(), Stop> {
        let flushed = self.ui.flush(self.ui.now()).map(drop);
        flushed.map_err(|error| self.failed(error))
    }

    fn pointer(&mut self, at: Point, kind: PointerKind) -> Result<(), Stop> {
        self.sent = true;
        self.acted |= kind != PointerKind::Move;
        let outcome = self.ui.pointer_input(PointerEvent::new(at, kind));
        let outcome = outcome.map_err(|error| self.failed(error))?;
        // A move over a component that ignores it says nothing about the step.
        if kind != PointerKind::Move {
            self.note(outcome == InputOutcome::Handled);
        }
        self.flush()
    }

    pub(super) fn move_to(&mut self, at: Point) -> Result<(), Stop> {
        if let Some((_, last)) = &mut self.grasp.button {
            *last = at;
        }
        self.pointer(at, PointerKind::Move)
    }

    pub(super) fn press(&mut self, at: Point, button: PointerButton) -> Result<(), Stop> {
        // Before the press: one that fails can still have been admitted.
        self.grasp.button = Some((button, at));
        self.pointer(at, PointerKind::Press(button))
    }

    /// Releases the button where the pointer is.
    pub(super) fn release(&mut self) -> Result<(), Stop> {
        if let Some((button, at)) = self.grasp.button {
            self.pointer(at, PointerKind::Release(button))?;
            self.grasp.button = None;
        }
        Ok(())
    }

    pub(super) fn click(&mut self, at: Point, button: PointerButton) -> Result<(), Stop> {
        self.press(at, button)?;
        self.release()
    }

    pub(super) fn scroll(&mut self, at: Point, by: Point) -> Result<(), Stop> {
        self.pointer(at, PointerKind::Scroll(by))
    }

    /// Types into the editor that has the focus, when nothing is pending that
    /// could move it. Returns `false`, with nothing typed, if it moves still.
    pub(super) fn text(&mut self, to: &WidgetId, text: &str) -> Result<bool, Stop> {
        self.sent = true;
        let typed = match self.ui.text_input_state() {
            Some((editor, state)) if editor == *to => {
                self.ui.text_input_to(to, state.session, text)
            }
            // The caret is scrolled out of view, or there is none to tell of.
            _ => self.ui.text_input_if_focused(to, text),
        };
        typed.map_err(|error| self.failed(error))
    }

    fn key(&mut self, code: KeyCode, key: CommandKey, action: KeyAction) -> Result<bool, Stop> {
        self.sent = true;
        self.acted = true;
        let input = CommandKeyInput::new(code, action, key);
        let sent = self.ui.command_key_input(input).map(|sent| sent.handled);
        sent.map_err(|error| self.failed(error))
    }

    fn modifiers(&mut self, down: Modifiers) -> Result<(), Stop> {
        let sent = self.ui.native_modifiers(down).map(drop);
        sent.map_err(|error| self.failed(error))
    }

    /// Presses and releases a key.
    pub(super) fn tap(&mut self, key: Key) -> Result<(), Stop> {
        let pressed = self.key(key.code, key.key, KeyAction::Press);
        let released = self.key(key.code, key.key, KeyAction::Release);
        // Some components act when the key comes up.
        let handled = [pressed?, released?].contains(&true);
        self.note(handled);
        self.flush()
    }

    /// Presses a key and keeps it down.
    pub(super) fn key_down(&mut self, key: HeldKey) -> Result<(), Stop> {
        let modifies = is_modifier(key.0);
        // Before the press: one that fails can still have been admitted.
        self.grasp.keys.push(key);
        // First, as an operating system does, so that the press has its own.
        if modifies {
            self.modifiers(self.grasp.modifiers())?;
        }
        let handled = self.key(key.0, key.1, KeyAction::Press)?;
        if !modifies {
            self.note(handled);
        }
        Ok(())
    }

    pub(super) fn key_up(&mut self, key: HeldKey) -> Result<(), Stop> {
        let modifies = is_modifier(key.0);
        // The modifiers go first here too. One that fails is still down.
        let mut left = self.grasp.keys.clone();
        left.retain(|held| held.0 != key.0);
        if modifies {
            self.modifiers(modifiers_of(left.iter().map(|key| key.0)))?;
        }
        let handled = self.key(key.0, key.1, KeyAction::Release)?;
        self.grasp.keys = left;
        if !modifies {
            self.note(handled);
        }
        Ok(())
    }

    /// Runs `act` with `modifiers` held, and then releases those that were not
    /// held before. After an error, whoever asked calls [`Self::abandon`].
    pub(super) fn holding(
        &mut self,
        modifiers: Modifiers,
        act: impl FnOnce(&mut Self) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let wanted: Vec<_> = modifier_keys(without(modifiers, self.grasp.modifiers())).collect();
        for &key in &wanted {
            self.key_down(key)?;
        }
        act(self).map_err(|stop| self.stopped(stop))?;
        for &key in wanted.iter().rev() {
            self.key_up(key)?;
        }
        Ok(())
    }

    /// Lets go of everything without completing anything. The button is
    /// released outside the window, where no control takes it for a click, and
    /// a key after its press has been forgotten.
    pub(super) fn abandon(&mut self) -> Result<(), RuntimeError> {
        let grasp = std::mem::take(&mut self.grasp);
        // Cancelling forgets the modifiers that a person holds as well.
        let others = without(self.ui.keyboard().modifiers(), grasp.modifiers());
        let mut result = self.ui.cancel_input();
        if let Some((button, at)) = grasp.button {
            let release = PointerEvent::new(at, PointerKind::Release(button)).outside();
            result = result.and(self.ui.pointer_input(release).map(drop));
        }
        for (code, key) in grasp.keys.into_iter().rev() {
            let release = CommandKeyInput::new(code, KeyAction::Release, key);
            result = result.and(self.ui.command_key_input(release).map(drop));
        }
        if others != Modifiers::default() {
            result = result.and(self.ui.native_modifiers(others).map(drop));
        }
        result
    }
}
