//! `ui_check`: what the runtime's own validation has found.

use super::{Arguments, Deadline, header, values};
use crate::{ToolError, ToolOutput, session::SessionShared};
use pert_ui::inspection::ValidationIssue;
use serde_json::{Value, json};

pub(super) const DESCRIPTION: &str = "\
Reports problems that the interface's own validation has found, such as \
overlapping, clipped or unnamed controls. `status` is `issues`, `clean`, \
`pending` when a change has not been checked yet, or `unavailable` in a \
release build, which has no validation: then nothing is known.";

/// The most findings of each kind in one answer.
const FINDINGS: usize = 100;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "advisories": {
                "type": "boolean",
                "description": "Also list advice about usability and consistency."
            }
        },
        "additionalProperties": false
    })
}

fn findings<'a>(issues: impl Iterator<Item = &'a ValidationIssue>) -> Value {
    let issues = issues.take(FINDINGS).map(|issue| {
        json!({
            "code": values::name(&issue.code),
            "message": values::text(&issue.message),
            "components": issue.components,
        })
    });
    issues.collect::<Vec<_>>().into()
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    deadline: Deadline,
) -> Result<ToolOutput, ToolError> {
    let advisories = arguments.flag("advisories")?;
    arguments.finish()?;
    let reply = deadline.reply(&session.host.inspection.validation()?)?;
    let mut answer = header(session, &reply);
    let report = reply.value;
    let status = if !report.enabled {
        "unavailable"
    } else if report.has_errors() {
        "issues"
    } else if report.pending {
        "pending"
    } else {
        "clean"
    };
    answer.insert("status".into(), status.into());
    answer.insert("pending".into(), report.pending.into());
    answer.insert("error_count".into(), report.errors().count().into());
    answer.insert("advisory_count".into(), report.advisories().count().into());
    answer.insert("errors".into(), findings(report.errors()));
    if advisories {
        answer.insert("advisories".into(), findings(report.advisories()));
    }
    if let Some(error) = &report.logging_error {
        answer.insert("logging_error".into(), values::text(error));
    }
    Ok(ToolOutput::new(answer.into()))
}
