//! The one seam between built-in discrete controls and their value: a UI-local
//! signal, a parameter driven through its public edit protocol, or a
//! controlled control's described value.
//!
//! Parameter bindings use only public API (`snapshot`, `spec`, `delivery_status`,
//! `authority_status`, `begin_edit`), so a custom control can reproduce what the built-ins do.
use crate::shared::access::Mode;
use crate::shared::adopt::is_same_any;
use crate::*;
use std::rc::Rc;

/// What a control reads from its binding during update.
pub(crate) struct Reading<T> {
    /// The value to display: a parameter's preview or base, or the signal value.
    pub(crate) value: T,
    /// What the binding allows: always editable for a signal. A parameter is
    /// read-only by its specification or while its authority has yet to answer,
    /// and unavailable while its host or authority is gone or its delivery is
    /// faulted.
    pub(crate) mode: Mode,
    /// The parameter revision observed, the expected revision of the next edit.
    pub(crate) revision: Revision,
    /// The parameter's display name, for controls whose label follows it.
    pub(crate) name: Option<String>,
    /// Options supplied by a choice parameter's specification.
    pub(crate) options: Option<Vec<Choice<T>>>,
}

impl<T> Reading<T> {
    /// The reading of a binding that only holds a value.
    fn open(value: T) -> Self {
        Self {
            value,
            mode: Mode::Editable,
            revision: Revision::INITIAL,
            name: None,
            options: None,
        }
    }
}

pub(crate) trait ValueBinding<T>: std::any::Any {
    /// Reads the current state, subscribing the component for repaint.
    fn read(&self, cx: &mut UpdateContext) -> Result<Reading<T>, RuntimeError>;
    /// The current value without subscribing.
    fn current(&self) -> Result<T, RuntimeError>;
    /// Applies one user choice observed at `observed`. Returns whether the value
    /// changed locally or a remote proposal was admitted for submission.
    /// Choosing the current value is a no-op; protocol refusals (a busy,
    /// stale, read-only, unavailable or faulted parameter) change nothing and
    /// return `false`; runtime failures propagate.
    fn choose(
        &self,
        cx: &mut EventContext,
        value: T,
        observed: Revision,
    ) -> Result<bool, RuntimeError>;
    /// Whether `other` edits the same signal or parameter as this binding.
    /// Reconciliation keeps pending input only while the target is the same.
    fn same_target(&self, other: &dyn ValueBinding<T>) -> bool;
    /// Whether the binding supplies its own options, replacing any fixed list.
    fn supplies_options(&self) -> bool {
        false
    }
}

/// Whether two bindings edit the same target; see [`ValueBinding::same_target`].
pub(crate) fn same_binding<T: 'static>(
    a: &Rc<dyn ValueBinding<T>>,
    b: &Rc<dyn ValueBinding<T>>,
) -> bool {
    a.same_target(&**b)
}

impl<T: Clone + PartialEq + 'static> ValueBinding<T> for Signal<T> {
    fn read(&self, cx: &mut UpdateContext) -> Result<Reading<T>, RuntimeError> {
        Ok(Reading::open(cx.read_paint(self)?))
    }
    fn current(&self) -> Result<T, RuntimeError> {
        self.get()
    }
    fn choose(&self, _: &mut EventContext, value: T, _: Revision) -> Result<bool, RuntimeError> {
        self.set_changed(value)
    }
    fn same_target(&self, other: &dyn ValueBinding<T>) -> bool {
        is_same_any(self, other)
    }
}

/// A controlled control's value: the application owns it and describes it,
/// and the control shows it without ever writing it.
pub(crate) struct Controlled(pub(crate) bool);

impl Controlled {
    /// Only a controlled description supplies a value before the next update.
    pub(crate) fn described(binding: &dyn ValueBinding<bool>) -> Option<bool> {
        (binding as &dyn std::any::Any)
            .downcast_ref::<Self>()
            .map(|value| value.0)
    }
}

impl ValueBinding<bool> for Controlled {
    fn read(&self, _: &mut UpdateContext) -> Result<Reading<bool>, RuntimeError> {
        Ok(Reading::open(self.0))
    }
    fn current(&self) -> Result<bool, RuntimeError> {
        Ok(self.0)
    }
    /// Writes nothing: every user choice is a proposal, which the control
    /// reports to its callback; only a new description changes the value.
    fn choose(&self, _: &mut EventContext, _: bool, _: Revision) -> Result<bool, RuntimeError> {
        Ok(true)
    }
    /// Two described values are one target only while they are equal, so a
    /// changed value cancels input armed against the old one.
    fn same_target(&self, other: &dyn ValueBinding<bool>) -> bool {
        let other: &dyn std::any::Any = other;
        other
            .downcast_ref::<Self>()
            .is_some_and(|other| other.0 == self.0)
    }
}

