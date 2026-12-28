//! The tools, and what they have in common.

mod arguments;
mod capture;
mod check;
mod info;
mod input;
mod inspect;
mod values;

use crate::{
    ToolDescription, ToolError, ToolGrants, ToolOutput, call::Slot, session::SessionShared,
};
use arguments::Arguments;
pub(crate) use inspect::Observation;
use pert_ui::inspection::{InspectionReply, Pending};
use serde_json::{Map, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// When a call gives up.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Deadline {
    started: Instant,
    timeout: Duration,
}

impl Deadline {
    pub(crate) fn after(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
        }
    }

    fn left(self) -> Duration {
        self.timeout.saturating_sub(self.started.elapsed())
    }

    /// Waits for a reply for as long as the call has left.
    fn reply<T>(self, pending: &Pending<T>) -> Result<InspectionReply<T>, ToolError> {
        Ok(pending.wait_timeout(self.left())?)
    }
}

/// Every tool. A new one also states its grant, schema and code below.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Tool {
    Info,
    Inspect,
    Capture,
    Check,
    Input,
}

const TOOLS: [Tool; 5] = [
    Tool::Info,
    Tool::Inspect,
    Tool::Capture,
    Tool::Check,
    Tool::Input,
];

/// The tools that a session with `grants` may use.
pub(crate) fn granted(grants: ToolGrants) -> impl Iterator<Item = Tool> {
    TOOLS
        .into_iter()
        .filter(move |tool| grants.includes(tool.grant()))
}

impl Tool {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Info => "ui_info",
            Self::Inspect => "ui_inspect",
            Self::Capture => "ui_capture",
            Self::Check => "ui_check",
            Self::Input => "ui_input",
        }
    }

    const fn grant(self) -> ToolGrants {
        match self {
            Self::Info | Self::Inspect | Self::Check => ToolGrants::new(),
            Self::Capture => ToolGrants::new().images(true),
            Self::Input => ToolGrants::new().input(true),
        }
    }

    pub(crate) fn description(self) -> ToolDescription {
        let (description, input_schema) = match self {
            Self::Info => (info::DESCRIPTION, info::schema()),
            Self::Inspect => (inspect::DESCRIPTION, inspect::schema()),
            Self::Capture => (capture::DESCRIPTION, capture::schema()),
            Self::Check => (check::DESCRIPTION, check::schema()),
            Self::Input => (input::DESCRIPTION, input::schema()),
        };
        ToolDescription {
            name: self.name(),
            description,
            input_schema,
            read_only: self != Self::Input,
        }
    }

    /// Runs the tool on a thread that may wait for the interface. `call` tells
    /// when nobody waits for the answer.
    pub(crate) fn run(
        self,
        session: &SessionShared,
        arguments: Value,
        deadline: Deadline,
        call: &Arc<Slot>,
    ) -> Result<ToolOutput, ToolError> {
        let arguments = Arguments::new(arguments)?;
        match self {
            Self::Info => info::run(session, arguments, deadline),
            Self::Inspect => inspect::run(session, arguments, deadline),
            Self::Capture => capture::run(session, arguments, deadline),
            Self::Check => check::run(session, arguments, deadline),
            Self::Input => input::run(session, arguments, deadline, call),
        }
    }
}

/// An answer's first fields: the number of the observation, and the error of
/// the flush that answered, which leaves the values valid.
fn header<T>(session: &SessionShared, reply: &InspectionReply<T>) -> Map<String, Value> {
    let mut header = Map::new();
    header.insert("observation".into(), session.observe().into());
    if let Some(error) = &reply.flush_error {
        header.insert("flush_error".into(), values::text(&error.to_string()));
    }
    header
}
