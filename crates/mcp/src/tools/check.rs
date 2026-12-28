//! `ui_check`: what the runtime's own validation has found.

use super::{Arguments, Deadline, header, values};
use crate::{ToolError, ToolOutput, session::SessionShared};
use pert_ui::inspection::{Depth, InspectionQuery, Selector, ValidationIssue, ValidationSeverity};
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::Arc};

pub(super) const DESCRIPTION: &str = "\
Reports problems that the interface's own validation has found, such as \
overlapping, clipped or unnamed controls. `status` is `issues`, `clean`, \
`pending` when a change has not been checked yet, or `unavailable` in a \
release build, which has no validation: then nothing is known. `within` keeps \
to one part of the interface. To see what a change led to, pass `observation` of \
an earlier `ui_check` as `since`: `new` lists what was not found then, and \
`resolved` what is not found any more.";

/// The most findings of each kind in one answer.
const FINDINGS: usize = 100;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "advisories": {
                "type": "boolean",
                "description": "Also list advice about usability and consistency."
            },
            "within": {
                "type": "integer",
                "minimum": 0,
                "description": "Only problems of the component with this id and what is inside it."
            },
            "since": {
                "type": "integer",
                "minimum": 1,
                "description": "`observation` of an earlier `ui_check` to compare with."
            }
        },
        "additionalProperties": false
    })
}

/// What one check found in the whole interface.
pub(crate) struct Checked {
    pub(crate) id: u64,
    pending: bool,
    issues: Vec<ValidationIssue>,
}

/// Whether two findings are of the same problem. Messages also tell sizes,
/// which can change while the problem stays.
fn same(one: &ValidationIssue, other: &ValidationIssue) -> bool {
    one.code == other.code && one.components == other.components
}

/// The component `id` and everything inside it.
fn part(session: &SessionShared, id: u64, deadline: Deadline) -> Result<BTreeSet<u64>, ToolError> {
    let query = InspectionQuery::components(Selector::id(id)).depth(Depth::Subtree);
    let reply = deadline.reply(&session.host.inspection.query(query)?)?;
    let part = reply.value.components.iter().map(|record| record.id);
    Ok(part.collect())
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
    let within = arguments.number("within")?;
    let since = arguments.number("since")?;
    arguments.finish()?;
    let earlier = match since {
        None => None,
        Some(since) => {
            let earlier = session
                .kept_check(since)
                .ok_or(ToolError::ExpiredObservation)?;
            if earlier.pending {
                return Err(ToolError::IncompleteObservation);
            }
            Some(earlier)
        }
    };
    let part = within.map(|id| part(session, id, deadline)).transpose()?;
    let concerns = |issue: &&ValidationIssue| {
        let mut components = issue.components.iter();
        part.as_ref()
            .is_none_or(|part| components.any(|id| part.contains(id)))
    };
    let wanted =
        |issue: &&ValidationIssue| advisories || issue.severity() == ValidationSeverity::Error;
    let reply = deadline.reply(&session.host.inspection.validation()?)?;
    let mut answer = header(session, &reply);
    let report = reply.value;
    let status = if !report.enabled {
        "unavailable"
    } else if report.errors().any(|issue| concerns(&issue)) {
        "issues"
    } else if report.pending {
        "pending"
    } else {
        "clean"
    };
    answer.insert("status".into(), status.into());
    answer.insert("pending".into(), report.pending.into());
    answer.insert(
        "error_count".into(),
        report.errors().filter(concerns).count().into(),
    );
    let advice = report.advisories().filter(concerns).count();
    answer.insert("advisory_count".into(), advice.into());
    answer.insert("errors".into(), findings(report.errors().filter(concerns)));
    if advisories {
        let advice = report.advisories().filter(concerns);
        answer.insert("advisories".into(), findings(advice));
    }
    if let Some(earlier) = &earlier {
        let missing = |issue: &ValidationIssue, from: &[ValidationIssue]| {
            !from.iter().any(|other| same(issue, other))
        };
        let new = report.issues.iter().filter(wanted).filter(concerns);
        let new = new.filter(|issue| missing(issue, &earlier.issues));
        answer.insert("new".into(), findings(new));
        let resolved = earlier.issues.iter().filter(wanted);
        let mut resolved: Vec<_> = resolved
            .filter(|issue| missing(issue, &report.issues))
            .collect();
        let all = resolved.len();
        // Components that are gone are in no part any more.
        resolved.retain(concerns);
        if resolved.len() < all {
            let elsewhere = all - resolved.len();
            answer.insert("resolved_elsewhere".into(), elsewhere.into());
        }
        answer.insert("resolved".into(), findings(resolved.into_iter()));
    }
    if let Some(error) = &report.logging_error {
        answer.insert("logging_error".into(), values::text(error));
    }
    session.keep_check(Arc::new(Checked {
        id: answer["observation"].as_u64().unwrap_or_default(),
        pending: report.pending,
        issues: report.issues,
    }));
    Ok(ToolOutput::new(answer.into()))
}
