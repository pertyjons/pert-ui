//! The tools, and what they have in common.

mod arguments;
mod capture;
mod check;
mod clock;
mod diff;
mod hit_test;
mod info;
mod input;
mod inspect;
mod resize;
mod schema;
mod values;
mod wait;

use crate::{
    HostKind, ToolDescription, ToolError, ToolGrants, ToolOutput, call::Slot,
    session::SessionShared,
};
use arguments::invalid;
pub(crate) use arguments::{Arguments, missing, no_such_argument};
pub(crate) use check::Checked;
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

    pub(crate) fn left(self) -> Duration {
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
    Diff,
    Capture,
    Check,
    HitTest,
    Wait,
    Input,
    Clock,
    Resize,
}

const TOOLS: [Tool; 10] = [
    Tool::Info,
    Tool::Inspect,
    Tool::Diff,
    Tool::Capture,
    Tool::Check,
    Tool::HitTest,
    Tool::Wait,
    Tool::Input,
    Tool::Clock,
    Tool::Resize,
];

/// The tools that a session with `grants` may use in an application of `kind`.
pub(crate) fn granted(grants: ToolGrants, kind: HostKind) -> impl Iterator<Item = Tool> {
    TOOLS.into_iter().filter(move |tool| {
        let present = kind == HostKind::Headless || !matches!(tool, Tool::Clock | Tool::Resize);
        present && grants.includes(tool.grant())
    })
}

impl Tool {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Info => "ui_info",
            Self::Inspect => "ui_inspect",
            Self::Diff => "ui_diff",
            Self::Capture => "ui_capture",
            Self::Check => "ui_check",
            Self::HitTest => "ui_hit_test",
            Self::Wait => "ui_wait",
            Self::Input => "ui_input",
            Self::Clock => "ui_clock",
            Self::Resize => "ui_resize",
        }
    }

    const fn grant(self) -> ToolGrants {
        match self {
            Self::Info | Self::Inspect | Self::Diff | Self::Check | Self::HitTest | Self::Wait => {
                ToolGrants::new()
            }
            Self::Capture => ToolGrants::new().images(true),
            Self::Input | Self::Clock | Self::Resize => ToolGrants::new().input(true),
        }
    }

    pub(crate) fn description(self) -> ToolDescription {
        let (description, input_schema) = match self {
            Self::Info => (info::DESCRIPTION, info::schema()),
            Self::Inspect => (inspect::DESCRIPTION, inspect::schema()),
            Self::Diff => (diff::DESCRIPTION, diff::schema()),
            Self::Capture => (capture::DESCRIPTION, capture::schema()),
            Self::Check => (check::DESCRIPTION, check::schema()),
            Self::HitTest => (hit_test::DESCRIPTION, hit_test::schema()),
            Self::Wait => (wait::DESCRIPTION, wait::schema()),
            Self::Input => (input::DESCRIPTION, input::schema()),
            Self::Clock => (clock::DESCRIPTION, clock::schema()),
            Self::Resize => (resize::DESCRIPTION, resize::schema()),
        };
        ToolDescription {
            name: self.name().into(),
            description: description.into(),
            input_schema,
            read_only: !self.grant().allows_input(),
            open_world: Some(false),
        }
    }

    /// Runs the tool on a thread that may wait for the interface. `call` tells
    /// when nobody waits for the answer.
    pub(crate) fn run(
        self,
        session: &Arc<SessionShared>,
        arguments: Value,
        deadline: Deadline,
        call: &Arc<Slot>,
    ) -> Result<ToolOutput, ToolError> {
        let arguments = Arguments::new(arguments)?;
        match self {
            Self::Info => info::run(session, arguments, deadline),
            Self::Inspect => inspect::run(session, arguments, deadline, call),
            Self::Diff => diff::run(session, arguments, deadline, call),
            Self::Capture => capture::run(session, arguments, deadline, call),
            Self::Check => check::run(session, arguments, deadline, call),
            Self::HitTest => hit_test::run(session, arguments, deadline, call),
            Self::Wait => wait::run(session, arguments, call),
            Self::Input => input::run(session, arguments, deadline, call),
            Self::Clock => clock::run(session, arguments, deadline, call),
            Self::Resize => resize::run(session, arguments, deadline, call),
        }
    }
}

/// An answer's first fields: the number of the `observation`, and the error of
/// the flush that answered, which leaves the values valid.
fn header<T>(observation: u64, reply: &InspectionReply<T>) -> Map<String, Value> {
    let mut header = Map::new();
    header.insert("observation".into(), observation.into());
    if let Some(error) = &reply.flush_error {
        header.insert("flush_error".into(), values::text(&error.to_string()));
    }
    header
}
