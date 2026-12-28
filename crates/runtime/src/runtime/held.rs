//! Explicit sustained-key ownership, separate from ordinary component focus.
use super::*;
use crate::{CommandContext, CommandSource, InputOutcome, KeyCode, KeyTransition, Modifiers};

/// Stable sustained-input registration, removed explicitly or with its owner.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct HeldInputId(WidgetId, u64);
/// Terminal cancellation of an admitted sustained press.
///
/// Reasons are added as the runtime gains ways to end a press, so matches need a
/// wildcard arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeldCancellation {
    /// The keyboard focus left the window:
    /// [`HostIntegration::clear_focus`](crate::host::HostIntegration::clear_focus)
    /// ran, as the platform layer does when a native window loses focus or is
    /// hidden, and as a test does through
    /// [`Driver::clear_focus`](crate::testing::Driver::clear_focus). Every
    /// press the runtime admitted is cancelled, whichever of its windows or
    /// views owns the registration, since releases may no longer arrive.
    FocusLost,
    /// The owner became hidden or was removed.
    Unavailable,
    /// The registration was explicitly removed.
    Unregistered,
    /// A modal boundary blocked the owner.
    Modal,
    /// Explicit detach/re-dock movement.
    PresentationMoved,
    /// An input callback failed; completed host work is not rolled back.
    InputFailure,
    /// Runtime destruction or explicit shutdown.
    Shutdown,
}
type Action =
    Box<dyn FnMut(KeyCode, KeyTransition, &CommandContext) -> Result<InputOutcome, RuntimeError>>;
