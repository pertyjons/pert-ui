//! Typed text, keys and chords.

use super::{CommandKeyInput, Driver, HostIntegration, KeyAction, TestError, error::Steps};
use crate::{CommandKey, KeyChord, KeyCode, Modifiers, TextCommand, TextCommandOutcome, WidgetId};

/// A modifier's flag in a [`Modifiers`] snapshot.
type ModifierFlag = fn(&mut Modifiers) -> &mut bool;

/// The synthetic order in which [`Driver::chord`] presses modifiers, with
/// each modifier's left physical key and its flag in a [`Modifiers`]
/// snapshot.
const MODIFIER_KEYS: [(KeyCode, ModifierFlag); 4] = [
    (KeyCode::ControlLeft, |m| &mut m.control),
    (KeyCode::AltLeft, |m| &mut m.alt),
    (KeyCode::ShiftLeft, |m| &mut m.shift),
    (KeyCode::SuperLeft, |m| &mut m.super_key),
];

/// The synthetic press of a named key: the physical code is the key, and so are
/// its base and logical identities.
pub(super) fn named(code: KeyCode) -> CommandKeyInput {
    CommandKeyInput::new(code, KeyAction::Press, CommandKey::Named(code))
}
/// The event that ends `press`.
fn released(press: CommandKeyInput) -> CommandKeyInput {
    CommandKeyInput {
        action: KeyAction::Release,
        ..press
    }
}

