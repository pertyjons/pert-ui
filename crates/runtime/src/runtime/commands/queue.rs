//! Commands that components invoke, which wait for the next flush.

use super::*;

/// Reactive completion of a queued menu/button invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandStatus {
    /// The action will run at the next runtime flush, outside the component borrow.
    Pending,
    /// One common invocation path completed or rejected admission.
    Finished(Result<CommandOutcome, RuntimeError>),
    /// Runtime shutdown discarded the request before invocation.
    Cancelled,
}

/// UI-local completion of one queued menu/button invocation.
///
/// The status is stored outside the runtime's signal graph, like an
/// [`TaskReceipt`](crate::TaskReceipt)'s, so it stays readable after
/// runtime shutdown, where [`CommandStatus::Cancelled`] reports an invocation
/// the shutdown discarded. [`Self::status_binding`] mirrors it as a binding, so
/// a component can report a typed failure without polling while the runtime
/// lives. Retaining a receipt retains neither the command nor the runtime.
///
/// Receipts compare equal when they report the same invocation: clones of one
/// receipt are equal, and two invocations are different even when they end in
/// the same status.
#[derive(Clone)]
#[must_use = "the receipt is the only report of the invocation's result, including the \
              action's own error"]
pub struct CommandReceipt(ReceiptStatus<CommandStatus>);

impl CommandReceipt {
    /// Pending or the retained terminal result, readable after shutdown.
    /// Reading creates no subscription or timer.
    #[must_use]
    pub fn status(&self) -> CommandStatus {
        self.0.get()
    }
    /// The same status as a binding, so a component that reads it during
    /// update is invalidated when the invocation finishes. Like every binding
    /// it reads `Err(RuntimeError::Closed)` after runtime shutdown; use
    /// [`Self::status`] then.
    pub fn status_binding(&self) -> ReadSignal<CommandStatus> {
        self.0.binding()
    }
}

impl PartialEq for CommandReceipt {
    fn eq(&self, other: &Self) -> bool {
        self.0.same(&other.0)
    }
}

impl Eq for CommandReceipt {}

/// Shows the current status, as [`CommandReceipt::status`] reads it.
impl std::fmt::Debug for CommandReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandReceipt")
            .field("status", &self.status())
            .finish()
    }
}

pub(in crate::runtime) struct QueuedCommand {
    id: CommandId,
    context: CommandContext,
    receipt: CommandReceipt,
}

impl EventContext {
    /// Captures the active content target independently of toolbar/menu focus.
    /// Retain this context when opening a menu. A removed/moved target will fail
    /// validation at invocation; a stale optional focused identity is discarded.
    pub fn command_context(&self, source: CommandSource) -> CommandContext {
        self.node.window().command_context(source)
    }
    /// Queues the exact shared command from a button or captured menu target.
    /// The next flush revalidates target, scope, enabled state and modality
    /// before calling host code once, outside this component borrow, through
    /// [`Runtime::invoke_command`] with its side effects. Observe the receipt:
    /// action failures are retained there, never silently lost or replayed.
    /// Associated keyboard text must already be suppressed by routing.
    ///
    /// # Errors
    /// Returns `CommandQueueFull` when [`Runtime::MAX_QUEUED_COMMANDS`]
    /// invocations are waiting, or the runtime phase/shutdown error, without
    /// queueing the invocation.
    pub fn invoke_command(
        &self,
        id: &CommandId,
        context: CommandContext,
    ) -> Result<CommandReceipt, RuntimeError> {
        self.node.shared.writable()?;
        let mut requests = self.node.shared.command_requests.borrow_mut();
        if requests.len() >= Runtime::MAX_QUEUED_COMMANDS {
            return Err(RuntimeError::CommandQueueFull);
        }
        let receipt = CommandReceipt(ReceiptStatus::new(
            self.node.shared.clone(),
            CommandStatus::Pending,
        ));
        requests.push(QueuedCommand {
            id: id.clone(),
            context,
            receipt: receipt.clone(),
        });
        Ok(receipt)
    }
}

impl QueuedCommand {
    /// Stores a terminal status and publishes it to the receipt's binding,
    /// which cannot fail, in any phase and after shutdown alike.
    fn finish(&self, status: CommandStatus) {
        self.receipt.0.set(status);
    }
    /// Discards an invocation that runtime shutdown ended before it ran.
    pub(in crate::runtime) fn cancel(self) {
        self.finish(CommandStatus::Cancelled);
    }
}

impl Drop for QueuedCommand {
    fn drop(&mut self) {
        // A request dropped without a terminal status, for example by an
        // unwinding action, reports cancellation rather than staying pending.
        if self.receipt.status() == CommandStatus::Pending {
            self.finish(CommandStatus::Cancelled);
        }
    }
}

impl Runtime {
    // Documented on `crate::host::HostIntegration::flush_commands`.
    pub(crate) fn flush_commands(&mut self) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.dispatch_queued_commands()
    }
    // Documented on `crate::host::HostIntegration::has_command_requests`.
    pub(crate) fn has_command_requests(&self) -> bool {
        !self.shared.command_requests.borrow().is_empty()
    }
    pub(in crate::runtime) fn dispatch_queued_commands(&mut self) -> Result<(), RuntimeError> {
        let Some(_running) = self.shared.begin(|shared| &shared.command_dispatching) else {
            return Ok(());
        };
        let requests = std::mem::take(&mut *self.shared.command_requests.borrow_mut());
        for request in requests {
            // An earlier action may have shut the runtime down; the rest of the
            // batch was discarded with it rather than failing admission.
            let status = if self.shared.closed.get() {
                CommandStatus::Cancelled
            } else {
                // This boundary captures failures in a receipt instead of
                // propagating them to the input whose flush services the queue.
                let _errors = super::notify::InputErrorGuard::new(&self.shared);
                CommandStatus::Finished(self.invoke_command(&request.id, request.context.clone()))
            };
            request.finish(status);
        }
        Ok(())
    }
    /// Maximum number of queued command invocations, from
    /// [`EventContext::invoke_command`], waiting for the next flush. An
    /// invocation beyond it is refused with [`RuntimeError::CommandQueueFull`];
    /// the queue is emptied by every flush and by
    /// [`HostIntegration::flush_commands`](crate::host::HostIntegration::flush_commands).
    pub const MAX_QUEUED_COMMANDS: usize = 64;
}