/// What a parameter lets a control do. A dropped host, a faulted delivery and
/// a remote authority that is gone make it unavailable. While a connected
/// authority has yet to answer a proposal, the control keeps the focus and
/// refuses changes, as a read-only one does.
fn mode_of<T: ParameterValue>(
    available: bool,
    delivery: DeliveryStatus,
    authority: Option<&AuthorityStatus<T>>,
    spec: &ParameterSpec<T>,
) -> Mode {
    if !available || delivery == DeliveryStatus::Faulted {
        return Mode::Unavailable;
    }
    match authority {
        None | Some(AuthorityStatus::Ready | AuthorityStatus::Resolved { .. }) => {
            Mode::Editable.restricted(spec.is_editable())
        }
        Some(AuthorityStatus::Pending(_)) => Mode::ReadOnly,
        Some(AuthorityStatus::Unknown(_) | AuthorityStatus::Disconnected) => Mode::Unavailable,
    }
}

/// Reads a parameter's snapshot and specification with what it lets the
/// control do.
pub(crate) fn read_parameter<T: ParameterValue>(
    parameter: &Parameter<T>,
    cx: &mut UpdateContext,
) -> Result<(ParameterSnapshot<T>, ParameterSpec<T>, Mode), RuntimeError> {
    let snapshot = cx.read_paint(&parameter.snapshot())?;
    let delivery = cx.read_paint(&parameter.delivery_status())?;
    // Metadata replacement advances the revision, so the snapshot subscription
    // also covers the specification.
    let spec = parameter.spec()?;
    let authority = parameter
        .authority_status()
        .map(|status| cx.read_paint(&status))
        .transpose()?;
    let mode = mode_of(snapshot.available, delivery, authority.as_ref(), &spec);
    Ok((snapshot, spec, mode))
}

/// What [`read_parameter`] reads, without subscribing, for an event that comes
/// before the update of a change.
pub(crate) fn parameter_now<T: ParameterValue>(
    parameter: &Parameter<T>,
) -> Result<(ParameterSnapshot<T>, ParameterSpec<T>, Mode), RuntimeError> {
    let snapshot = parameter.snapshot().get()?;
    let delivery = parameter.delivery_status().get()?;
    let spec = parameter.spec()?;
    let authority = parameter
        .authority_status()
        .map(|status| status.get())
        .transpose()?;
    let mode = mode_of(snapshot.available, delivery, authority.as_ref(), &spec);
    Ok((snapshot, spec, mode))
}

/// Ends an edit with `value`, and returns whether it was committed or
/// submitted.
pub(crate) fn committed<T: ParameterValue>(
    session: &EditSession<T>,
    value: T,
) -> Result<bool, RuntimeError> {
    Ok(matches!(
        refused(session.commit(value))?,
        Some(EditOutcome::Committed { .. } | EditOutcome::Submitted { .. })
    ))
}