impl Driver<'_> {
    /// Replaces the whole text of the editor `id` with `text`, then settles.
    ///
    /// Focuses the editor, selects all of its text with
    /// [`TextCommand::SelectAll`] through [`Runtime::text_command`](crate::Runtime::text_command), then
    /// types `text` with [`Runtime::text_input`](crate::Runtime::text_input), or presses Backspace when
    /// `text` is empty, because empty committed text inserts nothing and
    /// leaves a selection. What is written is what the editor's own rules
    /// write, as with [`Self::type_text`].
    ///
    /// Requires neutral keyboard input; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// Before any input: `ForeignRuntime` or `Unmounted` as
    /// [`TestError::Runtime`]; [`TestError::OtherWindow`] for an editor outside
    /// the selected window; [`TestError::InputHeld`]. Then the errors of
    /// [`Runtime::focus`](crate::Runtime::focus) and [`Runtime::text_command`](crate::Runtime::text_command),
    /// [`TestError::NotAnEditor`] for a component that is not a text editor,
    /// and the errors of typing, of the Backspace key with its
    /// [cleanup](Self#neutral-input-and-cleanup) and of the settle.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, KeyEvent, KeyTransition, KeyboardState, TextCommandOutcome, UpdateContext};
    /// # struct Field { text: Signal<String>, selected_all: bool }
    /// # impl Field {
    /// #     fn new(text: Signal<String>) -> Self { Self { text, selected_all: false } }
    /// # }
    /// # impl Component for Field {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// #     fn focusable(&self) -> bool { true }
    /// #     fn text_command(&mut self, _: &mut EventContext, command: TextCommand)
    /// #         -> Result<TextCommandOutcome, RuntimeError> {
    /// #         if command == TextCommand::SelectAll {
    /// #             self.selected_all = true;
    /// #             return Ok(TextCommandOutcome::Handled);
    /// #         }
    /// #         Ok(TextCommandOutcome::Unavailable)
    /// #     }
    /// #     fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
    /// #         if std::mem::take(&mut self.selected_all) {
    /// #             self.text.set(text.to_owned())
    /// #         } else {
    /// #             self.text.update(|value| value.push_str(text))
    /// #         }
    /// #     }
    /// #     fn keyboard_event(&mut self, _: &mut EventContext, event: KeyEvent, _: &KeyboardState)
    /// #         -> Result<InputOutcome, RuntimeError> {
    /// #         if event.code == KeyCode::Backspace
    /// #             && event.transition == KeyTransition::Pressed
    /// #             && std::mem::take(&mut self.selected_all)
    /// #         {
    /// #             self.text.set(String::new())?;
    /// #             return Ok(InputOutcome::Handled);
    /// #         }
    /// #         Ok(InputOutcome::Ignored)
    /// #     }
    /// # }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let text = ui.signal(String::from("Example"));
    /// let field = ui.mount_tree(Element::new("field", Field::new(text.clone())))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// driver.replace_text(&field, "Replaced")?;
    /// assert_eq!(text.get()?, "Replaced");
    /// driver.replace_text(&field, "")?;
    /// assert_eq!(text.get()?, "");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn replace_text(&mut self, id: &WidgetId, text: &str) -> Result<(), TestError> {
        let key = self.target(id)?;
        self.runtime.focus(id)?;
        if self.runtime.text_command(id, TextCommand::SelectAll)? == TextCommandOutcome::NotAnEditor
        {
            return Err(TestError::NotAnEditor { key });
        }
        if text.is_empty() {
            self.tap(named(KeyCode::Backspace))?;
        } else {
            self.runtime.text_input(text)?;
        }
        self.settle()?;
        Ok(())
    }

    /// Types `text` at the caret of the focused component, then settles.
    ///
    /// The text goes through [`Runtime::text_input`](crate::Runtime::text_input) and is written by the
    /// editor's own rules: a plain field writes its binding, a field with a
    /// normalizer or a length limit holds a draft until Enter or focus loss,
    /// and a parameter field holds its draft under the edit protocol. Empty
    /// text inserts nothing. With nothing focused, the text is ignored.
    ///
    /// # Errors
    /// The errors of [`Runtime::text_input`](crate::Runtime::text_input) and of the settle.
    pub fn type_text(&mut self, text: &str) -> Result<(), TestError> {
        self.runtime.text_input(text)?;
        self.settle()?;
        Ok(())
    }

    /// Presses and releases the named key `code`, without modifiers, then
    /// settles.
    ///
    /// Both events are [synthetic](Self#synthetic-keys): `code` is the
    /// physical key and [`CommandKey::Named`] its identity, with no text, so
    /// a command bound to the key runs and a focused editor sees no typed
    /// character. Type text with [`Self::type_text`].
    ///
    /// Requires neutral keyboard input; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// [`TestError::InputHeld`] before any input, then the errors of
    /// [`Runtime::command_key_input`](crate::Runtime::command_key_input) with
    /// [cleanup](Self#neutral-input-and-cleanup) as described, and of the
    /// settle.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, KeyEvent, KeyTransition, KeyboardState, UpdateContext};
    /// # struct DraftField { target: Signal<String>, draft: String }
    /// # impl DraftField {
    /// #     fn new(target: Signal<String>) -> Self { Self { target, draft: String::new() } }
    /// # }
    /// # impl Component for DraftField {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// #     fn focusable(&self) -> bool { true }
    /// #     fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
    /// #         self.draft.push_str(text);
    /// #         Ok(())
    /// #     }
    /// #     fn keyboard_event(&mut self, _: &mut EventContext, event: KeyEvent, _: &KeyboardState)
    /// #         -> Result<InputOutcome, RuntimeError> {
    /// #         if event.code == KeyCode::Enter && event.transition == KeyTransition::Pressed {
    /// #             self.target.set(self.draft.trim().to_owned())?;
    /// #             return Ok(InputOutcome::Handled);
    /// #         }
    /// #         Ok(InputOutcome::Ignored)
    /// #     }
    /// # }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let tag = ui.signal(String::new());
    /// let field = ui.mount_tree(Element::new("tag", DraftField::new(tag.clone())))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// driver.runtime_mut().focus(&field)?;
    /// driver.type_text(" draft ")?;
    /// assert_eq!(tag.get()?, ""); // a draft until Enter
    /// driver.key(KeyCode::Enter)?;
    /// assert_eq!(tag.get()?, "draft");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn key(&mut self, code: KeyCode) -> Result<(), TestError> {
        self.require_neutral()?;
        self.tap(named(code))?;
        self.settle()?;
        Ok(())
    }

    /// Presses `chord` with `code` as its physical key, then settles.
    ///
    /// The modifiers `chord` requires are pressed in a fixed synthetic order,
    /// Control, Alt, Shift, then Super: each modifier's left physical key,
    /// then the modifiers held so far through [`Runtime::native_modifiers`](crate::Runtime::native_modifiers).
    /// `code` is then pressed and released carrying `chord`'s
    /// [`KeyChord::key`] as its identity, and the modifiers are released in
    /// reverse order, each followed by the smaller snapshot. The order is
    /// deterministic, not a platform's: winit reports modifiers before the
    /// key on Windows and after it on macOS and Wayland, and macOS can report
    /// a modifier change with no key event, so a component that reads
    /// modifiers during a modifier's own press can observe the difference.
    ///
    /// `code` is the physical key because a character chord such as
    /// [`KeyChord::primary`]`('s')` names no physical key; the driver does not
    /// guess a keyboard layout. The events are
    /// [synthetic](Self#synthetic-keys).
    ///
    /// Afterwards the runtime holds the empty modifier snapshot the chord
    /// reported last, as after a native host's report: physical key events do
    /// not change [`KeyboardState::modifiers`](crate::KeyboardState::modifiers)
    /// until the next report, so a test that later holds a modifier by hand
    /// across other input reports it with [`Runtime::native_modifiers`](crate::Runtime::native_modifiers) too.
    ///
    /// Requires neutral keyboard input; see
    /// [neutral input](Self#neutral-input-and-cleanup).
    ///
    /// # Errors
    /// [`TestError::InputHeld`] before any input, then the errors of
    /// [`Runtime::command_key_input`](crate::Runtime::command_key_input) and [`Runtime::native_modifiers`](crate::Runtime::native_modifiers). A
    /// failed step presses nothing further; every modifier pressed, the key
    /// when it was pressed, and the empty modifier snapshot are still
    /// released, with [cleanup](Self#neutral-input-and-cleanup) as described.
    /// Then the errors of the settle.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::Driver;
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let saves = ui.signal(0);
    /// let counter = saves.clone();
    /// ui.register_command("Save", CommandScope::Application, vec![KeyChord::primary('s')],
    ///     move |_, _| counter.update(|n| *n += 1))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.chord(KeyChord::primary('s'), KeyCode::KeyS)?;
    /// assert_eq!(saves.get()?, 1);
    /// assert_eq!(driver.runtime().keyboard().modifiers(), Modifiers::default());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn chord(&mut self, chord: KeyChord, code: KeyCode) -> Result<(), TestError> {
        self.require_neutral()?;
        let mut wanted = chord.modifiers();
        let mut held = Modifiers::default();
        let mut pressed = Vec::new();
        let mut steps = Steps::default();
        for (code, flag) in MODIFIER_KEYS {
            if !std::mem::take(flag(&mut wanted)) {
                continue;
            }
            let press = named(code);
            // Pressed even when the press reports an error, so it is released.
            pressed.push((press, flag));
            *flag(&mut held) = true;
            if !steps.step(self.runtime.command_key_input(press))
                || !steps.step(self.runtime.native_modifiers(held))
            {
                break;
            }
        }
        if steps.error.is_none() {
            self.tap_in(
                &mut steps,
                CommandKeyInput::new(code, KeyAction::Press, chord.key()),
            );
        }
        for (press, flag) in pressed.into_iter().rev() {
            steps.cleanup(self.runtime.command_key_input(released(press)));
            *flag(&mut held) = false;
            steps.cleanup(self.runtime.native_modifiers(held));
        }
        steps.finish()?;
        self.settle()?;
        Ok(())
    }

    /// Clears focus in the selected window as its deactivation does, then
    /// settles.
    ///
    /// This is [`HostIntegration::clear_focus`], the call a native host makes
    /// when a window loses focus, followed by [`Self::settle`], as every
    /// action ends. Afterwards nothing in the selected window is focused.
    ///
    /// - **In the selected window:** nonmodal surfaces such as menus and
    ///   popovers close and modal dialogs stay; pointer buttons, capture,
    ///   hover and the pointer position are cleared; the focused component's
    ///   `focus_lost` runs, so a focused editor applies its focus-loss rules
    ///   and saves a valid draft, and focus-within notifications are
    ///   delivered. Another window's focus is untouched: a test of a detached
    ///   window selects it with [`HostIntegration::select_window`] first, as
    ///   for input.
    /// - **Runtime-wide:** pressed keys, command presses and reported
    ///   modifiers are cleared, a drag in this window is cancelled, and every
    ///   admitted held-input registration, in any window, is cancelled with
    ///   [`HeldCancellation::FocusLost`](crate::HeldCancellation::FocusLost),
    ///   because its releases may no longer arrive.
    ///
    /// Unlike [`Self::key`] and [`Self::click`], it does not require
    /// [neutral input](Self#neutral-input-and-cleanup): releasing held keys
    /// and modifiers is what a deactivation does. Input is neutral
    /// afterwards, so the next action is admitted.
    ///
    /// # Errors
    /// [`TestError::ClockOverflow`] when the settle's clock cannot advance. A
    /// focus-loss or focus-within callback's error, which the deactivation
    /// queues, is returned by the settle's flush as [`TestError::Runtime`];
    /// that flush delivers queued parameter terminal notifications first and
    /// returns the error before it runs commands, tasks, timers or
    /// presentation, so a further [`Self::settle`] delivers the rest, and a
    /// later queued error comes from that next flush. The other errors of
    /// [`Runtime::flush`](crate::Runtime::flush) as [`TestError::Runtime`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, UpdateContext};
    /// # struct DraftField { target: Signal<String>, draft: String }
    /// # impl DraftField {
    /// #     fn new(target: Signal<String>) -> Self { Self { target, draft: String::new() } }
    /// # }
    /// # impl Component for DraftField {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// #     fn focusable(&self) -> bool { true }
    /// #     fn text_input(&mut self, _: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
    /// #         self.draft.push_str(text);
    /// #         Ok(())
    /// #     }
    /// #     fn focus_lost(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
    /// #         self.target.set(self.draft.trim().to_owned())
    /// #     }
    /// # }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let tag = ui.signal(String::new());
    /// let field = ui.mount_tree(Element::new("tag", DraftField::new(tag.clone())))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// driver.runtime_mut().focus(&field)?;
    /// driver.type_text(" draft ")?;
    /// assert_eq!(tag.get()?, ""); // a draft until Enter or focus loss
    /// driver.clear_focus()?;
    /// assert_eq!(tag.get()?, "draft");
    /// assert_eq!(driver.runtime().focused(), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn clear_focus(&mut self) -> Result<(), TestError> {
        HostIntegration::clear_focus(self.runtime);
        self.settle()?;
        Ok(())
    }

    /// Presses `press`'s key and always releases it.
    pub(super) fn tap(&mut self, press: CommandKeyInput) -> Result<(), TestError> {
        let mut steps = Steps::default();
        self.tap_in(&mut steps, press);
        steps.finish()
    }

    fn tap_in(&mut self, steps: &mut Steps, press: CommandKeyInput) {
        steps.step(self.runtime.command_key_input(press));
        steps.cleanup(self.runtime.command_key_input(released(press)));
    }

    /// Refuses held keys or reported modifiers, before anything changes.
    pub(super) fn require_neutral(&self) -> Result<(), TestError> {
        let keyboard = self.runtime.keyboard();
        if keyboard.pressed().next().is_none() && keyboard.modifiers() == Modifiers::default() {
            Ok(())
        } else {
            Err(TestError::InputHeld)
        }
    }
}
