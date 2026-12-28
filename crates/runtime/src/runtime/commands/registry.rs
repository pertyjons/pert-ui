//! Registering named commands with their shortcuts, icon and enabled state.

use super::*;

pub(super) type CommandAction =
    Rc<RefCell<dyn FnMut(&mut Runtime, &CommandContext) -> Result<(), RuntimeError>>>;

pub(super) type Enabled = Rc<dyn Fn(&Runtime, &CommandContext) -> Result<bool, RuntimeError>>;

pub(in crate::runtime) struct RegisteredCommand {
    pub(super) id: CommandId,
    pub(super) name: String,
    pub(super) icon: Option<crate::IconSource>,
    pub(super) scope: CommandScope,
    pub(super) chords: Vec<KeyChord>,
    /// Published copy of `chords` for presentation, updated by rebinding.
    pub(super) shortcuts: Signal<Vec<KeyChord>>,
    pub(super) repeat: bool,
    pub(super) in_modals: bool,
    pub(super) enabled: Enabled,
    /// The shared binding behind `enabled`, when it is a simple one.
    pub(super) enabled_binding: Option<ReadSignal<bool>>,
    pub(super) action: CommandAction,
}

impl Runtime {
    /// Registers a named host action and its chord aliases in one scope.
    ///
    /// Lifetime is explicit: unregister it or remove its view/window scope to
    /// release callbacks and bindings. Dropping the returned [`CommandId`] keeps
    /// the command registered. Duplicate chords in the same scope, including
    /// alias/fallback collisions, return `ShortcutConflict` in debug and release.
    /// An empty chord list supports menu/button-only commands. Repeats default off.
    ///
    /// The [`CommandScope`] determines precedence in the routing order listed by
    /// [`Self::command_key_input`]. Ordinary application/window/view commands run
    /// after the focused control and its ancestors: a list that consumes Enter
    /// or Alt with an arrow keeps that key. A capture command has its separate
    /// documented stage after text editing, before ordinary controls.
    /// The action receives `&mut Runtime` and may call operations that flush,
    /// including [`Self::reveal_and_focus`]. Recursively invoking that same
    /// command returns [`RuntimeError::BorrowConflict`]. Component callbacks
    /// queue runtime work through [`EventContext::defer`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Runtime, CommandScope, CommandSource, KeyChord, CommandOutcome};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let playing = ui.signal(false);
    /// let state = playing.clone();
    /// let play = ui.register_command("Play", CommandScope::Application,
    ///     vec![KeyChord::primary('p')], move |_, _| {
    ///         state.set(!state.get()?)?;
    ///         Ok(())
    ///     })?;
    /// let context = ui.command_context(CommandSource::Programmatic);
    /// assert_eq!(ui.invoke_command(&play, context)?, CommandOutcome::Invoked);
    /// assert!(playing.get()?);
    /// ui.unregister_command(&play)?;
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `EmptyCommandName` for a blank name; `ForeignRuntime` or `Unmounted` for a view
    /// scope whose view is foreign or unmounted, and `Unmounted` for a window scope that is
    /// no longer a presentation root; `ShortcutConflict` when two chords overlap each other
    /// or a chord of another command in the same scope; and `Exhausted` when command
    /// identities run out.
    pub fn register_command(
        &mut self,
        name: impl Into<String>,
        scope: CommandScope,
        chords: Vec<KeyChord>,
        action: impl FnMut(&mut Runtime, &CommandContext) -> Result<(), RuntimeError> + 'static,
    ) -> Result<CommandId, RuntimeError> {
        self.shared.writable()?;
        let name = name.into();
        if name.trim().is_empty() {
            return Err(RuntimeError::EmptyCommandName);
        }
        self.validate_command_scope(&scope)?;
        self.validate_chords(&scope, &chords, None)?;
        self.command_serial = self
            .command_serial
            .checked_add(1)
            .ok_or(RuntimeError::Exhausted)?;
        let id = CommandId {
            serial: self.command_serial,
            identity: Rc::new(()),
        };
        self.commands.insert(
            id.serial,
            RegisteredCommand {
                id: id.clone(),
                name,
                icon: None,
                scope,
                shortcuts: self.signal(chords.clone()),
                chords,
                repeat: false,
                in_modals: false,
                enabled: Rc::new(|_, _| Ok(true)),
                enabled_binding: None,
                action: Rc::new(RefCell::new(action)),
            },
        );
        Ok(id)
    }
    fn validate_command_scope(&self, scope: &CommandScope) -> Result<(), RuntimeError> {
        match scope {
            CommandScope::View(view) => self.check(view),
            CommandScope::Window(window) if !self.contains_window(window) => {
                Err(RuntimeError::Unmounted)
            }
            _ => Ok(()),
        }
    }
    fn validate_chords(
        &self,
        scope: &CommandScope,
        chords: &[KeyChord],
        excluding: Option<u64>,
    ) -> Result<(), RuntimeError> {
        for (i, chord) in chords.iter().enumerate() {
            if chords[..i].iter().any(|other| chord.overlaps(other))
                || self
                    .commands
                    .values()
                    .filter(|command| {
                        Some(command.id.serial) != excluding && command.scope == *scope
                    })
                    .any(|command| command.chords.iter().any(|other| chord.overlaps(other)))
            {
                return Err(RuntimeError::ShortcutConflict(*chord));
            }
        }
        Ok(())
    }
    pub(super) fn command(&self, id: &CommandId) -> Result<&RegisteredCommand, RuntimeError> {
        self.commands
            .get(&id.serial)
            .filter(|entry| entry.id == *id)
            .ok_or(RuntimeError::StaleCommand)
    }
    /// The registration behind `id`, while the runtime accepts writes.
    pub(super) fn command_mut(
        &mut self,
        id: &CommandId,
    ) -> Result<&mut RegisteredCommand, RuntimeError> {
        self.shared.writable()?;
        self.commands
            .get_mut(&id.serial)
            .filter(|entry| entry.id == *id)
            .ok_or(RuntimeError::StaleCommand)
    }
    /// Removes one exact registration, releasing its action and chord aliases.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and `StaleCommand` for a command that is unregistered or belongs to another runtime.
    pub fn unregister_command(&mut self, id: &CommandId) -> Result<(), RuntimeError> {
        self.command_mut(id)?;
        self.commands.remove(&id.serial);
        Ok(())
    }
    /// Atomically replaces aliases after conflict validation, retaining the command.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `StaleCommand` for a command that is unregistered or belongs to another runtime; and
    /// `ShortcutConflict` when two chords overlap each other or a chord of another command
    /// in the same scope. The old aliases stay on error.
    pub fn rebind_command(
        &mut self,
        id: &CommandId,
        chords: Vec<KeyChord>,
    ) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.validate_chords(&self.command(id)?.scope, &chords, Some(id.serial))?;
        let command = self.command_mut(id)?;
        command.shortcuts.set(chords.clone())?;
        command.chords = chords;
        Ok(())
    }
    /// The host-supplied name of a registered command, for presenting it in a
    /// menu, a button or a shortcut list.
    ///
    /// # Errors
    /// `StaleCommand` if the command was unregistered.
    pub fn command_name(&self, id: &CommandId) -> Result<&str, RuntimeError> {
        Ok(&self.command(id)?.name)
    }
    /// The optional icon associated with a registered command through
    /// [`Self::set_command_icon`], for presenting it in buttons, menus and
    /// command palettes. `None` by default.
    ///
    /// # Errors
    /// `StaleCommand` if the command was unregistered or belongs to another
    /// runtime.
    pub fn command_icon(&self, id: &CommandId) -> Result<Option<crate::IconSource>, RuntimeError> {
        Ok(self.command(id)?.icon.clone())
    }
    /// Associates or clears a presentation icon on a registered command, so
    /// buttons, menus and command palettes presenting it can share one icon
    /// without repeating it at each call site. `None` removes an earlier icon.
    ///
    /// Already-built controls keep the icon they were described with until
    /// described again; [`Self::commands_for`] snapshots the current icon.
    /// The icon is presentation only and does not change the command's name,
    /// shortcut matching or execution.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{CommandScope, CommandSource, Icon, IconSource, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let save = ui.register_command("Save", CommandScope::Application, Vec::new(), |_, _| Ok(()))?;
    /// assert_eq!(ui.command_icon(&save)?, None);
    /// ui.set_command_icon(&save, Some(Icon::Check.into()))?;
    /// assert_eq!(ui.command_icon(&save)?, Some(IconSource::Standard(Icon::Check)));
    /// let context = ui.command_context(CommandSource::Programmatic);
    /// let entries = ui.commands_for(&context)?;
    /// assert_eq!(entries[0].icon, Some(IconSource::Standard(Icon::Check)));
    /// ui.set_command_icon(&save, None)?;
    /// assert_eq!(ui.command_icon(&save)?, None);
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `StaleCommand` for a command that is unregistered or belongs to another runtime; and
    /// [`RuntimeError::Font`](crate::RuntimeError::Font) with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont) for a custom
    /// [`IconGlyph`](crate::IconGlyph) registered on another runtime (preserving
    /// the previous icon).
    pub fn set_command_icon(
        &mut self,
        id: &CommandId,
        icon: Option<crate::IconSource>,
    ) -> Result<(), RuntimeError> {
        self.command_mut(id)?;
        if let Some(icon) = &icon {
            self.text
                .with_service(|s| Ok(s.registry.icon(icon).map(drop)?))?;
        }
        self.command_mut(id)?.icon = icon;
        Ok(())
    }
    /// The command's current chord aliases as a binding, first alias first.
    ///
    /// The binding follows [`Self::rebind_command`], so a menu row or a shortcut
    /// list that reads it shows a changed shortcut without being rebuilt. After
    /// the command is unregistered the binding keeps its last value.
    ///
    /// # Errors
    /// `StaleCommand` if the command was unregistered.
    pub fn command_shortcuts(
        &self,
        id: &CommandId,
    ) -> Result<ReadSignal<Vec<KeyChord>>, RuntimeError> {
        Ok(self.command(id)?.shortcuts.read_only())
    }
    /// The simple enabled binding installed by [`Self::command_enabled_signal`],
    /// so a control presenting the command can gray out with it.
    ///
    /// `None` means the command is always enabled or uses a contextual predicate
    /// from [`Self::command_enabled`], whose answer depends on the target and is
    /// known only per invocation or through [`Self::command_info`].
    ///
    /// # Errors
    /// `StaleCommand` if the command was unregistered.
    pub fn command_enabled_binding(
        &self,
        id: &CommandId,
    ) -> Result<Option<ReadSignal<bool>>, RuntimeError> {
        Ok(self.command(id)?.enabled_binding.clone())
    }
    /// Installs a pure UI-thread contextual predicate shared by every source.
    /// Signal writes during evaluation are rejected. Errors stop invocation.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and `StaleCommand` for a command that is unregistered or belongs to another runtime.
    /// Errors the predicate itself returns surface later, from [`Self::command_info`] and
    /// [`Self::invoke_command`].
    pub fn command_enabled(
        &mut self,
        id: &CommandId,
        enabled: impl Fn(&Runtime, &CommandContext) -> Result<bool, RuntimeError> + 'static,
    ) -> Result<(), RuntimeError> {
        let command = self.command_mut(id)?;
        command.enabled = Rc::new(enabled);
        command.enabled_binding = None;
        Ok(())
    }
    /// Allows an application/capture command from inside an admitted modal chain.
    /// Default false prevents host fallback actions from escaping dialog editing.
    /// This never allows blocked targets outside the modal or bypasses enabled state.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and `StaleCommand` for a command that is unregistered or belongs to another runtime.
    pub fn command_in_modals(&mut self, id: &CommandId, allowed: bool) -> Result<(), RuntimeError> {
        self.command_mut(id)?.in_modals = allowed;
        Ok(())
    }
    /// Opts a command into OS repeat invocation. Only repeats of a physical
    /// press admitted by this command invoke it; a repeat cannot start a new
    /// command after focus or modifiers change. An unowned repeat is left to
    /// component input and associated text insertion rather than reserved by a
    /// matching command chord. Releases never invoke commands.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and `StaleCommand` for a command that is unregistered or belongs to another runtime.
    pub fn command_repeats(&mut self, id: &CommandId, repeat: bool) -> Result<(), RuntimeError> {
        self.command_mut(id)?.repeat = repeat;
        Ok(())
    }
    pub(in crate::runtime) fn remove_window_commands(&mut self, window: &crate::NativeWindowId) {
        self.commands.retain(
            |_, command| !matches!(&command.scope, CommandScope::Window(scope) if scope == window),
        );
    }
    pub(in crate::runtime) fn remove_scoped_commands(&mut self, serial: u64) {
        self.commands.retain(|_, command| {
            !matches!(&command.scope, CommandScope::View(view) if view.0.serial == serial)
        });
    }
    /// Uses one reactive enabled value for this command and UI controls bound to
    /// the same signal. For contextual predicates,
    /// use command_enabled and query command_info for each captured target.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for a signal of another runtime and the signal's read
    /// errors (`Closed`, `BorrowConflict`), then the errors of [`Self::command_enabled`].
    pub fn command_enabled_signal(
        &mut self,
        id: &CommandId,
        enabled: impl Into<ReadSignal<bool>>,
    ) -> Result<(), RuntimeError> {
        let enabled: ReadSignal<bool> = enabled.into();
        self.read_signal(&enabled)?;
        let binding = enabled.clone();
        self.command_enabled(id, move |_, _| enabled.get())?;
        self.command_mut(id)?.enabled_binding = Some(binding);
        Ok(())
    }
}
