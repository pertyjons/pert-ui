//! `ui_info`: the application, its windows and what the session may do.

use super::{Arguments, Deadline, header, values};
use crate::{ToolError, ToolOutput, session::SessionShared};
use pert_ui::inspection::{InspectionQuery, InspectionSnapshot};
use serde_json::{Value, json};

pub(super) const DESCRIPTION: &str = "\
Reports the application, how it is presented, its windows, the state it \
exposes, and which tools and grants this session has. Call it first.";

pub(super) fn schema() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

pub(super) fn run(
    session: &SessionShared,
    arguments: Arguments,
    deadline: Deadline,
) -> Result<ToolOutput, ToolError> {
    arguments.finish()?;
    let host = &session.host;
    let query = InspectionQuery::new().windows().application();
    let reply = deadline.reply(&host.inspection.query(query)?)?;
    let mut answer = header(session.observe(), &reply);
    let windows = reply.value.windows.unwrap_or_default();
    let windows: Vec<_> = windows
        .iter()
        .map(|window| {
            let viewport = window.viewport;
            let mut told = json!({
                "id": window.id,
                "main": window.id == host.primary_window,
                "width": values::single(viewport.width()),
                "height": values::single(viewport.height()),
                "scale": values::number(viewport.scale()),
                "visible": window.presentable,
                "focused": window.focused,
            });
            if let Some(title) = &window.title {
                told["title"] = values::text(title);
            }
            told
        })
        .collect();
    let tools: Vec<_> = session.tools().map(|tool| tool.name().to_owned()).collect();
    answer.insert("application".into(), values::text(&host.name));
    answer.insert("host".into(), host.kind.name().into());
    answer.insert("runtime_ms".into(), values::milliseconds(reply.value.at));
    answer.insert(
        "versions".into(),
        json!({
            "pert_ui_mcp": env!("CARGO_PKG_VERSION"),
            "inspection_schema": InspectionSnapshot::SCHEMA_VERSION,
        }),
    );
    answer.insert("tools".into(), tools.into());
    answer.insert(
        "grants".into(),
        json!({
            "inspect": true,
            "images": session.grants.allows_images(),
            "input": session.grants.allows_input(),
        }),
    );
    answer.insert("windows".into(), windows.into());
    if let Some(paused) = host.control.is_paused() {
        answer.insert("clock_paused".into(), paused.into());
    }
    let state = reply.value.application.unwrap_or_default();
    if !state.is_empty() {
        answer.insert("state".into(), values::properties(&state));
    }
    Ok(ToolOutput::new(answer.into()))
}
