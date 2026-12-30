//! `ui_check`: what the runtime's own validation has found, and what does not
//! fit where it is shown.

mod fit;

use super::{Arguments, Deadline, header, inspect::Tree, values};
use crate::{ToolError, ToolOutput, call::Slot, session::SessionShared};
use pert_ui::inspection::{ValidationIssue, ValidationSeverity};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) const DESCRIPTION: &str = "\
Reports problems that the interface's own validation has found, such as \
overlapping or unnamed controls, and what does not fit: `cut_off` is a control \
that is partly or wholly out of view where nothing scrolls, and `text_overflows` \
a text larger than its box. `status` is `issues`, `clean`, \
`pending` when a change has not been checked yet, or `unavailable` in a \
release build, which has no validation: then only what does not fit is known. \
`advisories` also lists texts that end in an ellipsis, as `shortened_text`. \
What a component draws itself is not judged. `within` keeps \
to one part of the interface, and `status` is `gone` when that is not there any \
more. To see what a change led to, pass `observation` of \
an earlier `ui_check` as `since`: `new` lists what was not found then, and \
`resolved` what is not found any more. Neither is there while `pending` is true, \
so ask again then. `resolved_elsewhere` counts what was outside `within`.";

/// The most findings of each kind in one answer.
const FINDINGS: usize = 100;

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "advisories": {
                "type": "boolean",
                "description": "Also list advice about usability and consistency, and shortened texts."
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

/// One problem, from the runtime's validation or from [`fit`].
struct Finding {
    code: String,
    severity: ValidationSeverity,
    /// First the one that has the problem.
    components: Vec<u64>,
    message: String,
}

impl Finding {
    fn of(issue: &ValidationIssue) -> Self {
        Self {
            code: values::name(&issue.code)
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            severity: issue.severity(),
            components: issue.components.clone(),
            message: issue.message.clone(),
        }
    }
    fn is_error(&self) -> bool {
        self.severity == ValidationSeverity::Error
    }
}

/// What one check found in the whole interface.
pub(crate) struct Checked {
    pub(crate) id: u64,
    pending: bool,
    issues: Vec<Finding>,
    /// What each component with an issue was in, from the inside out.
    around: BTreeMap<u64, Vec<u64>>,
}

impl Checked {
    /// Whether an issue was about `outer` or something inside it.
    fn concerns(&self, issue: &Finding, outer: u64) -> bool {
        issue.components.iter().any(|id| {
            let around = self.around.get(id);
            *id == outer || around.is_some_and(|around| around.contains(&outer))
        })
    }
}

/// What tells one problem from another. Messages also tell sizes, which can
/// change while the problem stays.
fn problem(issue: &Finding) -> (&str, &[u64]) {
    (&issue.code, &issue.components)
}

fn problems(issues: &[Finding]) -> BTreeSet<(&str, &[u64])> {
    issues.iter().map(problem).collect()
}

fn listed<'a>(issues: impl Iterator<Item = &'a Finding>) -> Value {
    let issues = issues.take(FINDINGS).map(|issue| {
        json!({
            "code": issue.code,
            "message": values::text(&issue.message),
            "components": issue.components,
        })
    });
    issues.collect::<Vec<_>>().into()
}

pub(super) fn run(
    session: &Arc<SessionShared>,
    mut arguments: Arguments,
    deadline: Deadline,
    call: &Slot,
) -> Result<ToolOutput, ToolError> {
    let advisories = arguments.flag("advisories")?;
    let within = arguments.number("within")?;
    let since = arguments.observation("since")?;
    arguments.finish()?;
    let earlier = match since {
        None => None,
        Some(since) => {
            let earlier = session.kept_check(since);
            let earlier = earlier.ok_or(ToolError::ExpiredObservation)?;
            if earlier.pending {
                return Err(ToolError::IncompleteObservation);
            }
            Some(earlier)
        }
    };
    // What was found, and what was where at that moment.
    let reply = deadline.reply(&session.host.inspection.snapshot()?)?;
    let mut answer = header(session, &reply);
    let report = &reply.value.validation;
    let tree = Tree::new(&reply.value.components);
    let mut issues: Vec<_> = report.issues.iter().map(Finding::of).collect();
    issues.extend(fit::findings(&reply.value.components, &tree));
    let concerned = issues.iter().flat_map(|issue| &issue.components);
    let around = concerned.map(|id| (*id, tree.around(*id).collect()));
    let now = Checked {
        id: answer["observation"].as_u64().unwrap_or_default(),
        pending: report.pending,
        around: around.collect(),
        issues,
    };
    let concerns = |issue: &&Finding| within.is_none_or(|outer| now.concerns(issue, outer));
    let wanted = |issue: &&Finding| advisories || issue.is_error();
    let errors = || {
        now.issues
            .iter()
            .filter(|issue| issue.is_error())
            .filter(concerns)
    };
    let advice = || {
        now.issues
            .iter()
            .filter(|issue| !issue.is_error())
            .filter(concerns)
    };
    let gone = within.is_some_and(|outer| tree.get(outer).is_none());
    let status = if gone {
        "gone"
    } else if errors().next().is_some() {
        "issues"
    } else if !report.enabled {
        "unavailable"
    } else if report.pending {
        "pending"
    } else {
        "clean"
    };
    answer.insert("status".into(), status.into());
    answer.insert("pending".into(), report.pending.into());
    answer.insert("error_count".into(), errors().count().into());
    answer.insert("advisory_count".into(), advice().count().into());
    answer.insert("errors".into(), listed(errors()));
    if advisories {
        answer.insert("advisories".into(), listed(advice()));
    }
    if let Some(earlier) = earlier.filter(|_| !report.pending) {
        let (then, found) = (problems(&earlier.issues), problems(&now.issues));
        let new = now.issues.iter().filter(wanted).filter(concerns);
        let new: Vec<_> = new
            .filter(|issue| !then.contains(&problem(issue)))
            .collect();
        let resolved = earlier.issues.iter().filter(wanted);
        let mut resolved: Vec<_> = resolved
            .filter(|issue| !found.contains(&problem(issue)))
            .collect();
        if let Some(outer) = within {
            let all = resolved.len();
            // Where it was then, since what is gone is nowhere now.
            resolved.retain(|issue| earlier.concerns(issue, outer) || now.concerns(issue, outer));
            let elsewhere = all - resolved.len();
            answer.insert("resolved_elsewhere".into(), elsewhere.into());
        }
        for (name, issues) in [("new", new), ("resolved", resolved)] {
            answer.insert(format!("{name}_count"), issues.len().into());
            answer.insert(name.into(), listed(issues.into_iter()));
        }
    }
    if let Some(error) = &report.logging_error {
        answer.insert("logging_error".into(), values::text(error));
    }
    session.keep_check(now, call);
    Ok(ToolOutput::new(answer.into()))
}
