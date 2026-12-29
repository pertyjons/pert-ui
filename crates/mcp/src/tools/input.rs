//! `ui_input`: a sequence of clicks, drags, keys and text.

use super::{Arguments, Deadline, arguments::exclusive, inspect, values};
use crate::{
    InputRefusal, ToolError, ToolOutput,
    call::Slot,
    host::HostShared,
    input::{
        Action, Aim, Command, Destination, Done, Holding, Key, Message, Place, Stop, held_keys,
        modifiers,
    },
    session::SessionShared,
    ticket::{GivenUp, Ticket},
};
use pert_ui::{Modifiers, PointerButton, SendError, inspection::ComponentInspection};
use serde_json::{Map, Value, json};
use std::sync::{
    Arc,
    atomic::Ordering,
    mpsc::{RecvTimeoutError, channel},
};

pub(super) const DESCRIPTION: &str = "\
Operates the interface as a user would: a list of `steps`, each a click, hover, \
drag, scroll, key, text, set_value or reveal. Every step checks its target first and is \
refused when the target is gone, when the pointer would not reach it because it \
is out of view or covered, when it is disabled and the step would press it, or \
when it does not have the focus that keys and text need. A refused step has pressed and typed nothing, though the pointer may have moved \
there. The steps before it stay done; `completed_steps` tells how many. With \
`input_stopped`, part of a step was done before something got in the way. \
To give a slider, a knob or a number field an exact number, use `set_value`. \
To fill in a text field: click it, press `Primary+A`, then send `text` and \
`Enter`. An inline number or slider that has the focus takes `text` too, also \
before it is edited. Characters go in `text`: `key` presses a key without typing. Use `reveal` for a component that is out of view. To look at the \
interface in the middle of a gesture, `press`, `move` and `release`, or \
`key_down` and `key_up`, in as many calls as you need. What you hold is let go \
of without completing it by `cancel`, by a step that fails or stops halfway, \
after `lets_go_after_ms` without a step, or when a person takes over. The answer describes \
the last step's target afterwards. `handled` is false when nothing was seen to react, \
so inspect before you send it again. When \
`pending` is true the interface has more to do; inspect again. After the error \
`outcome_unknown` or `input_failed`, inspect before you try again.";

/// The most steps of one call.
const STEPS: usize = 20;
/// The most presses of a key in one step.
const REPEATS: u64 = 50;
/// The most bytes of text in one step.
const TEXT: usize = 20_000;

const KEY: &str = "a key such as Enter, Tab, Escape, Backspace, ArrowDown, PageUp, F2 or S, with \
     modifiers as in Ctrl+Shift+S; Primary is Ctrl, or Cmd on macOS";
const MODIFIERS: &str = "modifiers such as Ctrl or Ctrl+Shift";
const HELD: &str = "one key, or modifiers such as Shift or Ctrl+Shift";
const PAIR: &str = "[x, y]";

