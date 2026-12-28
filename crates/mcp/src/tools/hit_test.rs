//! `ui_hit_test`: what a press at a point would reach.

use super::{Arguments, Deadline, arguments::exclusive, input, values};
use crate::{
    ToolError, ToolOutput,
    call::Slot,
    input::{Found, Probe, Reached, Stop, Subject},
    session::SessionShared,
};
use pert_ui::{ModalScope, SendError};
use serde_json::{Map, Value, json};
use std::sync::{
    Arc,
    mpsc::{RecvTimeoutError, channel},
};

pub(super) const DESCRIPTION: &str = "\
Reports what a press would reach at a point, without pressing: give a component \
by `id`, or a `point` in a window. `reaches` is `component`, `nothing`, \
`dismisses` when the press would only close an open menu or popover, `blocked` \
when a dialog stops it, or `captured` or `drag` while something holds the \
pointer. `path` lists the component there and those around it, from the inside \
out. Use it to see what covers a control, or which component is at a place in \
an image.";

pub(super) fn schema() -> Value {
    let id =
        |description: &str| json!({ "type": "integer", "minimum": 0, "description": description });
    let pair = |description: &str| {
        json!({
            "type": "array",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2,
            "description": description
        })
    };
    json!({
        "type": "object",
        "properties": {
            "id": id("The component to aim at."),
            "at": pair("With `id`: where in the component, as fractions of its width and height. \
                        The middle of what is in view when missing."),
            "item": id("With `id`: a row that the component draws itself, by its index."),
            "item_name": {
                "type": "string",
                "description": "With `id`: the row, by its name."
            },
            "point": pair("[x, y] in the window's logical pixels."),
            "window": id("With `point`: the window. The main window when missing.")
        },
        "additionalProperties": false
    })
}

fn read(arguments: &mut Arguments) -> Result<Subject, ToolError> {
    let point = arguments.numbers("point", "[x, y] in logical pixels")?;
    let window = arguments.number("window")?;
    let Some(at) = point else {
        if window.is_some() {
            let message = "`window` needs `point`".to_owned();
            return Err(ToolError::InvalidArguments(message));
        }
        return Ok(Subject::Aim(input::read_aim(arguments)?));
    };
    let id = arguments.number("id")?;
    exclusive(&[("point", true), ("id", id.is_some())])?;
    Ok(Subject::Point { window, at })
}

fn report(found: &Found) -> Map<String, Value> {
    let mut answer = Map::new();
    let (reaches, scope) = match found.reached {
        Reached::Component => ("component", None),
        Reached::Captured => ("captured", None),
        Reached::Drag => ("drag", None),
        Reached::Dismisses => ("dismisses", None),
        Reached::Blocked(scope) => ("blocked", Some(scope)),
        Reached::Nothing => ("nothing", None),
    };
    answer.insert("window".into(), found.window.into());
    let at = [found.at.x(), found.at.y()].map(|side| values::number(f64::from(side)));
    answer.insert("point".into(), at.to_vec().into());
    answer.insert("reaches".into(), reaches.into());
    if let Some(scope) = scope {
        let scope = match scope {
            ModalScope::Application => "application",
            ModalScope::Window => "window",
            _ => "view",
        };
        answer.insert("blocks".into(), scope.into());
    }
    // Containers without a role say little; the first one is what is hit.
    let path = found.path.iter().enumerate();
    let told = path.filter(|(index, record)| *index == 0 || record.details.semantics.is_some());
    let path: Vec<_> = told.map(|(_, record)| input::brief(record)).collect();
    answer.insert("path".into(), path.into());
    answer
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let subject = read(&mut arguments)?;
    arguments.finish()?;
    let aimed = match &subject {
        Subject::Aim(aim) => Some(aim.id),
        Subject::Point { .. } => None,
    };
    let (reply, answer) = channel();
    let probe = Probe {
        subject,
        call: call.clone(),
        reply,
    };
    session
        .host
        .probe
        .send(probe)
        .map_err(|error| match error {
            SendError::Full(_) => ToolError::Busy,
            SendError::Closed(_) => ToolError::Closed,
        })?;
    let found = match answer.recv_timeout(deadline.left()) {
        Ok(Ok(found)) => found,
        Ok(Err(Stop::Failed { error, .. })) => return Err(ToolError::Runtime(error)),
        Ok(Err(Stop::Refused(refusal))) => return Err(ToolError::Unreachable(refusal)),
        // A question never waits for another press.
        Ok(Err(Stop::Later(_))) | Err(RecvTimeoutError::Timeout) => {
            return Err(ToolError::TimedOut);
        }
        Err(RecvTimeoutError::Disconnected) => return Err(ToolError::Closed),
    };
    let mut answer = Map::new();
    answer.insert("observation".into(), session.observe().into());
    answer.extend(report(&found));
    if let Some(id) = aimed {
        let inside = found.path.iter().any(|record| record.id == id);
        let reaches = found.reached == Reached::Component && inside;
        answer.insert("reaches_target".into(), reaches.into());
    }
    Ok(ToolOutput::new(answer.into()))
}
