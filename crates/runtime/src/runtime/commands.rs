//! Single-pass command routing through presentation scopes.
use super::*;

mod chord;
mod queue;
mod registry;
mod routing;

pub use {
    chord::{CommandKey, CommandKeyInput, KeyChord, TextKeyOutcome},
    queue::{CommandReceipt, CommandStatus},
    routing::KeyDispatch,
};
pub(super) use {queue::QueuedCommand, registry::RegisteredCommand, routing::CommandPress};

/// Registration scope, resolved once for the invoking window and content target.
///
/// The scope decides where a binding sits in the key routing order that
/// [`Runtime::command_key_input`] lists: a `Capture` binding before the
/// focused control, and the others after it, so a control that consumes a
/// key in ordinary bubbling, such as a `VirtualList`
/// with Enter or Alt with an arrow, keeps it from them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandScope {
    /// Explicit application capture after text editing, before ordinary controls.
    ///
    /// Stage 7 of the routing order: after the text phase, so a focused
    /// editor keeps the keys it edits with, and before held-input
    /// registrations, Escape's dismissal, Tab traversal and the focused
    /// component's [`keyboard_event`](crate::Component::keyboard_event).
    Capture,
    /// Application fallback, available from every eligible window.
    ///
    /// Stage 11, last: after the focused component and its ancestors left the
    /// key, and after the `View` and `Window` bindings.
    Application,
    /// Bindings confined to one native window incarnation.
    ///
    /// Stage 11, after the `View` bindings and before the `Application`
    /// ones, for keys pressed in that window.
    Window(crate::NativeWindowId),
    /// Bindings for this retained presentation subtree. They follow detachment.
    ///
    /// Stage 11, first: the views containing the command target, innermost
    /// outward, after the focused component and its ancestors left the key.
    View(WidgetId),
}

/// Source of a shared command invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandSource {
    /// Physical key routing with native repeat classification.
    KeyBinding,
    /// Menu action using the target captured when the menu opened.
    Menu,
    /// Button action with an explicit target or the active content target.
    Button,
    /// Explicit application invocation.
    Programmatic,
}

/// Owned command context, safe to retain on the UI thread for menu invocation.
/// Every invocation revalidates window, target incarnation, visibility and modality.
#[derive(Clone, Debug)]
pub struct CommandContext {
    /// Native window in which the action was invoked; default result placement.
    pub window: crate::NativeWindowId,
    /// Captured active content target, absent when only window scope is available.
    pub target: Option<WidgetId>,
    /// Focused component at capture time, if any.
    pub focused: Option<WidgetId>,
    /// Invocation source, shared by keyboard/menu/button/programmatic callers.
    pub source: CommandSource,
    /// Whether this invocation came from an OS repeat.
    pub repeat: bool,
}

/// Stable command incarnation. Unregistering never retargets an old identity.
#[derive(Clone, Debug)]
pub struct CommandId {
    serial: u64,
    identity: Rc<()>,
}

impl PartialEq for CommandId {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial && Rc::ptr_eq(&self.identity, &other.identity)
    }
}

impl Eq for CommandId {}

impl std::hash::Hash for CommandId {
    /// Hashes the serial and the registry's identity, the parts equality
    /// compares.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.serial.hash(state);
        Rc::as_ptr(&self.identity).hash(state);
    }
}

/// Common command admission result. Disabled bindings reserve their chord.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandOutcome {
    /// The action completed successfully once.
    Invoked,
    /// A matching disabled action reserved the input without running.
    Disabled,
    /// A modal boundary blocked the invocation.
    Blocked,
    /// OS repeats are disabled for this command (the default).
    RepeatSuppressed,
}

/// Command name and contextual enabled state for menus, buttons and inspectors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandInfo {
    /// Human-readable nonblank name supplied by the host.
    pub name: String,
    /// Enabled for this exact validated context.
    pub enabled: bool,
}

