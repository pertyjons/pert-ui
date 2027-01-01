//! `ui_input`: a sequence of clicks, drags, keys and text.

mod steps;

use super::{Arguments, Deadline, inspect, values};
use crate::{
    InputRefusal, ToolError, ToolOutput,
    call::Slot,
    host::HostShared,
    input::{Action, Command, Done, Holding, Message, Stop},
    session::SessionShared,
    ticket::Ticket,
};
use pert_ui::{PointerButton, SendError, inspection::ComponentInspection};
use serde_json::{Map, Value};
use std::{
    sync::{Arc, atomic::Ordering, mpsc::channel},
    time::Duration,
};
use steps::read_steps;
pub(super) use steps::{read_aim, schema};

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
/// its clock is taken to stand still.
const STANDS: u32 = 5;
/// The pause before it is asked again when it told the same time.
const AGAIN: Duration = Duration::from_millis(100);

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
    // The interface's time when it last asked to wait, and how often it had said
    // the same before that.
    let mut last = None;
    let mut stood = 0;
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
        let outcome = ticket.wait(&answer, false).map_err(|error| match error {
            // It never started.
            ToolError::TimedOut => refused(InputRefusal::Expired),
            // Slow, or the application ended or panicked in the middle.
            ToolError::OutcomeUnknown { .. } => ToolError::OutcomeUnknown {
                completed: Some(completed),
            },
            error => error,
        })?;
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
                stood = if last == Some(at) { stood + 1 } else { 0 };
                last = Some(at);
                let control = host.control.is_paused();
                let paused = control == Some(true);
                // Waiting does not help when the clock does not run.
                if paused || (control.is_none() && stood == STANDS) {
                    return Err(refused(InputRefusal::TooSoon { wait, paused }));
                }
                // A running application too can carry out several things at the
                // same time, so it is asked again after a while.
                let pause = if stood == 0 { wait } else { AGAIN };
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
        let (mut state, left_out) = record.map(inspect::state)?;
        if let Value::Object(fields) = &mut state {
            fields.remove("focused");
        }
        Some((state, left_out))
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
