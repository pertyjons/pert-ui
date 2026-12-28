//! Routing one native key through editing, components and command bindings.

use super::*;
use crate::{KeyAction, KeyCode, KeyEvent, KeyTransition, Modifiers, runtime::input::TextPhase};

/// Result of one physical routing pass, including whether associated native text
/// may be delivered. Native hosts must respect `deliver_text` before insertion.
///
/// The admission rule the native `App` follows, and a custom host should
/// follow, is: insert the key's text with
/// [`Runtime::text_input`] only when `deliver_text` is true, the transition
/// is a press or repeat, and the host's IME is not composing (the IME commits
/// composed text itself); remove control characters from the text first and
/// insert nothing when none remain. `deliver_text` already accounts for
/// routing, held named meaning and modifiers. A native key held with a named
/// control meaning cannot insert text when its current logical meaning changes;
/// an unchanged named Space retains its text. The flag is false while Super is
/// held or Control is held
/// without Alt, so a chord such as Control+Q or Super+Q never types its
/// letter, while Control+Alt (AltGr on Windows) text is delivered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyDispatch {
    /// Updated physical transition.
    pub event: KeyEvent,
    /// Whether any editing, component or command handler claimed the input.
    pub handled: bool,
    /// Whether associated native text can reach the current validated editor
    /// under the held modifiers and captured named meaning. See the type's
    /// admission rule.
    pub deliver_text: bool,
}

/// Whether held modifiers let a key's associated text insert: never with
/// Super, and with Control only together with Alt (AltGr on Windows).
fn text_modifiers_admit(modifiers: Modifiers) -> bool {
    !modifiers.super_key && (!modifiers.control || modifiers.alt)
}

#[derive(Clone)]
pub(in crate::runtime) struct CommandPress {
    id: CommandId,
    context: CommandContext,
    admitted: bool,
}