/// One registered command as a captured context sees it: an owned row for a
/// command palette, a shortcut list or an inspector, from
/// [`Runtime::commands_for`].
///
/// The row is a snapshot. The context can change before it is used, so
/// invoking [`Self::id`] revalidates scope, modality and enabled state and may
/// still report `Disabled`, `Blocked` or a stale target.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct CommandEntry {
    /// The command's identity, for [`Runtime::invoke_command`] or
    /// [`EventContext::invoke_command`].
    pub id: CommandId,
    /// Human-readable nonblank name supplied by the host.
    pub name: String,
    /// Optional icon supplied by [`Runtime::set_command_icon`], for menus,
    /// buttons and command palettes. Presentation only: it is excluded from
    /// matching, spoken names and copied text.
    pub icon: Option<crate::IconSource>,
    /// The scope the command was registered in.
    pub scope: CommandScope,
    /// The chord aliases at the time of the snapshot, first alias first; empty
    /// for a command without a shortcut.
    pub shortcuts: Vec<KeyChord>,
    /// Enabled for this exact validated context, as [`Runtime::command_info`]
    /// reports it: `Ok(false)` when a modal blocks it or its predicate says
    /// so, and the predicate's error when it failed, which then affects only
    /// this row.
    pub enabled: Result<bool, RuntimeError>,
}

/// Read-only admission for one exact command context. A listing computes this
/// once instead of walking the mounted tree for every registered command.
#[derive(Clone, Copy)]
struct CommandModalPolicy {
    allows_target: bool,
    local_modal: bool,
}

impl CommandModalPolicy {
    fn admits(self, command: &RegisteredCommand) -> bool {
        self.allows_target
            && (!matches!(
                command.scope,
                CommandScope::Application | CommandScope::Capture
            ) || command.in_modals
                || !self.local_modal)
    }
}

impl native_windows::WindowShared {
    /// What a command invoked here now applies to.
    fn command_context(self: &Rc<Self>, source: CommandSource) -> CommandContext {
        CommandContext {
            window: native_windows::NativeWindowId(self.clone()),
            target: self.current_command_target().map(WidgetId),
            focused: self.focused.get().map(WidgetId),
            source,
            repeat: false,
        }
    }
}

