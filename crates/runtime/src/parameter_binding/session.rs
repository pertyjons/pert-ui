//! One local edit of a parameter, from its first preview to its outcome.

use super::{Inner, OperationStatus as _, delivery::PreviewEvent};
use crate::{
    EditError, EditOutcome, EditSequence, EditToken, EventContext, EventKind, ParameterValue,
    PreviewOutcome, ProfileOperation, RuntimeError, runtime::ContextLoss,
};
use std::{cell::Cell, rc::Rc};

pub(super) struct Gesture<T: ParameterValue> {
    parameter: Rc<Inner<T>>,
    token: EditToken,
    pub(super) sequence: Cell<u64>,
}
impl<T: ParameterValue> ContextLoss for Gesture<T> {
    fn cancel(&self) {
        let parameter = &self.parameter;
        if parameter.submitted(&self.token).is_some() {
            return;
        }
        let _timing = parameter.time(ProfileOperation::EditCancel);
        // The facade owns this token until guard drop; it has not been acknowledged.
        // No user callback executes while the core is borrowed.
        let result = {
            let mut state = parameter.state.borrow_mut();
            match state.outcome(&self.token) {
                Ok(Some(_)) => return,
                Ok(None) => state.cancel(&self.token),
                Err(error) => Err(error),
            }
        };
        parameter.record(EventKind::EditCancel, || result.status());
        debug_assert!(result.is_ok(), "retained gesture token must have a receipt");
        parameter.publish();
        // Lifecycle cleanup runs inside runtime operations: notify at the next
        // safe point rather than calling application code from here.
        if let Some(event) = parameter.take_terminal()
            && parameter.report().is_some()
        {
            parameter.defer(event);
        }
    }
}

/// One local edit gesture with automatic sequence ordering and terminal cleanup.
///
/// It is not cloneable or transferable between threads. Repeated terminal methods
/// replay the first outcome while the guard exists. Dropping it cancels unfinished
/// work and acknowledges the reserved receipt. Automatic cleanup of a finished
/// gesture emits no cancellation event. Context loss also cancels unfinished work; use
/// [`Self::outcome`] to inspect the retained result before dropping the guard.
/// Terminal lifecycle cleanup is permitted during an update; ordinary writes and
/// explicit gesture methods are still rejected in that phase.
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// fn send<T: Send>() {}
/// send::<pert_ui::EditSession<f32>>();
/// ```
#[must_use = "dropping an edit session cancels unfinished work"]
pub struct EditSession<T: ParameterValue> {
    pub(super) gesture: Rc<Gesture<T>>,
}

/// Shows the edit identity only; [`EditSession::outcome`] reads the result.
impl<T: ParameterValue> core::fmt::Debug for EditSession<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("EditSession")
            .field("token", &self.gesture.token)
            .finish_non_exhaustive()
    }
}

impl<T: ParameterValue> EditSession<T> {
    /// Guards the edit that `token` began, which ends when `context` loses its input.
    pub(super) fn attach(
        parameter: Rc<Inner<T>>,
        token: EditToken,
        context: &mut EventContext,
    ) -> Self {
        let gesture = Rc::new(Gesture {
            parameter,
            token,
            sequence: Cell::new(0),
        });
        let cleanup: Rc<dyn ContextLoss> = gesture.clone();
        context.attach(&cleanup);
        Self { gesture }
    }
    fn next_sequence(&self) -> Result<EditSequence, EditError> {
        self.gesture
            .sequence
            .get()
            .checked_add(1)
            .map(EditSequence::new)
            .ok_or(EditError::Exhausted)
    }

    /// Returns the edit identity, as carried by host notifications.
    pub fn token(&self) -> &EditToken {
        &self.gesture.token
    }