type Cancel = Box<dyn FnMut(KeyCode, HeldCancellation)>;
pub(super) struct Registration {
    id: HeldInputId,
    keys: Vec<KeyCode>,
    modifiers: Modifiers,
    action: Action,
    cancel: Cancel,
}
#[derive(Clone)]
pub(super) struct Owner {
    registration: u64,
    context: CommandContext,
}
impl Runtime {
    /// Registers explicit physical-key capture for a visible owner in the invoking
    /// window. Text editing/composition has precedence. Keys and exact modifiers
    /// are position-based; modifier keys themselves cannot be owned.
    /// Duplicate keys in overlapping registrations are rejected in every build profile.
    ///
    /// Timing class of `action`: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input); `cancel` runs wherever the input is cancelled.
    ///
    /// Returning Handled for Pressed owns the key; repeats and release are routed
    /// solely here. The release record is removed before calling action. A callback
    /// error cancels any still-owned keys. Cancellation is a separate infallible
    /// cleanup callback: it must release host resources without activating commands.
    /// These UI-thread callbacks are not safe for time-critical producers and must return promptly.
    /// Lifetime follows the mounted owner, including native presentation movement;
    /// movement cancels current presses while preserving the registration.
    /// Dropping the returned [`HeldInputId`] keeps the registration.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; `ForeignRuntime` or
    /// `Unmounted` for a foreign or unmounted owner; `ShortcutConflict` for a modifier key,
    /// a key listed twice, or a key another registration of the same modifiers already
    /// owns; and `Exhausted` when registration identities run out.
    pub fn register_held_input(
        &mut self,
        owner: &WidgetId,
        keys: Vec<KeyCode>,
        modifiers: Modifiers,
        action: impl FnMut(
            KeyCode,
            KeyTransition,
            &CommandContext,
        ) -> Result<InputOutcome, RuntimeError>
        + 'static,
        cancel: impl FnMut(KeyCode, HeldCancellation) + 'static,
    ) -> Result<HeldInputId, RuntimeError> {
        self.shared.writable()?;
        self.check(owner)?;
        for (i, key) in keys.iter().enumerate() {
            if key.is_modifier()
                || keys[..i].contains(key)
                || self
                    .held_registrations
                    .values()
                    .any(|r| r.modifiers == modifiers && r.keys.contains(key))
            {
                return Err(RuntimeError::ShortcutConflict(crate::KeyChord::new(
                    crate::CommandKey::Named(*key),
                    modifiers,
                )));
            }
        }
        self.held_serial = self
            .held_serial
            .checked_add(1)
            .ok_or(RuntimeError::Exhausted)?;
        let id = HeldInputId(owner.clone(), self.held_serial);
        self.held_registrations.insert(
            self.held_serial,
            Registration {
                id: id.clone(),
                keys,
                modifiers,
                action: Box::new(action),
                cancel: Box::new(cancel),
            },
        );
        Ok(id)
    }
    /// Deregisters an exact identity, canceling its admitted presses once before
    /// releasing callbacks. Late repeats/releases remain suppressed until release.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; and `StaleCommand` for an
    /// identity that is already unregistered or belongs to another registration.
    pub fn unregister_held_input(&mut self, id: &HeldInputId) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        if !self
            .held_registrations
            .get(&id.1)
            .is_some_and(|r| r.id == *id)
        {
            return Err(RuntimeError::StaleCommand);
        }
        self.cancel_held_where(HeldCancellation::Unregistered, |_, owner| {
            owner.registration == id.1
        });
        self.held_registrations.remove(&id.1);
        Ok(())
    }
    fn cancel_held_key(&mut self, key: KeyCode, reason: HeldCancellation) {
        if let Some(owner) = self.held_owners.remove(&key) {
            self.suppressed_keys.insert(key);
            if let Some(registration) = self.held_registrations.get_mut(&owner.registration) {
                (registration.cancel)(key, reason);
            }
        }
    }
    pub(super) fn cancel_held(&mut self, reason: HeldCancellation) {
        self.cancel_held_where(reason, |_, _| true);
    }
    /// Cancels the held keys whose owner `ends`, all judged before the first
    /// callback.
    fn cancel_held_where(
        &mut self,
        reason: HeldCancellation,
        ends: impl Fn(&Self, &Owner) -> bool,
    ) {
        let keys: Vec<_> = self
            .held_owners
            .iter()
            .filter(|(_, owner)| ends(self, owner))
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            self.cancel_held_key(key, reason);
        }
    }
    pub(super) fn cancel_held_subtree(&mut self, serial: u64, reason: HeldCancellation) {
        self.cancel_held_where(reason, |ui, owner| {
            ui.held_view(owner)
                .is_some_and(|view| ui.descendant(view.serial, serial))
        });
    }
    /// The component whose registration owns a held key.
    fn held_view(&self, owner: &Owner) -> Option<&Rc<Node>> {
        let registration = self.held_registrations.get(&owner.registration)?;
        Some(&registration.id.0.0)
    }
    pub(super) fn remove_held_registration(&mut self, serial: u64) {
        self.cancel_held_subtree(serial, HeldCancellation::Unavailable);
        self.held_registrations
            .retain(|_, registration| registration.id.0.0.serial != serial);
    }
    pub(super) fn cancel_blocked_held(&mut self) {
        let owners: Vec<_> = self
            .held_owners
            .iter()
            .map(|(key, owner)| (*key, owner.clone()))
            .collect();
        for (key, owner) in owners {
            let reason = match self.held_view(&owner) {
                Some(view) if view.mounted.get() && view.visible.get() => {
                    if self.modal_allows_in_own_window(view.serial) {
                        continue;
                    }
                    HeldCancellation::Modal
                }
                _ => HeldCancellation::Unavailable,
            };
            self.cancel_held_key(key, reason);
        }
    }
    pub(super) fn owned_key(
        &mut self,
        input: crate::CommandKeyInput,
        event: crate::KeyEvent,
    ) -> Result<bool, RuntimeError> {
        // A real non-synthetic fresh press reconciles cancellation suppression.
        if input.action == crate::KeyAction::Press && event.transition == KeyTransition::Pressed {
            self.suppressed_keys.remove(&input.physical);
        }
        if self.suppressed_keys.contains(&input.physical) {
            if input.action == crate::KeyAction::Release {
                self.suppressed_keys.remove(&input.physical);
            }
            return Ok(true);
        }
        let Some(mut owner) = self.held_owners.get(&input.physical).cloned() else {
            return Ok(false);
        };
        if input.action == crate::KeyAction::Release {
            self.held_owners.remove(&input.physical);
        }
        owner.context.repeat = event.transition == KeyTransition::Repeated;
        if let Some(registration) = self.held_registrations.get_mut(&owner.registration) {
            (registration.action)(input.physical, event.transition, &owner.context)?;
        }
        Ok(true)
    }
    pub(super) fn capture_held(
        &mut self,
        input: crate::CommandKeyInput,
        event: crate::KeyEvent,
    ) -> Result<bool, RuntimeError> {
        if event.transition != KeyTransition::Pressed {
            return Ok(false);
        }
        let context = self.command_context(CommandSource::KeyBinding);
        let candidate = self
            .held_registrations
            .iter()
            .find(|(_, r)| {
                r.keys.contains(&input.physical)
                    && r.modifiers == self.keyboard.modifiers()
                    && r.id.0.0.visible.get()
                    && r.id.0.0.mounted.get()
                    && r.id.0.0.in_window(&self.window.shared)
                    && self.modal_allows(r.id.0.0.serial)
            })
            .map(|(serial, _)| *serial);
        let Some(serial) = candidate else {
            return Ok(false);
        };
        // Reserve before callback so failure has one terminal cancellation.
        let owner = Owner {
            registration: serial,
            context: context.clone(),
        };
        self.held_owners.insert(input.physical, owner);
        let registration = self
            .held_registrations
            .get_mut(&serial)
            .ok_or(RuntimeError::StaleCommand)?;
        let outcome = (registration.action)(input.physical, KeyTransition::Pressed, &context)?;
        let accepted = outcome == InputOutcome::Handled;
        if !accepted {
            self.held_owners.remove(&input.physical);
        }
        Ok(accepted)
    }
}
