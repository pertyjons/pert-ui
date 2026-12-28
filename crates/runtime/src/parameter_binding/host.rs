//! The adapter's side of a parameter: authoritative writes, metadata and removal.

use super::Inner;
use crate::{
    EventKind, ParameterId, ParameterSpec, ParameterValue, ProfileOperation, RuntimeError,
};
use std::rc::Rc;

/// Authoritative owner of a synchronous local parameter, separate from its controls.
///
/// Dropping the owner removes the incarnation, rejects an active edit as
/// unavailable, attempts its terminal notification and then releases the sinks.
/// The owner is intentionally not `Clone`; controls clone [`Parameter`](crate::Parameter). It owns
/// no application processor, persistence or undo stack and is UI-thread-local.
///
/// # Host notifications
///
/// Delivery is opt-in. With no sink only the local receipt protocol applies. Call
/// [`Self::on_outcome`] before exposing editable controls to observe each edit's
/// end once, for application undo or forwarding, and optionally
/// [`Self::on_preview`] for audition. Dispatch is synchronous, after the whole
/// transition and snapshot publication, with no parameter state borrowed, before the
/// initiating operation returns. External writes, replacement and removal publish
/// their final state before the invalidated edit's terminal event. Replays, failed
/// begins, stale or invalid previews and writes without an active edit produce no
/// event, and there is no backfill of earlier edits.
///
/// During a sink call reads are permitted, but every write to the owning runtime,
/// its signals, bindings, registrations and sessions fails with
/// [`RuntimeError::WriteDuringDelivery`]; defer UI work to the next application
/// event. Cleanup a sink causes, such as dropping a session, applies at once and
/// is notified after the call returns, never recursively. Sinks must return
/// promptly, must not block, panic or call time-critical producer code; the library neither
/// preempts nor bounds their duration and does not catch panics. Sinks should not
/// capture strong handles that form ownership cycles.
///
/// | Situation | Result |
/// |---|---|
/// | Terminal sink returns `Ok` | The adapter accepted responsibility; this is not engine acknowledgement. |
/// | Terminal sink returns `Err` | The event and error are retained, the parameter is faulted and refuses edits; the local outcome is unchanged. |
/// | Preview sink returns `Err` | The preview and error are retained, the edit ends as `Rejected(DeliveryFailed)` with its preview cleared, and the terminal sink is attempted once. The fault remains even if that succeeds. |
/// | [`Self::retry_outcome`] | Calls the terminal sink again with the same event. Success clears a terminal-only fault. |
/// | [`Self::resolve_delivery`] | The application reconciled, or retired a removed parameter; clears the report. |
///
/// There is no automatic retry, rollback or polling. Local commit results are
/// unchanged by delivery failures: a commit still returns `Committed`. Explicit
/// [`Self::remove`] keeps the sinks for recovery; drop and runtime shutdown
/// release them, storing a notification that could not run with a
/// [`SinkErrorKind::Closed`](crate::SinkErrorKind::Closed) error. No callback runs after shutdown.
///
/// An application undo stack fed by terminal events, with a custom toggle
/// component committing an edit:
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use std::{cell::RefCell, rc::Rc};
/// use pert_ui::{
///     Component, EditOutcome, Element, EventContext, KeyAction, KeyCode, KeyEvent, KeyTransition,
///     KeyboardState, Parameter, ParameterId, ParameterSpec, Runtime, RuntimeError, UpdateContext,
/// };
///
/// struct Switch(Parameter<bool>);
/// impl Component for Switch {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
///     fn focusable(&self) -> bool { true }
///     fn key_input(
///         &mut self,
///         cx: &mut EventContext,
///         event: KeyEvent,
///         _: &KeyboardState,
///     ) -> Result<(), RuntimeError> {
///         if event.code == KeyCode::Space && event.transition == KeyTransition::Released {
///             let snap = self.0.snapshot().get()?;
///             self.0.begin_edit(cx, snap.revision)?.commit(!snap.base)?;
///         }
///         Ok(())
///     }
/// }
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let (bypass, host) = ui.parameter(
///     ParameterId::new(1, 1, "bypass")?,
///     ParameterSpec::boolean("Bypass", false)?,
/// )?;
/// let undo = Rc::new(RefCell::new(Vec::new()));
/// let stack = undo.clone();
/// let monitor = host.on_outcome(move |event| {
///     if let EditOutcome::Committed { .. } = event.outcome {
///         stack.borrow_mut().push((event.token.clone(), event.begin_value));
///     }
///     Ok(())
/// })?;
/// let toggle = ui.mount_tree(Element::new("bypass", Switch(bypass.clone())))?;
/// ui.focus(&toggle)?;
/// ui.key_input(KeyCode::Space, KeyAction::Press)?;
/// ui.key_input(KeyCode::Space, KeyAction::Release)?;
/// assert!(bypass.snapshot().get()?.base);
/// assert_eq!(undo.borrow().len(), 1);
/// assert!(!monitor.snapshot().is_faulted());
///
/// // Undo is an authoritative host write of the recorded value.
/// let (_, before) = undo.borrow_mut().pop().ok_or("an undo entry")?;
/// host.write_base(before)?;
/// assert!(!bypass.snapshot().get()?.base);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// The host side stays on the UI thread as well:
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// fn send<T: Send>() {}
/// send::<pert_ui::ParameterHost<f32>>();
/// ```
#[must_use = "dropping the host removes the parameter and releases its sinks"]
pub struct ParameterHost<T: ParameterValue> {
    pub(super) inner: Rc<Inner<T>>,
}

/// Shows the identity only, like [`Parameter`](crate::Parameter)'s `Debug`.
impl<T: ParameterValue> core::fmt::Debug for ParameterHost<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ParameterHost")
            .field("id", &self.inner.id)
            .finish_non_exhaustive()
    }
}