    /// Sends a validated preview with the next sequence, leaving the base unchanged.
    ///
    /// An accepted preview is delivered to a registered preview sink before this
    /// returns. If that delivery fails, this still returns `Applied`, but the edit
    /// has ended as `Rejected(DeliveryFailed)`; [`Self::outcome`] shows it.
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Parameter`](crate::Parameter)); [`EditError::Pending`] once a
    /// remote binding has submitted this edit's proposal;
    /// [`EditError::Finished`] after the edit ended; [`EditError::InvalidValue`]
    /// for a candidate the specification rejects; and [`EditError::Exhausted`]
    /// when the sequence cannot advance. Invalid candidates do not consume a
    /// sequence or terminate the gesture.
    pub fn update(&self, value: T) -> Result<PreviewOutcome, RuntimeError> {
        let Gesture {
            parameter, token, ..
        } = &*self.gesture;
        parameter.shared.writable()?;
        if parameter.submitted(token).is_some() {
            return Err(EditError::Pending.into());
        }
        let _timing = parameter.time(ProfileOperation::EditPreview);
        let sequence = self.next_sequence()?;
        let preview = value.clone();
        let result = parameter.change(EventKind::EditPreview, |state| {
            state.update(token, sequence, value)
        })?;
        self.gesture.sequence.set(sequence.get());
        if result == PreviewOutcome::Applied {
            let event = parameter.track(token, |tracked| {
                tracked.last_preview = Some(sequence);
                PreviewEvent {
                    token: tracked.token.clone(),
                    begin_revision: tracked.begin_revision,
                    begin_value: tracked.begin_value.clone(),
                    sequence,
                    value: preview,
                }
            });
            if let Some(event) = event {
                parameter.deliver_preview(event);
            }
        }
        Ok(result)
    }

    /// Commits a full final value once, or returns the previously retained outcome.
    /// A remote binding returns `Submitted` while external acceptance is pending;
    /// its base is unchanged until `RemoteHost::respond`. Repeated submission
    /// returns the original candidate and does not send a new mutation.
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Parameter`](crate::Parameter)), [`EditError::Exhausted`] when the
    /// sequence, or for a remote binding the revision its acceptance takes,
    /// cannot advance, and for a remote binding [`EditError::Unavailable`]
    /// while it is disconnected. Core commit validation failure is a terminal
    /// [`EditOutcome::Rejected`] result, releasing the preview, not an error.
    pub fn commit(&self, value: T) -> Result<EditOutcome<T>, RuntimeError> {
        let Gesture {
            parameter, token, ..
        } = &*self.gesture;
        let kind = EventKind::EditCommit;
        let _timing = parameter.time(ProfileOperation::EditCommit);
        parameter.admitted(kind, parameter.shared.writable())?;
        let known = self.outcome()?.or_else(|| {
            let value = parameter.submitted(token)?;
            Some(EditOutcome::Submitted { value })
        });
        if let Some(outcome) = known {
            parameter.record(kind, || outcome.status());
            return Ok(outcome);
        }
        let sequence = parameter.admitted(kind, self.next_sequence())?;
        // Before the attempt, which can end the edit and report it.
        parameter.track(token, |tracked| {
            tracked.commit_sequence.get_or_insert(sequence);
        });
        let result = match &parameter.remote {
            Some(remote) => remote.submit(parameter, token, sequence, value)?,
            None => parameter.change(kind, |state| state.commit(token, sequence, value))?,
        };
        self.gesture.sequence.set(sequence.get());
        Ok(result)
    }

    /// Cancels an unfinished gesture or returns its existing terminal result.
    /// A submitted remote proposal cannot be revoked here: returns `Submitted`
    /// and preserves its retained request/receipt for host reconciliation.
    ///
    /// # Errors
    /// Returns only a runtime phase error (see [`Parameter`](crate::Parameter)). The session's own token always
    /// has a receipt, so [`EditError::UnknownEdit`] would indicate a
    /// token-lifecycle defect.
    pub fn cancel(&self) -> Result<EditOutcome<T>, RuntimeError> {
        let Gesture {
            parameter, token, ..
        } = &*self.gesture;
        parameter.shared.writable()?;
        if let Some(value) = parameter.submitted(token) {
            return Ok(EditOutcome::Submitted { value });
        }
        let _timing = parameter.time(ProfileOperation::EditCancel);
        parameter.change(EventKind::EditCancel, |state| state.cancel(token))
    }

    /// Returns the retained terminal result, even after context/runtime loss.
    ///
    /// # Errors
    /// A valid facade-owned guard always has a receipt; `UnknownEdit` would indicate
    /// a token-lifecycle error. `None` means the gesture is still pending.
    pub fn outcome(&self) -> Result<Option<EditOutcome<T>>, EditError> {
        self.gesture
            .parameter
            .state
            .borrow()
            .outcome(&self.gesture.token)
    }
}

impl<T: ParameterValue> Drop for EditSession<T> {
    fn drop(&mut self) {
        let Gesture {
            parameter, token, ..
        } = &*self.gesture;
        if let Some(remote) = &parameter.remote
            && remote.drop_guard(token)
        {
            return;
        }
        self.gesture.cancel();
        let result = parameter.state.borrow_mut().acknowledge(token);
        debug_assert!(
            result.is_ok(),
            "guard acknowledges exactly one retained receipt"
        );
    }
}
