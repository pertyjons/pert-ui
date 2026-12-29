//! `ui_clock`: the clock of an application without windows.

use super::{Arguments, Deadline, values};
use crate::{
    ToolError, ToolOutput,
    call::Slot,
    headless::{Obeyed, Order},
    session::SessionShared,
    ticket::{GivenUp, Ticket},
};
use serde_json::{Map, Value, json};
use std::{
    sync::{Arc, mpsc::RecvTimeoutError},
    time::Duration,
};

pub(super) const DESCRIPTION: &str = "\
Stops the application's clock or moves it on, to look at what depends on time: \
tooltips, animations, timers, double clicks. With `paused: true` nothing \
happens by itself any more, while input and other tools still work. \
`advance_ms` lets that much time pass at once, with everything that is due on \
the way; `complete` is false when that took too long, and you can go on from there. \
Without arguments it only tells the time. Work in other threads, such \
as loading, does not follow this clock. It runs again with `paused: false`, \
and when every session that stopped it has closed.";

/// The most to advance at once, in milliseconds.
const ADVANCE: u64 = 600_000;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "paused": {
                "type": "boolean",
                "description": "Whether the clock stands still afterwards. As before when missing."
            },
            "advance_ms": {
                "type": "integer",
                "minimum": 0,
                "maximum": ADVANCE,
                "description": "How far to move the clock on."
            }
        },
        "additionalProperties": false
    })
}

/// Has the application's loop carry out `order`.
pub(super) fn order(
    session: &Arc<SessionShared>,
    order: Order,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<Obeyed, ToolError> {
    let ticket = Ticket::new(session, call, deadline);
    let answer = session.host.control.order(order, ticket.clone())?;
    match answer.recv_timeout(deadline.left()) {
        Ok(obeyed) => Ok(obeyed?),
        Err(RecvTimeoutError::Timeout) => match ticket.give_up() {
            GivenUp::Withdrawn => Err(ToolError::TimedOut),
            GivenUp::Running => Err(ToolError::OutcomeUnknown { completed: 0 }),
            GivenUp::Finished => Ok(answer.recv().map_err(|_| ToolError::Closed)??),
        },
        // It was dropped, since it came too late or since the loop has ended.
        Err(RecvTimeoutError::Disconnected) if ticket.is_late() => Err(ToolError::TimedOut),
        Err(RecvTimeoutError::Disconnected) => Err(ToolError::Closed),
    }
}

pub(super) fn run(
    session: &Arc<SessionShared>,
    mut arguments: Arguments,
    deadline: Deadline,
    call: &Arc<Slot>,
) -> Result<ToolOutput, ToolError> {
    let paused = arguments.choice("paused")?;
    let advance = arguments.number("advance_ms")?.unwrap_or(0);
    arguments.finish()?;
    if advance > ADVANCE {
        let message = format!("`advance_ms` must be at most {ADVANCE}");
        return Err(ToolError::InvalidArguments(message));
    }
    let advance = Duration::from_millis(advance);
    let clock = Order::Clock {
        paused,
        advance,
        effort: deadline.left() / 2,
    };
    let obeyed = order(session, clock, deadline, call)?;
    let mut answer = Map::new();
    answer.insert("observation".into(), session.observe().into());
    answer.insert("runtime_ms".into(), values::milliseconds(obeyed.now));
    answer.insert("paused".into(), obeyed.paused.into());
    if !advance.is_zero() {
        let advanced = values::milliseconds(obeyed.advanced);
        answer.insert("advanced_ms".into(), advanced);
        // So much was due on the way that it took too long.
        answer.insert("complete".into(), obeyed.complete.into());
    }
    Ok(ToolOutput::new(answer.into()))
}