impl<T: ParameterValue> ParameterHost<T> {
    /// Returns the complete immutable host-assigned identity, the same as the
    /// bound [`Parameter::id`](crate::Parameter::id). Readable after removal and runtime shutdown.
    pub fn id(&self) -> &ParameterId {
        &self.inner.id
    }

    /// Performs an external authoritative write, invalidating any active preview.
    ///
    /// Even an equal value advances the revision and ends an active edit as
    /// `Rejected(Conflict)`: the new base is published, then that edit's
    /// [`TerminalEvent`](crate::TerminalEvent), with its `begin_value`, is
    /// delivered to the terminal sink before this returns. Without an active
    /// edit no sink is called; an application that writes the base, for undo or
    /// reset, forwards the value to its engine itself. Engine acknowledgements of an edit the adapter
    /// already accepted are adapter bookkeeping, not a write: echoing them here
    /// would spuriously cancel a newer gesture.
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Parameter`](crate::Parameter)), or the refusals of
    /// [`ParameterState::write_base`](crate::ParameterState::write_base): [`EditError::Unavailable`](crate::EditError::Unavailable) after
    /// removal, [`EditError::InvalidValue`](crate::EditError::InvalidValue) and [`EditError::Exhausted`](crate::EditError::Exhausted). A
    /// refused write changes nothing.
    pub fn write_base(&self, value: T) -> Result<(), RuntimeError> {
        let _timing = self.inner.time(ProfileOperation::HostWrite);
        self.inner
            .change(EventKind::HostWrite, |state| state.write_base(value))
    }

    /// Replaces metadata atomically after validating the current base and overlay,
    /// and invalidates edits; see [`ParameterState::replace_spec`](crate::ParameterState::replace_spec).
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Parameter`](crate::Parameter)), or the refusals of
    /// [`ParameterState::replace_spec`](crate::ParameterState::replace_spec): [`EditError::Unavailable`](crate::EditError::Unavailable) after
    /// removal, [`EditError::InvalidValue`](crate::EditError::InvalidValue) when the new specification rejects
    /// the base or the overlay, and [`EditError::Exhausted`](crate::EditError::Exhausted). A refused
    /// replacement changes nothing.
    pub fn replace_spec(&self, spec: ParameterSpec<T>) -> Result<(), RuntimeError> {
        let _timing = self.inner.time(ProfileOperation::Metadata);
        self.inner
            .change(EventKind::Metadata, |state| state.replace_spec(spec))
    }

    /// Supplies an effective overlay without modifying base or preview.
    ///
    /// `None` restores local preview/base following. This is a synchronous testing/
    /// host seam, not sequenced telemetry or a callback-safe sender. Validation
    /// follows [`ParameterSpec::validate_effective`]. The editable position follows
    /// preview/base. A drag face can show a separate read-only mark for an
    /// effective reading. For exact values, subscribe to [`Parameter::snapshot`](crate::Parameter::snapshot).
    /// Validate against the editable spec to indicate clipping without normalizing
    /// or writing the overlay back.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ParameterId, ParameterSpec, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.25)?;
    /// let (parameter, host) = ui.parameter(ParameterId::new(1, 1, "amount")?, spec.clone())?;
    /// let display = parameter.snapshot().map(move |snapshot| {
    ///     let shown = snapshot.effective; // already falls back to preview/base
    ///     if spec.validate(&shown).is_err() {
    ///         format!("{shown} (outside editable domain)")
    ///     } else {
    ///         shown.to_string()
    ///     }
    /// })?;
    /// host.set_effective(Some(1.5))?;
    /// assert_eq!(display.get()?, "1.5 (outside editable domain)");
    /// assert_eq!(parameter.snapshot().get()?.base, 0.25);
    /// host.set_effective(None)?;
    /// assert_eq!(display.get()?, "0.25");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Parameter`](crate::Parameter)), [`EditError::Unavailable`](crate::EditError::Unavailable) after
    /// removal, or [`EditError::InvalidValue`](crate::EditError::InvalidValue) for an overlay
    /// [`ParameterSpec::validate_effective`] rejects. A refused overlay changes
    /// nothing.
    pub fn set_effective(&self, value: Option<T>) -> Result<(), RuntimeError> {
        let _timing = self.inner.time(ProfileOperation::Effective);
        self.inner
            .change(EventKind::Effective, |state| state.set_effective(value))
    }

    /// Removes this incarnation. Retained controls become unavailable; an active
    /// edit ends as `Rejected(Unavailable)` and is notified. Sinks and any
    /// retained report stay available for [`Self::retry_outcome`] and
    /// [`Self::resolve_delivery`].
    ///
    /// # Errors
    /// Returns only a runtime phase error (see [`Parameter`](crate::Parameter)). Repeated removal is harmless.
    pub fn remove(&self) -> Result<(), RuntimeError> {
        self.inner.shared.writable()?;
        if let Some(remote) = &self.inner.remote {
            remote.retire();
        }
        let _timing = self.inner.time(ProfileOperation::ParameterRemoved);
        self.inner.change(EventKind::ParameterRemoved, |state| {
            state.remove();
            Ok(())
        })
    }
}

impl<T: ParameterValue> Drop for ParameterHost<T> {
    fn drop(&mut self) {
        let _timing = self.inner.time(ProfileOperation::ParameterRemoved);
        self.inner.remove_and_release();
    }
}