impl Runtime {
    fn route_bindings(
        &mut self,
        scope: &CommandScope,
        input: &CommandKeyInput,
        context: &CommandContext,
    ) -> Result<bool, RuntimeError> {
        // Owned repeats are delivered by command_key_input_inner before routing.
        // A repeat cannot establish a new command after a component owned its press.
        if context.repeat {
            return Ok(false);
        }
        let matching: Vec<_> = self
            .commands
            .values()
            .filter(|entry| entry.scope == *scope)
            .filter_map(|entry| {
                entry
                    .chords
                    .iter()
                    .find(|chord| chord.matches(input, self.shared.modifiers.get()))
                    .map(|chord| (entry.id.clone(), *chord))
            })
            .collect();
        if let [(_, chord), _, ..] = matching.as_slice() {
            return Err(RuntimeError::ShortcutConflict(*chord));
        }
        let Some((id, _)) = matching.into_iter().next() else {
            return Ok(false);
        };
        let outcome = self.invoke_command(&id, context.clone())?;
        if outcome == CommandOutcome::Blocked {
            return Ok(false);
        }
        self.command_presses.insert(
            input.physical,
            CommandPress {
                id,
                context: context.clone(),
                admitted: outcome == CommandOutcome::Invoked,
            },
        );
        Ok(true)
    }
    /// Routes one translated native key exactly once. Text editing precedes
    /// explicit capture, ordinary focus bubbling, target/window bindings and app
    /// fallback. The returned flag controls associated native text insertion.
    /// Native hosts must discard synthetic events before calling this method.
    ///
    /// The complete order, after a flush of every window; the first stage that
    /// consumes the key ends routing. A fresh press is the first press of a
    /// key, not a repeat.
    ///
    /// 1. A repeat of a key that is not held (an orphan) is consumed and
    ///    changes nothing.
    /// 2. During a drag session, Escape's fresh press cancels the drag.
    /// 3. Keys already owned are consumed by their owner. First a held-input
    ///    owner that is no longer available, or that a modal surface now
    ///    blocks, is cancelled. Then:
    ///    - a held key whose input was cancelled stays suppressed until its
    ///      release or a new fresh press;
    ///    - a key whose fresh press a held-input registration took sends its
    ///      repeats and release to that registration;
    ///    - a key whose fresh press matched a command binding keeps it: each
    ///      repeat runs the command again when its press was admitted (a
    ///      disabled command's press was consumed without running), and the
    ///      release ends it.
    /// 4. A key that a modal surface forbids to commands is consumed.
    /// 5. Shown delayed help takes an unmodified fresh Escape press.
    /// 6. The text phase: from the focused component up, each
    ///    [`Component::text_key_event`](crate::Component::text_key_event)
    ///    may handle the key or insert its text; an editor that leaves it
    ///    passes it to its parent, and the first component that is not an
    ///    editor ends the phase. An active composition then consumes the key.
    /// 7. On a fresh press, command bindings of [`CommandScope::Capture`],
    ///    then [`Runtime::register_held_input`] registrations, each taking
    ///    the key as in stage 3. A repeat never starts a command.
    /// 8. Escape's fresh press dismisses the frontmost dismissible surface,
    ///    and otherwise ends the focused component's timers, capture and
    ///    gesture contexts before it is delivered.
    /// 9. An unmodified Tab or Shift+Tab, pressed or repeated, is offered to
    ///    the focused component and its ancestors through
    ///    [`Component::tab_navigation`](crate::Component::tab_navigation); when
    ///    none claims it, focus moves to the next or previous Tab stop. Either
    ///    way the key is consumed.
    /// 10. Ordinary bubbling
    ///     ([`Component::keyboard_event`](crate::Component::keyboard_event)),
    ///     from the component that ended the text phase upward. Without focus,
    ///     non-Tab keys start at the first visible, modal-admitted component
    ///     opting into [`Component::receives_unfocused_keys`](crate::Component::receives_unfocused_keys).
    ///     This does not change the command target or start a text phase.
    /// 11. On a fresh press, command bindings of the command target's views,
    ///     outward, then of the window, then of the application.
    ///
    /// This is the entry point the native `App` uses, and the only one that
    /// routes command bindings and [`Runtime::register_held_input`]
    /// registrations. A test or custom host that should behave as an
    /// application does for its user uses this method rather than
    /// [`Runtime::key_input`]. [`Driver::key`](crate::testing::Driver::key)
    /// and [`Driver::chord`](crate::testing::Driver::chord) send synthetic
    /// named keys and chords through it; a test of a layout, of text a key
    /// carries or of a composition builds the [`CommandKeyInput`] itself.
    ///
    /// The key is delivered at once and its recipient writes what its own
    /// rules write, as [`Runtime::text_input`] describes; the tree, derived
    /// bindings and layout show the result after the next
    /// [`Runtime::flush`]. During a drag session, Escape's press cancels the drag
    /// before anything else sees it, and a modifier change re-resolves the
    /// offered operation, exactly as through [`Runtime::key_input`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// forwards the errors of the flush that runs first, of the focused component's key
    /// callbacks ([`Component::text_key_event`](crate::Component::text_key_event),
    /// [`Component::tab_navigation`](crate::Component::tab_navigation),
    /// [`Component::keyboard_event`](crate::Component::keyboard_event)), of dismissing
    /// shown help or a surface, of held-input
    /// actions, of any command invoked (see [`Self::invoke_command`]) and of the flush
    /// that delivers a notification the key requested; and returns
    /// `ShortcutConflict` when bindings of more than one command in one scope match the
    /// key. Direct dispatch errors and delivery failures attributable to this key
    /// cancel input as by
    /// [`HostIntegration::cancel_input`](crate::host::HostIntegration::cancel_input); an error from
    /// that cancellation
    /// is returned instead. Older/external notification failures, including
    /// notifications generated by the initial preflush, propagate without cancelling
    /// held input. Collective settlement errors without a uniquely attributable
    /// request also preserve the current gesture. An invoked command action's
    /// returned error remains an explicit command failure and cancels input,
    /// as documented by [`Self::invoke_command`]. If the initial preflush prevents
    /// a held key's release from dispatching, cleanup still releases its physical
    /// state and held actions. Ordinary preflush update failures, including
    /// failures in another visible window, also cancel input in the selected
    /// window before returning the error.
    ///
    /// All presentation roots are flushed before routing, so a newly shown
    /// application dialog in another window also blocks text delivery. Modal
    /// routing then checks synchronized surfaces rather than all mounted nodes.
    pub fn command_key_input(
        &mut self,
        input: CommandKeyInput,
    ) -> Result<KeyDispatch, RuntimeError> {
        let notifications = super::notify::InputNotificationGuard::new(self.shared.clone());
        let terminal =
            input.action == KeyAction::Release && self.keyboard.is_pressed(input.physical);
        // Only a notification this dispatch requested fails like the key itself.
        let result = self
            .command_key_input_inner(input)
            .and_then(|dispatch| self.deliver_input_notifications().map(|()| dispatch));
        if result.is_err() && notifications.cancel_on_error(terminal) {
            self.cancel_failed_input()?;
        }
        result
    }
    fn command_key_input_inner(
        &mut self,
        input: CommandKeyInput,
    ) -> Result<KeyDispatch, RuntimeError> {
        self.shared.writable()?;
        self.flush_windows(self.now())?;
        if let Some(input) = self.shared.notification_input.borrow().as_ref() {
            self.shared
                .notification_origin
                .replace(Some(Rc::downgrade(input)));
        }
        // An orphan repeat must never establish a new physical press. Keep
        // rejecting every late repeat until a real press arrives.
        let orphan = input.action == KeyAction::Repeat && !self.keyboard.is_pressed(input.physical);
        let event = if orphan {
            KeyEvent {
                code: input.physical,
                transition: KeyTransition::Repeated,
            }
        } else {
            let named = match (input.physical, input.logical) {
                (KeyCode::Native(_), Some(CommandKey::Named(named))) => named,
                _ => input.physical,
            };
            self.keyboard
                .apply_control_key(input.physical, input.action, named)
        };
        self.shared.input_dispatched();
        let modifiers_changed =
            self.shared.modifiers.replace(self.keyboard.modifiers()) != self.keyboard.modifiers();
        let consumed = KeyDispatch {
            event,
            handled: true,
            deliver_text: false,
        };
        if orphan {
            return Ok(consumed);
        }
        let editing = input.with_control(self.keyboard.control_key(event));
        // Callbacks can still change the held modifiers, so each phase asks.
        let inserts = |ui: &Self| editing.has_text && text_modifiers_admit(ui.keyboard.modifiers());
        if self.drag_key(event, modifiers_changed)? {
            return Ok(consumed);
        }
        self.cancel_blocked_held();
        if self.owned_key(input, event)? || self.owned_command_key(event)? {
            return Ok(consumed);
        }
        let mut context = self.command_context(CommandSource::KeyBinding);
        context.repeat = event.transition == KeyTransition::Repeated;
        if !self
            .synchronized_command_modal_policy(&context)
            .allows_target
        {
            return Ok(consumed);
        }
        let escape = event.presses(KeyCode::Escape);
        // Shown help takes an unmodified Escape before any editor does.
        if escape && self.tooltip_escape()? {
            return Ok(consumed);
        }
        // Whom the key reaches matters only to `key_input`'s own cleanup.
        let mut recipients = Vec::new();
        let mut ordinary = match self.text_phase(editing, event, &mut recipients)? {
            TextPhase::Handled => return Ok(consumed),
            TextPhase::InsertText => {
                return Ok(KeyDispatch {
                    deliver_text: inserts(self),
                    ..consumed
                });
            }
            TextPhase::Left(serial) => serial,
        };
        if input.composing {
            return Ok(KeyDispatch {
                deliver_text: inserts(self),
                ..consumed
            });
        }
        let press = event.transition.is_down();
        if press
            && (self.route_bindings(&CommandScope::Capture, &input, &context)?
                || self.capture_held(input, event)?)
        {
            return Ok(consumed);
        }
        if escape {
            if self.surface_escape()? {
                return Ok(consumed);
            }
            // As in `key_input`: Escape ends the focused component's timers,
            // capture and gesture contexts before it is delivered.
            if let Some(id) = &self.window.focus {
                id.0.lose_context();
            }
        }
        if self.traverses(event) {
            self.traverse(event, &mut recipients)?;
            return Ok(consumed);
        }
        // An editor can have exhausted its ancestor chain. That is different
        // from starting without focus, where a menu bar may own the key.
        if self.window.focus.is_none() && self.keyboard.control_key(event) != KeyCode::Tab {
            ordinary = self.window.unfocused_keys.iter().copied().find(|serial| {
                self.entries.get(serial).is_some_and(|entry| {
                    entry.node.visible.get()
                        && entry.node.in_window(&self.window.shared)
                        && entry.component.receives_unfocused_keys()
                        && self.modal_navigation_allows(*serial)
                })
            });
        }
        if let Some(serial) = ordinary
            && self.dispatch_keyboard(serial, event, &mut recipients)?
        {
            return Ok(consumed);
        }
        if press && self.route_content_bindings(&input, &context)? {
            return Ok(consumed);
        }
        Ok(KeyDispatch {
            handled: false,
            deliver_text: press && inserts(self),
            ..consumed
        })
    }
    /// Handles a key whose press a command binding took. Returns whether it did.
    fn owned_command_key(&mut self, event: KeyEvent) -> Result<bool, RuntimeError> {
        let Some(mut owner) = self.command_presses.get(&event.code).cloned() else {
            return Ok(false);
        };
        if !event.transition.is_down() {
            self.command_presses.remove(&event.code);
        } else if event.transition == KeyTransition::Repeated && owner.admitted {
            owner.context.repeat = true;
            if self.command(&owner.id).is_ok()
                && self.validate_command_context(&owner.context).is_ok()
            {
                self.invoke_command(&owner.id, owner.context)?;
            }
        }
        Ok(true)
    }
    /// Routes a key that no component took: the views around the content target,
    /// innermost first, then the window and the application.
    fn route_content_bindings(
        &mut self,
        input: &CommandKeyInput,
        context: &CommandContext,
    ) -> Result<bool, RuntimeError> {
        let mut view = context.target.clone();
        while let Some(id) = view {
            if !self.entries.contains_key(&id.0.serial) {
                return Err(RuntimeError::StaleCommandTarget);
            }
            if self.route_bindings(&CommandScope::View(id.clone()), input, context)? {
                return Ok(true);
            }
            view = id.0.presentation_parent().map(WidgetId);
        }
        let window = CommandScope::Window(context.window.clone());
        Ok(self.route_bindings(&window, input, context)?
            || self.route_bindings(&CommandScope::Application, input, context)?)
    }
    /// Reconciles OS-reported modifiers, including keys held before native focus
    /// arrived. This does not fabricate physical press/release events. Native hosts
    /// call it for ModifiersChanged; native focus loss clears the state.
    ///
    /// During a drag session in this window, a change re-resolves the offered
    /// operation, so the target sees an `Over` with the new modifiers before a
    /// release performs it.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase.
    /// During a drag session it forwards pending update and layout failures
    /// and the errors of re-resolving the offer: the target's
    /// [`Component::drag_event`](crate::Component::drag_event) error and
    /// `DropNotPermitted`.
    pub fn native_modifiers(&mut self, modifiers: Modifiers) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.keyboard.set_modifiers(modifiers);
        let changed = self.shared.modifiers.replace(modifiers) != modifiers;
        if changed && self.drag_in_window() {
            self.refresh_drag_modifiers()?;
        }
        Ok(())
    }
}