impl Runtime {
    /// Selects an explicit content target independently of focus. None uses only
    /// window/application scopes.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `ForeignRuntime` or `Unmounted` for a foreign or unmounted target; and
    /// `StaleCommandTarget` for a hidden target or one in another window than the selected
    /// one.
    pub fn set_command_target(&mut self, target: Option<&WidgetId>) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        if let Some(target) = target {
            self.check(target)?;
            if !target.0.visible.get() || self.window_of(target)? != self.current_window() {
                return Err(RuntimeError::StaleCommandTarget);
            }
        }
        match target {
            Some(target) => self.window.shared.command_target.set(&target.0),
            None => self.window.shared.command_target.clear(),
        }
        Ok(())
    }
    /// Captures this window's current content target for a menu/button/host action.
    /// Toolbar/menu focus does not replace a content target with an unrelated view.
    pub fn command_context(&self, source: CommandSource) -> CommandContext {
        self.window.shared.command_context(source)
    }
    fn validate_command_context(&self, context: &CommandContext) -> Result<(), RuntimeError> {
        if !self.contains_window(&context.window) || !context.window.0.visible.get() {
            return Err(RuntimeError::StaleCommandTarget);
        }
        if let Some(target) = &context.target {
            self.check(target)
                .map_err(|_| RuntimeError::StaleCommandTarget)?;
            if !target.0.visible.get() || self.window_of(target)? != context.window {
                return Err(RuntimeError::StaleCommandTarget);
            }
        }
        Ok(())
    }
    /// Reads a command's label/enabled state for the exact captured target.
    /// Temporarily selects its window and discards stale optional focus, matching
    /// invocation context. The caller's selected root is restored even on failure.
    /// A modal-blocked command reports disabled. The predicate is read-only; this
    /// query does not flush pending UI changes or execute queued actions. Modal
    /// admission uses current root visibility and declared kind even before
    /// surface synchronization. A minimized application-modal owner still blocks
    /// other windows, and incomplete application-modal admission stays blocked.
    /// The read-only query makes one pass over all mounted nodes to inspect surface
    /// declarations; pending
    /// component updates remain unevaluated until a flush.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `StaleCommandTarget` when the context's window is gone or hidden, its target is
    /// foreign, unmounted, hidden or in another window, or the command's scope does not
    /// cover the target; `Unmounted` when the context's window cannot be selected;
    /// `StaleCommand` for a command that is unregistered or belongs to another runtime; and
    /// the error of the command's enabled predicate.
    pub fn command_info(
        &mut self,
        id: &CommandId,
        context: &CommandContext,
    ) -> Result<CommandInfo, RuntimeError> {
        self.inspect_commands(context, |ui, context| {
            let command = ui.command(id)?;
            if !ui.command_scope_allows(&command.scope, context) {
                return Err(RuntimeError::StaleCommandTarget);
            }
            Ok(CommandInfo {
                name: command.name.clone(),
                enabled: ui.command_modal_policy(context).admits(command)
                    && (command.enabled)(ui, context)?,
            })
        })
    }
    /// Reads commands as an invocation in `context` finds them, with its window
    /// selected meanwhile.
    fn inspect_commands<T>(
        &mut self,
        context: &CommandContext,
        read: impl FnOnce(&Self, &CommandContext) -> Result<T, RuntimeError>,
    ) -> Result<T, RuntimeError> {
        self.shared.writable()?;
        let context = self.current_command_context(context)?;
        let previous = self.current_window();
        self.select_window(&context.window)?;
        let result = {
            let _guard = self.shared.enter(Phase::Inspect);
            read(self, &context)
        };
        self.select_window(&previous)?;
        result
    }
    /// Lists every registered command whose scope covers the captured context,
    /// with its name, scope, shortcuts and enabled state, so an application
    /// can present commands without keeping a second registry.
    ///
    /// This is [`Self::command_info`] for all eligible commands at once, with
    /// its rules: the context's window is selected for the query and the
    /// caller's selection restored, stale optional focus is discarded, a
    /// modal-blocked command is listed as disabled, and predicates run
    /// read-only. A predicate's error is reported in its own row's
    /// [`CommandEntry::enabled`], so one failing predicate cannot hide the
    /// other commands. Application and capture commands are always eligible, window
    /// commands for their window, and view commands when the context's target
    /// lies in their view. Rows are sorted by name in code-point order, ties in
    /// registration order; ranking for a search is the caller's.
    ///
    /// The result is an owned snapshot. A command palette usually opens from a
    /// command's action, which receives the runtime and the invoking context:
    /// list there, publish the rows to the palette, and invoke the chosen
    /// row's id, which revalidates it.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{CommandScope, CommandSource, KeyChord, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let save = ui.register_command("Save", CommandScope::Application,
    ///     vec![KeyChord::primary('s')], |_, _| Ok(()))?;
    /// let export = ui.register_command("Export", CommandScope::Application,
    ///     Vec::new(), |_, _| Ok(()))?;
    /// let saving = ui.signal(false);
    /// ui.command_enabled_signal(&export, saving.read_only())?;
    /// let context = ui.command_context(CommandSource::Programmatic);
    /// let rows = ui.commands_for(&context)?;
    /// let names: Vec<_> = rows.iter().map(|row| (row.name.as_str(), row.enabled.clone())).collect();
    /// assert_eq!(names, [("Export", Ok(false)), ("Save", Ok(true))]);
    /// assert_eq!(rows[1].id, save);
    /// assert_eq!(rows[1].shortcuts, [KeyChord::primary('s')]);
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    ///
    /// Mounted surface declarations are inspected once for the entire listing,
    /// independently of the number of eligible commands.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// `StaleCommandTarget` when the context's window is gone or hidden or its target is
    /// foreign, unmounted, hidden or in another window; and `Unmounted` when the context's
    /// window cannot be selected. Predicate errors are per row, not errors of the listing.
    pub fn commands_for(
        &mut self,
        context: &CommandContext,
    ) -> Result<Vec<CommandEntry>, RuntimeError> {
        self.inspect_commands(context, |ui, context| {
            let modal = ui.command_modal_policy(context);
            // Registration order: the map is keyed by increasing serial.
            let mut rows: Vec<_> = ui
                .commands
                .values()
                .filter(|command| ui.command_scope_allows(&command.scope, context))
                .map(|command| CommandEntry {
                    id: command.id.clone(),
                    name: command.name.clone(),
                    icon: command.icon.clone(),
                    scope: command.scope.clone(),
                    shortcuts: command.chords.clone(),
                    enabled: if modal.admits(command) {
                        (command.enabled)(ui, context)
                    } else {
                        Ok(false)
                    },
                })
                .collect();
            // Stable, so equal names keep registration order.
            rows.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(rows)
        })
    }
    /// A captured context, revalidated: its target must still hold, while a stale
    /// optional focus is discarded.
    fn current_command_context(
        &self,
        context: &CommandContext,
    ) -> Result<CommandContext, RuntimeError> {
        self.validate_command_context(context)?;
        let mut context = context.clone();
        context.focused = context.focused.filter(|focused| {
            self.window_of(focused).ok().as_ref() == Some(&context.window)
                && focused.0.visible.get()
        });
        Ok(context)
    }
    fn command_scope_allows(&self, scope: &CommandScope, context: &CommandContext) -> bool {
        match scope {
            CommandScope::Application | CommandScope::Capture => true,
            CommandScope::Window(window) => *window == context.window,
            CommandScope::View(view) => context
                .target
                .as_ref()
                .is_some_and(|target| self.descendant(target.0.serial, view.0.serial)),
        }
    }
    /// Invokes the shared action path for keyboard, menus, buttons and host calls.
    ///
    /// Revalidates context, scope, modality and enabled state each time. A stale
    /// menu never retargets another editor. Results default to the invoking window;
    /// the action may explicitly target another validated window. Callback errors
    /// propagate without replaying an action or rolling back completed host work.
    /// The action may call runtime operations that flush, such as
    /// [`Self::reveal_and_focus`]; recursively invoking the same command returns
    /// [`RuntimeError::BorrowConflict`].
    ///
    /// Two side effects precede and follow the action:
    ///
    /// - Before admission, every presentation root is flushed as by
    ///   [`HostIntegration::flush_windows`](crate::host::HostIntegration::flush_windows), so a
    ///   modal opened through a signal is admitted
    ///   before the captured target is validated. A flush error, even from a
    ///   component unrelated to the command, is returned before the command is
    ///   admitted, and the action does not run.
    /// - An action that returns an error is followed by
    ///   [`HostIntegration::cancel_input`](crate::host::HostIntegration::cancel_input):
    ///   held keys, pointer buttons, capture and component gestures in the
    ///   selected window end, as after any failed input callback, and the error
    ///   is returned.
    ///
    /// Admission uses the synchronized surface frontier, without walking all
    /// mounted nodes again.
    ///
    /// The window selected before the call is selected again afterwards, unless
    /// the action retired it.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`](crate::RuntimeError::Closed) after shutdown, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// the flush errors of
    /// [`HostIntegration::flush_windows`](crate::host::HostIntegration::flush_windows), before
    /// admission; the context and
    /// command errors of [`Self::command_info`]; `BorrowConflict` when the action invokes
    /// itself; and the action's own error, after
    /// [`HostIntegration::cancel_input`](crate::host::HostIntegration::cancel_input). An error
    /// returned by the action is an explicit command failure, including a nested
    /// runtime error that the action chooses to propagate. Catch and handle an
    /// unrelated nested delivery error inside the action to keep the command
    /// successful. A refused
    /// admission is not an error: it is a [`CommandOutcome`] such as `Blocked` or
    /// `Disabled`.
    pub fn invoke_command(
        &mut self,
        id: &CommandId,
        context: CommandContext,
    ) -> Result<CommandOutcome, RuntimeError> {
        self.shared.writable()?;
        let previous = self.current_window();
        let _running = self.shared.hold(|shared| &shared.command_dispatching, true);
        // Admit signal-driven modal changes in every root before validating a
        // captured target. This also separates successive queued invocations.
        self.flush_windows(self.now())?;
        let result = self.invoke_command_inner(id, &context);
        if self.contains_window(&previous) {
            self.select_window(&previous)?;
        }
        result
    }
    fn invoke_command_inner(
        &mut self,
        id: &CommandId,
        context: &CommandContext,
    ) -> Result<CommandOutcome, RuntimeError> {
        self.shared.writable()?;
        let context = self.current_command_context(context)?;
        self.select_window(&context.window)?;
        let command = self.command(id)?;
        if !self.command_scope_allows(&command.scope, &context) {
            return Err(RuntimeError::StaleCommandTarget);
        }
        if !self
            .synchronized_command_modal_policy(&context)
            .admits(command)
        {
            return Ok(CommandOutcome::Blocked);
        }
        let repeats = command.repeat;
        let action = command.action.clone();
        let enabled = command.enabled.clone();
        let is_enabled = {
            let _guard = self.shared.enter(Phase::Inspect);
            enabled(self, &context)?
        };
        if !is_enabled {
            return Ok(CommandOutcome::Disabled);
        }
        if context.repeat && !repeats {
            return Ok(CommandOutcome::RepeatSuppressed);
        }
        let mut action = action
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)?;
        let result = {
            let _errors = super::notify::InputErrorGuard::new(&self.shared);
            action(self, &context)
        };
        if result.is_err() {
            self.cancel_failed_input()?;
            if let Some(input) = self.shared.notification_input.borrow().as_ref() {
                input.command_cleanup.set(true);
            }
        }
        result?;
        Ok(CommandOutcome::Invoked)
    }
    /// Cancels input after a failure whose error is reported instead. What
    /// failed may have shut the runtime down, which already ended all input.
    fn cancel_failed_input(&mut self) -> Result<(), RuntimeError> {
        match self.cancel_input() {
            Err(RuntimeError::Closed) => Ok(()),
            result => result,
        }
    }
    // Input and invocation have synchronized every window before admission.
    // Their policy visits surface roots rather than every mounted component.
    fn synchronized_command_modal_policy(&self, context: &CommandContext) -> CommandModalPolicy {
        let local_modal = self
            .window
            .surfaces
            .iter()
            .any(|surface| self.active_modal_kind(surface.root).is_some());
        let allows_target = context
            .target
            .as_ref()
            .or(context.focused.as_ref())
            .map_or_else(
                || !local_modal && self.active_application_modals().next().is_none(),
                |target| self.modal_allows(target.0.serial),
            );
        CommandModalPolicy {
            allows_target,
            local_modal,
        }
    }
    fn command_modal_policy(&self, context: &CommandContext) -> CommandModalPolicy {
        let target = context.target.as_ref().or(context.focused.as_ref());
        let mut policy = CommandModalPolicy {
            allows_target: true,
            local_modal: false,
        };
        // A newly shown root may not be in the last surface frontier. Queries
        // inspect current mounted declarations, without layout or admission work.
        for (&root, entry) in &self.entries {
            let window = entry.node.window();
            if !entry.node.mounted.get() || (!entry.node.visible.get() && window.visible.get()) {
                continue;
            }
            let Some(kind) = self.surface_kind(root).filter(|kind| kind.modal()) else {
                continue;
            };
            if kind == crate::SurfaceKind::ApplicationDialog
                && self.application_modal_active(root)
                && target.is_none_or(|target| !self.descendant(target.0.serial, root))
            {
                policy.allows_target = false;
            }
            if !entry.node.visible.get() || !entry.node.in_window(&context.window.0) {
                continue;
            }
            policy.local_modal = true;
            // Its own window is blocked for as long as it presents the modal,
            // also an application dialog whose session has just ended.
            let allowed = target.is_some_and(|target| {
                self.descendant(target.0.serial, root)
                    || (kind == crate::SurfaceKind::ViewDialog
                        && entry
                            .node
                            .presentation_parent_serial()
                            .is_some_and(|owner| !self.descendant(target.0.serial, owner)))
            });
            policy.allows_target &= allowed;
        }
        policy
    }
    pub(super) fn select_content_target(&mut self, serial: u64) {
        let target = self.presented_in(serial).find(|entry| {
            let serial = entry.node.serial;
            self.surface_kind(serial).is_some_and(crate::SurfaceKind::modal)
                || entry.component.command_target()
                || self.commands.values().any(|command| {
                    matches!(&command.scope, CommandScope::View(view) if view.0.serial == serial)
                })
        });
        if let Some(target) = target {
            self.window.shared.command_target.set(&target.node);
        }
    }
}