/// Maps a binding failure to the control contract: runtime errors propagate,
/// protocol refusals are reported as "nothing changed".
pub(crate) fn refused<R>(result: Result<R, RuntimeError>) -> Result<Option<R>, RuntimeError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(RuntimeError::Binding(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// One begin/commit pair for a changed value, beginning at the observed revision.
pub(crate) fn choose_parameter<T: ParameterValue>(
    parameter: &Parameter<T>,
    cx: &mut EventContext,
    value: T,
    observed: Revision,
) -> Result<bool, RuntimeError> {
    if parameter.snapshot().get()?.base == value {
        return Ok(false);
    }
    let Some(session) = refused(parameter.begin_edit(cx, observed))? else {
        return Ok(false);
    };
    committed(&session, value)
}

/// Sets a parameter to the value `candidate` makes of a number, given the base it
/// has, as one complete edit from its present revision, whatever a control last
/// showed of it. Returns how the edit ended, if there was one.
///
/// The value counts as set only once it is the base: another view's preview of it
/// can still be taken back.
pub(crate) fn set_parameter<T: ParameterValue + Copy>(
    parameter: &Parameter<T>,
    cx: &mut EventContext,
    candidate: impl FnOnce(&ParameterSpec<T>, T) -> Option<T>,
) -> Result<(SetNumberOutcome, Option<EditOutcome<T>>), RuntimeError> {
    let (snapshot, spec, mode) = parameter_now(parameter)?;
    if !mode.is_editable() || snapshot.edit_source.is_some() {
        return Ok((SetNumberOutcome::Unavailable, None));
    }
    let Some(value) = candidate(&spec, snapshot.base).filter(|value| spec.validate(value).is_ok())
    else {
        return Ok((SetNumberOutcome::Refused, None));
    };
    if snapshot.base == value {
        return Ok((SetNumberOutcome::Set, None));
    }
    let Some(session) = refused(parameter.begin_edit(cx, snapshot.revision))? else {
        return Ok((SetNumberOutcome::Unavailable, None));
    };
    let ended = match refused(session.update(value))? {
        Some(_) => refused(session.commit(value))?,
        // The host did not take the preview, which can end the edit.
        None => None,
    };
    let ended = match ended {
        Some(ended) => Some(ended),
        None => session.outcome()?,
    };
    let outcome = match &ended {
        Some(EditOutcome::Committed { .. } | EditOutcome::Submitted { .. }) => {
            SetNumberOutcome::Set
        }
        Some(EditOutcome::Rejected(EditError::InvalidValue(_) | EditError::RejectedByHost)) => {
            SetNumberOutcome::Refused
        }
        _ => SetNumberOutcome::Unavailable,
    };
    Ok((outcome, ended))
}

/// The value of a continuous parameter for `number`, unless that is outside the
/// range before it is rounded, or has more decimals than the parameter keeps and
/// is not its `base` already. A bound is also the short decimal it is shown as.
pub(crate) fn rounded(spec: &ParameterSpec<f32>, number: f64, base: f32) -> Option<f32> {
    let both = |bound: f32| (f64::from(bound), InspectValue::decimal(bound));
    let (low, high) = (both(spec.minimum()), both(spec.maximum()));
    let value = number as f32;
    let inside = (low.0.min(low.1)..=high.0.max(high.1)).contains(&number);
    // Adding zero turns -0 into 0.
    (inside && (value == base || spec.round(value) == value)).then_some(value + 0.0)
}

fn displayed<T: Clone>(snapshot: &ParameterSnapshot<T>) -> T {
    snapshot
        .preview
        .clone()
        .unwrap_or_else(|| snapshot.base.clone())
}

impl ValueBinding<bool> for Parameter<bool> {
    fn read(&self, cx: &mut UpdateContext) -> Result<Reading<bool>, RuntimeError> {
        let (snapshot, spec, mode) = read_parameter(self, cx)?;
        Ok(Reading {
            value: displayed(&snapshot),
            mode,
            revision: snapshot.revision,
            name: Some(spec.name().to_owned()),
            options: None,
        })
    }
    fn current(&self) -> Result<bool, RuntimeError> {
        Ok(displayed(&self.snapshot().get()?))
    }
    fn choose(
        &self,
        cx: &mut EventContext,
        value: bool,
        observed: Revision,
    ) -> Result<bool, RuntimeError> {
        choose_parameter(self, cx, value, observed)
    }
    fn same_target(&self, other: &dyn ValueBinding<bool>) -> bool {
        is_same_any(self, other)
    }
}

impl ValueBinding<ChoiceId> for Parameter<ChoiceId> {
    fn read(&self, cx: &mut UpdateContext) -> Result<Reading<ChoiceId>, RuntimeError> {
        let (snapshot, spec, mode) = read_parameter(self, cx)?;
        Ok(Reading {
            value: displayed(&snapshot),
            mode,
            revision: snapshot.revision,
            name: Some(spec.name().to_owned()),
            options: Some(
                spec.options()
                    .iter()
                    .map(|option| {
                        Choice::new(option.id().clone(), option.label())
                            .with_description(option.description().unwrap_or_default())
                            .in_group(option.group().unwrap_or_default())
                    })
                    .collect(),
            ),
        })
    }
    fn current(&self) -> Result<ChoiceId, RuntimeError> {
        Ok(displayed(&self.snapshot().get()?))
    }
    fn choose(
        &self,
        cx: &mut EventContext,
        value: ChoiceId,
        observed: Revision,
    ) -> Result<bool, RuntimeError> {
        choose_parameter(self, cx, value, observed)
    }
    fn same_target(&self, other: &dyn ValueBinding<ChoiceId>) -> bool {
        is_same_any(self, other)
    }
    fn supplies_options(&self) -> bool {
        true
    }
}
