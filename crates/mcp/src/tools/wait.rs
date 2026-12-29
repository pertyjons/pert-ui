//! `ui_wait`: waits until components appear, disappear or come to rest.
//!
//! The waiting happens on the call's own thread, which looks at the interface
//! now and then. Nothing is held on the UI thread, and the interface's clock is
//! the host's.

use super::{Arguments, Deadline, header, inspect, inspect::Filter, values};
use crate::{ToolError, ToolHost, ToolOutput, call::Slot, session::SessionShared};
use pert_ui::inspection::{ComponentInspection, Detail, SemanticValue};
use serde_json::{Map, Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) const DESCRIPTION: &str = "\
Waits for something in the interface, such as a dialog that opens, a result that \
arrives or an animation that ends, and reports the components found. Describe \
them as for `ui_inspect`; at least one filter is needed. `until` is `present` \
(the default), optionally with the expected `value` or `enabled`, `absent`, or \
`settled`, when what the filters match has stayed the same for `quiet_ms`. Only \
the matching components count, so use `within` to leave out live meters and \
clocks elsewhere. `met` and `components` tell what the last look found. That is \
the first look that found it so, or the one when the time was up. In a busy \
interface its answer can come a little after that, and still counts.";

/// How long to wait when the call does not say.
const TIME: u64 = 5000;
/// The longest wait. Clients often give up on a call after a minute.
const LONGEST: u64 = ToolHost::MAX_WAIT.as_millis() as u64;
const QUIET: u64 = 300;
const LONGEST_QUIET: u64 = 10_000;
/// The first pause between two looks. Later ones are longer.
const PAUSE: Duration = Duration::from_millis(16);
const LONGEST_PAUSE: Duration = Duration::from_millis(100);
/// The most components in the answer.
const REPORTED: usize = 10;

pub(super) fn schema() -> Value {
    let mut properties = inspect::filters();
    let time = |most: u64, description: String| {
        json!({
            "type": "integer",
            "minimum": 1,
            "maximum": most,
            "description": description
        })
    };
    for (name, property) in [
        (
            "until",
            json!({ "type": "string", "enum": ["present", "absent", "settled"] }),
        ),
        (
            "value",
            json!({
                "type": ["string", "number", "boolean"],
                "description": "With `present`: the value to wait for: text, a number, the state \
                                of a switch, or the label of the chosen option."
            }),
        ),
        (
            "enabled",
            json!({
                "type": "boolean",
                "description": "With `present`: whether the component must be enabled or disabled. Where \
                                `name_contains` found only items in it, one of those must be."
            }),
        ),
        (
            "timeout_ms",
            time(
                LONGEST,
                format!("How long to wait at most, {TIME} when missing."),
            ),
        ),
        (
            "quiet_ms",
            time(
                LONGEST_QUIET,
                format!("With `settled`: how long nothing may change, {QUIET} when missing."),
            ),
        ),
    ] {
        properties.insert(name.into(), property);
    }
    json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false,
        // Something to wait for. Clients do not take a schema that says so.
        "minProperties": 1
    })
}

/// What a component's value is compared with.
#[derive(Clone, Debug, PartialEq)]
enum Expected {
    Text(String),
    Number(f64),
    Bool(bool),
}

impl Expected {
    fn read(value: &Value) -> Option<Self> {
        match value {
            Value::String(text) => Some(Self::Text(text.clone())),
            Value::Number(number) => number.as_f64().map(Self::Number),
            Value::Bool(state) => Some(Self::Bool(*state)),
            _ => None,
        }
    }

    fn is(&self, value: &SemanticValue) -> bool {
        match (self, value) {
            (Self::Text(wanted), SemanticValue::Text(text)) => wanted == text,
            (Self::Text(wanted), SemanticValue::Choice { label, .. }) => {
                label.as_ref() == Some(wanted)
            }
            // Many controls keep their value with less precision than JSON.
            (Self::Number(wanted), SemanticValue::Number { value, .. }) => {
                (wanted - value).abs() <= 1e-6 * wanted.abs().max(1.0)
            }
            (Self::Bool(wanted), SemanticValue::Bool(state)) => wanted == state,
            _ => false,
        }
    }
}