pub(super) fn schema() -> Value {
    let id =
        |description: &str| json!({ "type": "integer", "minimum": 0, "description": description });
    let text = |description: String| json!({ "type": "string", "description": description });
    let pair = |description: &str| {
        json!({
            "type": "array",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2,
            "description": description
        })
    };
    let step = json!({
        "type": "object",
        "properties": {
            "do": {
                "type": "string",
                "enum": [
                    "click", "hover", "drag", "scroll", "key", "text", "set_value", "reveal",
                    "press", "move", "release", "cancel", "key_down", "key_up"
                ]
            },
            "id": id("The component, by its id from `ui_inspect`. For key, key_down and text: the \
                      component that must have the focus, or nothing for what has it in \
                      `window`. For move: where to go, instead of `by`. Otherwise required, \
                      except for release, cancel and key_up."),
            "at": pair("Where in the component, as fractions of its width and height: [0, 0] is \
                        the top left. The middle of what is in view when missing. For click, \
                        hover, scroll, press, move and the start of a drag."),
            "item": id("For click, hover, scroll, drag, press and move: a row that the component draws itself, \
                        by its index in `items`."),
            "item_name": text("The row, by its name. Together with `item` both must fit.".into()),
            "button": {
                "type": "string",
                "enum": ["primary", "secondary", "middle"],
                "description": "For click and press; primary when missing."
            },
            "count": {
                "type": "integer",
                "minimum": 1,
                "maximum": REPEATS,
                "description": "Clicks in quick succession, at most 3: 2 is a double click. For \
                                a key, how often to press it."
            },
            "modifiers": text(format!("For click, drag and scroll: {MODIFIERS}.")),
            "by": pair("For drag, move and scroll: how far, in logical pixels. A positive scroll shows \
                        later content."),
            "to": pair("For drag: where to end, as fractions of the component, or of `to_id`."),
            "to_id": id("For drag: another component to end on, in its middle without `to`."),
            "key": text(format!("For key: {KEY}. For key_down and key_up: {HELD}.")),
            "window": id("For key, key_down and text without `id`: the window. The main window when missing."),
            "text": text("For text: what to type where the caret is. It goes to what has the focus; \
                 with `id`, only if that is this component.".into()),
            "value": {
                "type": "number",
                "description": "For set_value: the number, in the unit and the range of the \
                                component's `value`. The component needs neither the focus nor \
                                to be scrolled into view, but `reveal` it first when its \
                                `placement` is hidden."
            }
        },
        "required": ["do"],
        "additionalProperties": false
    });
    json!({
        "type": "object",
        "properties": {
            "steps": { "type": "array", "items": step, "minItems": 1, "maxItems": STEPS }
        },
        "required": ["steps"],
        "additionalProperties": false
    })
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

fn required<T>(value: Option<T>, name: &str) -> Result<T, ToolError> {
    value.ok_or_else(|| invalid(format!("`{name}` is missing")))
}

pub(super) fn read_aim(step: &mut Arguments) -> Result<Aim, ToolError> {
    let id = required(step.number("id")?, "id")?;
    let at = step.numbers("at", PAIR)?;
    let index = step.number("item")?;
    let name = step.text("item_name")?;
    let item = index.is_some() || name.is_some();
    exclusive(&[("at", at.is_some()), ("item", item)])?;
    let place = match at {
        Some(at) => Place::At(at),
        None if item => Place::Item {
            // An index beyond the address space is beyond every list.
            index: index.map(|index| usize::try_from(index).unwrap_or(usize::MAX)),
            name,
        },
        None => Place::Middle,
    };
    Ok(Aim { id, place })
}

fn read_button(step: &mut Arguments) -> Result<PointerButton, ToolError> {
    let button = step.parsed(
        "button",
        "primary, secondary or middle",
        |name| match name {
            "primary" => Some(PointerButton::Primary),
            "secondary" => Some(PointerButton::Secondary),
            "middle" => Some(PointerButton::Middle),
            _ => None,
        },
    )?;
    Ok(button.unwrap_or(PointerButton::Primary))
}

fn read_modifiers(step: &mut Arguments) -> Result<Modifiers, ToolError> {
    let held = step.parsed("modifiers", MODIFIERS, modifiers)?;
    Ok(held.unwrap_or_default())
}

fn read_count(step: &mut Arguments, most: u64) -> Result<u8, ToolError> {
    match step.number("count")? {
        None => Ok(1),
        Some(count) if (1..=most).contains(&count) => Ok(u8::try_from(count).unwrap_or(u8::MAX)),
        Some(_) => Err(invalid(format!("`count` must be from 1 to {most}"))),
    }
}

/// What `value` must be.
const EXACT: &str = "a number that a 64-bit float holds exactly";

/// A number, unless it is a whole one that would become another.
fn exact(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    let whole = value.as_i64().map(i128::from);
    let whole = whole.or_else(|| value.as_u64().map(i128::from));
    whole
        .is_none_or(|whole| number as i128 == whole)
        .then_some(number)
}

fn read_step(step: Value) -> Result<Action, ToolError> {
    let mut step = Arguments::new(step)?;
    let kind = required(step.text("do")?, "do")?;
    let action = match kind.as_str() {
        "click" => Action::Click {
            aim: read_aim(&mut step)?,
            button: read_button(&mut step)?,
            count: read_count(&mut step, 3)?,
            modifiers: read_modifiers(&mut step)?,
        },
        "hover" => Action::Hover(read_aim(&mut step)?),
        "scroll" => Action::Scroll {
            aim: read_aim(&mut step)?,
            by: required(step.numbers("by", PAIR)?, "by")?,
            modifiers: read_modifiers(&mut step)?,
        },
        "drag" => {
            let aim = read_aim(&mut step)?;
            let by = step.numbers("by", PAIR)?;
            let to = step.numbers("to", PAIR)?;
            let to_id = step.number("to_id")?;
            exclusive(&[("by", by.is_some()), ("to", to.is_some())])?;
            exclusive(&[("by", by.is_some()), ("to_id", to_id.is_some())])?;
            let to = match (by, to, to_id) {
                (Some(by), ..) => Destination::By(by),
                (None, None, None) => {
                    return Err(invalid("a drag needs `by`, `to` or `to_id`"));
                }
                (None, to, id) => Destination::Place(Aim {
                    id: id.unwrap_or(aim.id),
                    place: to.map_or(Place::Middle, Place::At),
                }),
            };
            let modifiers = read_modifiers(&mut step)?;
            Action::Drag { aim, to, modifiers }
        }
        "key" => {
            let focus = step.number("id")?;
            let window = step.number("window")?;
            exclusive(&[("id", focus.is_some()), ("window", window.is_some())])?;
            Action::Key {
                key: required(step.parsed("key", KEY, Key::read)?, "key")?,
                count: read_count(&mut step, REPEATS)?,
                focus,
                window,
            }
        }
        "text" => {
            let text = required(step.text("text")?, "text")?;
            if text.len() > TEXT {
                return Err(invalid(format!("`text` must be at most {TEXT} bytes")));
            }
            let focus = step.number("id")?;
            let window = step.number("window")?;
            exclusive(&[("id", focus.is_some()), ("window", window.is_some())])?;
            Action::Text {
                text,
                focus,
                window,
            }
        }
        "set_value" => Action::SetValue {
            id: required(step.number("id")?, "id")?,
            number: required(step.any("value", EXACT, exact)?, "value")?,
        },
        "reveal" => Action::Reveal(required(step.number("id")?, "id")?),
        "press" => Action::Press {
            aim: read_aim(&mut step)?,
            button: read_button(&mut step)?,
        },
        "move" => match step.numbers("by", PAIR)? {
            Some(by) => Action::Move(Destination::By(by)),
            None => Action::Move(Destination::Place(read_aim(&mut step)?)),
        },
        "release" => Action::Release,
        "cancel" => Action::Cancel,
        "key_down" => {
            let focus = step.number("id")?;
            let window = step.number("window")?;
            exclusive(&[("id", focus.is_some()), ("window", window.is_some())])?;
            Action::KeyDown {
                keys: required(step.parsed("key", HELD, held_keys)?, "key")?,
                focus,
                window,
            }
        }
        "key_up" => Action::KeyUp(required(step.parsed("key", HELD, held_keys)?, "key")?),
        _ => {
            return Err(invalid(
                "`do` must be click, hover, drag, scroll, key, text, set_value, reveal, \
                 press, move, \
                 release, cancel, key_down or key_up",
            ));
        }
    };
    step.finish()?;
    Ok(action)
}

/// Every step is read before the first is sent.
fn read_steps(mut arguments: Arguments) -> Result<Vec<Action>, ToolError> {
    let steps = required(arguments.list("steps")?, "steps")?;
    arguments.finish()?;
    if steps.is_empty() || steps.len() > STEPS {
        return Err(invalid(format!(
            "`steps` must have from 1 to {STEPS} steps"
        )));
    }
    let steps = steps.into_iter().enumerate().map(|(index, step)| {
        read_step(step).map_err(|error| match error {
            ToolError::InvalidArguments(message) => invalid(format!("step {index}: {message}")),
            error => error,
        })
    });
    steps.collect()
}

/// The right to send input, which one call has at a time.
struct Lease(Arc<HostShared>);

impl Lease {
    fn take(host: &Arc<HostShared>) -> Result<Self, ToolError> {
        if host.input_in_use.swap(true, Ordering::AcqRel) {
            return Err(ToolError::InputInUse);
        }
        Ok(Self(host.clone()))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.input_in_use.store(false, Ordering::Release);
    }
}

/// So many times after the first wait the interface can tell the same time before
/// its clock is taken to stand still, and so long is the pause in between.
const STANDS: u32 = 5;
const AGAIN: std::time::Duration = std::time::Duration::from_millis(100);

/// Has the UI thread carry out one step.
fn send(
    session: &Arc<SessionShared>,
    call: &Arc<Slot>,
    action: &Action,
    completed: usize,
    deadline: Deadline,
) -> Result<Done, ToolError> {
    let host = &session.host;
    if action.holds() {
        host.watch.start()?;
    }
    let refused = |refusal| ToolError::InputRefused { completed, refusal };
    // Whether the step met something held, which it then has to meet again.
    let mut holding = false;
    // The interface's time when it asked to wait, and how often it said the same
    // after that.
    let mut stood = (None, 0);
    loop {
        // A cancelled call has its outcome already.
        if call.is_settled() {
            return Err(ToolError::Cancelled);
        }
        let (reply, answer) = channel();
        let ticket = Ticket::new(session, call, deadline);
        let command = Command {
            ticket: ticket.clone(),
            action: action.clone(),
            holding,
            reply,
        };
        host.input
            .send(Message::Step(command))
            .map_err(|error| match error {
                // Steps that expired still wait for the interface to drop them.
                SendError::Full(_) => refused(InputRefusal::Expired),
                SendError::Closed(_) => ToolError::Closed,
            })?;
        let outcome = match answer.recv_timeout(deadline.left()) {
            Ok(outcome) => outcome,
            Err(error) => match (ticket.give_up(), error) {
                (GivenUp::Finished, _) => answer.recv().map_err(|_| ToolError::OutcomeUnknown {
                    completed: Some(completed),
                })?,
                (GivenUp::Withdrawn, RecvTimeoutError::Timeout) => {
                    return Err(refused(InputRefusal::Expired));
                }
                // Dropped without starting: too late, or the host is gone.
                (GivenUp::Withdrawn, RecvTimeoutError::Disconnected) if ticket.is_late() => {
                    return Err(refused(InputRefusal::Expired));
                }
                (GivenUp::Withdrawn, RecvTimeoutError::Disconnected) => {
                    return Err(ToolError::Closed);
                }
                // Slow, or the application ended or panicked in the middle.
                (GivenUp::Running, _) => {
                    return Err(ToolError::OutcomeUnknown {
                        completed: Some(completed),
                    });
                }
            },
        };
        match outcome {
            Ok(done) => return Ok(done),
            Err(Stop::Refused(refusal)) => return Err(refused(refusal)),
            Err(Stop::Broken(refusal)) => {
                return Err(ToolError::InputStopped { completed, refusal });
            }
            Err(Stop::Failed { sent, error }) => {
                return Err(ToolError::InputFailed {
                    completed,
                    sent,
                    error,
                });
            }
            Err(Stop::Later {
                wait,
                at,
                holding: held,
            }) => {
                holding = held;
                let paused = host.control.is_paused();
                stood = match stood {
                    (Some(before), times) if before == at => (Some(at), times + 1),
                    _ => (Some(at), 0),
                };
                // Waiting does not help when the clock does not run.
                if paused == Some(true) || (paused.is_none() && stood.1 == STANDS) {
                    return Err(refused(InputRefusal::TooSoon {
                        wait,
                        paused: paused == Some(true),
                    }));
                }
                // A running application too can carry out several things at the
                // same time, so it is asked again after a while.
                let pause = if stood.1 == 0 { wait } else { AGAIN };
                if pause >= deadline.left() {
                    return Err(refused(InputRefusal::Expired));
                }
                // Ends early when the call is cancelled.
                call.pause(pause);
            }
        }
    }
}

/// The least that tells which component is meant.
pub(super) fn brief(record: &ComponentInspection) -> Value {
    let mut fields = Map::new();
    fields.insert("id".into(), record.id.into());
    let semantics = record.details.semantics.as_ref();
    if let Some(semantics) = semantics {
        fields.insert("role".into(), values::name(&semantics.role));
    }
    match semantics.and_then(|semantics| semantics.name.as_ref()) {
        Some(name) => fields.insert("name".into(), values::text(name)),
        None => fields.insert("key".into(), values::text(&record.key)),
    };
    fields.into()
}

/// Whether `ui_inspect` would say something else about a component or its items,
/// except for where the focus is.
fn changed(before: Option<&ComponentInspection>, after: Option<&ComponentInspection>) -> bool {
    let state = |record: Option<&ComponentInspection>| {
        let (mut state, cut, items) = record.map(inspect::state)?;
        if let Value::Object(fields) = &mut state {
            fields.remove("focused");
        }
        Some((state, cut, items))
    };
    state(before) != state(after)
}

fn report(action: &Action, done: &Done) -> Value {
    let mut fields = Map::new();
    let kind = match action {
        Action::Click { .. } => "click",
        Action::Hover(_) => "hover",
        Action::Drag { .. } => "drag",
        Action::Scroll { .. } => "scroll",
        Action::Key { .. } => "key",
        Action::Text { .. } => "text",
        Action::SetValue { .. } => "set_value",
        Action::Reveal(_) => "reveal",
        Action::Press { .. } => "press",
        Action::Move(_) => "move",
        Action::Release => "release",
        Action::Cancel => "cancel",
        Action::KeyDown { .. } => "key_down",
        Action::KeyUp(_) => "key_up",
    };
    fields.insert("do".into(), kind.into());
    if let Some(recipient) = &done.recipient {
        fields.insert("recipient".into(), brief(recipient));
    }
    if let Some(at) = done.at {
        // As it was sent, since a rounded one can be in the next component.
        let at = [at.x(), at.y()].map(values::single);
        fields.insert("at".into(), at.to_vec().into());
    }
    if let Some(handled) = done.handled {
        fields.insert("handled".into(), handled.into());
    }
    if done.target.is_some() {
        let changed = changed(done.before.as_ref(), done.after.as_ref());
        fields.insert("target_changed".into(), changed.into());
    }
    fields.into()
}

fn held(holding: &Holding) -> Value {
    let mut fields = Map::new();
    fields.insert("window".into(), holding.window.into());
    if let Some(button) = holding.button {
        let button = match button {
            PointerButton::Primary => "primary",
            PointerButton::Secondary => "secondary",
            _ => "middle",
        };
        fields.insert("button".into(), button.into());
    }
    if !holding.keys.is_empty() {
        let keys: Vec<_> = holding.keys.iter().map(values::name).collect();
        fields.insert("keys".into(), keys.into());
    }
    let time = values::milliseconds(holding.time);
    fields.insert("lets_go_after_ms".into(), time);
    fields.into()
}

pub(super) fn run(
    session: &Arc<SessionShared>,
    arguments: Arguments,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let steps = read_steps(arguments)?;
    let lease = Lease::take(&session.host)?;
    let holder = session.clone();
    call.at_end(move |answered| {
        // Until this is settled, no other call can begin to hold something.
        let _lease = lease;
        if !answered {
            // A caller that does not get the answer does not know what it holds.
            holder.give_up();
        }
    });
    let mut reports = Vec::new();
    let mut last = Done::default();
    for action in &steps {
        last = send(session, call, action, reports.len(), deadline).inspect_err(|error| {
            // The client does not know what it holds, so it holds nothing. After
            // another refusal it can still choose how to go on.
            let known = matches!(
                error,
                ToolError::InputRefused { refusal, .. } if *refusal != InputRefusal::Expired
            );
            if !known {
                session.give_up();
            }
        })?;
        reports.push(report(action, &last));
    }
    let mut answer = Map::new();
    answer.insert("observation".into(), session.observe().into());
    answer.insert("completed_steps".into(), reports.len().into());
    answer.insert("steps".into(), reports.into());
    if last.target.is_some() {
        // `null` when the step removed it.
        let target = last.after.as_ref().map_or(Value::Null, inspect::summary);
        answer.insert("target".into(), target);
    }
    let focused = last.focused.as_ref().map_or(Value::Null, brief);
    answer.insert("focused".into(), focused);
    answer.insert("pending".into(), last.pending.into());
    if let Some(holding) = &last.holding {
        answer.insert("holding".into(), held(holding));
    }
    Ok(ToolOutput::new(answer.into()))
}

#[cfg(test)]
mod tests;