#[derive(Debug, PartialEq)]
enum Until {
    Present {
        value: Option<Expected>,
        enabled: Option<bool>,
    },
    Absent,
    Settled(Duration),
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

fn time(arguments: &mut Arguments, name: &str, most: u64) -> Result<Option<Duration>, ToolError> {
    match arguments.number(name)? {
        Some(time) if !(1..=most).contains(&time) => {
            Err(invalid(format!("`{name}` must be from 1 to {most}")))
        }
        time => Ok(time.map(Duration::from_millis)),
    }
}

impl Until {
    fn read(arguments: &mut Arguments) -> Result<Self, ToolError> {
        let until = arguments.text("until")?;
        let value = arguments.any("value", "text, a number or a boolean", Expected::read)?;
        let enabled = arguments.choice("enabled")?;
        let quiet = time(arguments, "quiet_ms", LONGEST_QUIET)?;
        let until = match until.as_deref() {
            None | Some("present") => {
                if quiet.is_some() {
                    return Err(invalid("`quiet_ms` needs `until` to be `settled`"));
                }
                return Ok(Self::Present { value, enabled });
            }
            Some("absent") if quiet.is_none() => Self::Absent,
            Some("absent") => return Err(invalid("`quiet_ms` needs `until` to be `settled`")),
            Some("settled") => Self::Settled(quiet.unwrap_or(Duration::from_millis(QUIET))),
            Some(_) => return Err(invalid("`until` must be present, absent or settled")),
        };
        if value.is_some() || enabled.is_some() {
            return Err(invalid(
                "`value` and `enabled` need `until` to be `present`",
            ));
        }
        Ok(until)
    }

    /// Whether `record` is one that a wait for presence waits for.
    fn accepts(&self, record: &ComponentInspection, filter: &Filter) -> bool {
        let Self::Present { value, enabled } = self else {
            return true;
        };
        let semantics = record.details.semantics.as_ref();
        let has = |wanted: &Expected| {
            let value = semantics.and_then(|semantics| semantics.value.as_ref());
            value.is_some_and(|value| wanted.is(value))
        };
        let is = |wanted: bool| filter.has_enabled(record, wanted);
        value.as_ref().is_none_or(has) && enabled.is_none_or(is)
    }
}

/// A component without what changes when only somebody looks at it, and without
/// the diagnostic properties, which often count or time things. What a component
/// conceals may change without anyone hearing of it.
fn at_rest(mut record: ComponentInspection) -> ComponentInspection {
    record.dirty = None;
    record.subscriptions = 0;
    record.next_deadline = None;
    record.details.properties.clear();
    if let Some(semantics) = &mut record.details.semantics
        && semantics.protected
    {
        semantics.value = None;
        semantics.items.clear();
    }
    record
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let until = Until::read(&mut arguments)?;
    let limit = time(&mut arguments, "timeout_ms", LONGEST)?;
    let filter = Filter::read(&mut arguments)?;
    arguments.finish()?;
    if !filter.selects() {
        // Everything there is never rests, and is never absent.
        return Err(invalid(
            "say what to wait for, for example with `role` or `name`",
        ));
    }

    let started = Instant::now();
    let wait = Deadline::after(limit.unwrap_or(Duration::from_millis(TIME)));
    let mut pause = PAUSE;
    // What was seen last, and since when.
    let mut seen: Option<(Vec<ComponentInspection>, Instant)> = None;
    loop {
        // Before the question, so that a change on its way counts as later.
        let asked = Instant::now();
        let time = Deadline::after(session.host.timeout);
        let mut reply = inspect::read(session, &filter, Detail::Semantics, time)?;
        let mut components = std::mem::take(&mut reply.value.1);
        let (met, rest) = match until {
            Until::Present { .. } => {
                let found = components
                    .iter()
                    .any(|record| until.accepts(record, &filter));
                if found {
                    components.retain(|record| until.accepts(record, &filter));
                }
                (found, None)
            }
            Until::Absent => (components.is_empty(), None),
            Until::Settled(quiet) => {
                let now: Vec<_> = components.iter().cloned().map(at_rest).collect();
                let since = match seen.take() {
                    Some((before, since)) if before == now => since,
                    _ => Instant::now(),
                };
                // Waiting for nothing to stay nothing is a mistake or a moment.
                let rested = asked.saturating_duration_since(since);
                let some = !now.is_empty();
                let met = some && rested >= quiet;
                seen = Some((now, since));
                // The next look is when it may have rested for long enough.
                let rest = quiet.saturating_sub(rested).max(Duration::from_millis(1));
                (met, some.then_some(rest))
            }
        };
        let left = wait.left();
        if met || left.is_zero() {
            let mut answer = header(session, &reply);
            answer.insert("met".into(), met.into());
            answer.insert("waited_ms".into(), values::milliseconds(started.elapsed()));
            answer.insert("runtime_ms".into(), values::milliseconds(reply.value.0));
            report(&mut answer, &components, &filter);
            return Ok(ToolOutput::new(answer.into()));
        }
        let pause_now = pause.min(left).min(rest.unwrap_or(pause));
        if !call.pause(pause_now) {
            return Err(ToolError::Cancelled);
        }
        pause = (pause * 3 / 2).min(LONGEST_PAUSE);
    }
}

fn report(answer: &mut Map<String, Value>, components: &[ComponentInspection], filter: &Filter) {
    answer.insert("matched".into(), components.len().into());
    let first = components.iter().take(REPORTED);
    let first: Vec<_> = first.map(|record| filter.summary(record)).collect();
    answer.insert("components".into(), first.into());
}

#[cfg(test)]
mod tests;
