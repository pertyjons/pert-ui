//! `ui_inspect`: the components that match a description, page by page.

mod describe;
mod filter;

use super::{
    Arguments, Deadline, header, invalid,
    schema::{flag, properties, text, whole},
    values,
};
use crate::{ToolError, ToolOutput, call::Slot, session::SessionShared};
use describe::{Sections, describe};
pub(super) use describe::{closed, state, summary};
pub(super) use filter::{Filter, filters};
use pert_ui::inspection::{ComponentInspection, Detail, InspectionReply};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, sync::Arc, time::Duration};

pub(super) const DESCRIPTION: &str = "\
Finds components of the interface and reports their id, key, role, name, value \
and state. A component must match every filter given. Without filters it \
lists everything that has a role and is shown, so filter by `role`, `name` \
or `within` in a large interface. A tab, a menu row or a button in a tool-window \
bar is often an item of one component that draws them all: `name_contains` finds \
that component and reports its `matching_items`, and `ui_input` takes the id \
with an `item`, their index, or an `item_name`. An id belongs to one mounted component: when \
that is replaced, the id finds nothing. `placement` says whether a component is \
in view, partly clipped or out of view, not whether something covers it. A \
meter or another live reading can stand still while it is out of view. One \
component with `items` or `properties` can take a page of its own. When \
`next_cursor` is present there are more matches; pass it as `cursor` to get the \
next page of the same observation. After a change, pass `observation` to \
`ui_diff` to see what became different.";

const PAGE: usize = 50;
const LARGEST_PAGE: usize = 200;
/// The most components kept for later pages, and the most bytes of them.
const MATCHES: usize = 5000;
const KEPT_BYTES: usize = 8_000_000;
/// A page ends early when its text grows beyond this.
/// Some clients do not show an answer of twice this size to their model.
const PAGE_BYTES: usize = 24_000;

pub(super) fn schema() -> Value {
    let mut fields = filters();
    fields.append(&mut pages());
    fields.append(&mut properties([
        (
            "geometry",
            flag("Report bounds and visible bounds in logical window pixels."),
        ),
        (
            "items",
            flag("Report the rows of lists, menus and tab bars."),
        ),
        (
            "properties",
            flag("Report the component's own diagnostic properties."),
        ),
        (
            "paths",
            flag(
                "Report the key path from the root. It is long; `id` is enough for the other \
                 tools, and `parent` says what a component is in.",
            ),
        ),
    ]));
    json!({ "type": "object", "properties": fields, "additionalProperties": false })
}

/// The arguments that [`read_limit`] and [`later_page`] read.
pub(super) fn pages() -> Map<String, Value> {
    properties([
        (
            "limit",
            whole(
                1,
                LARGEST_PAGE,
                &format!("The most components in one answer, {PAGE} when missing."),
            ),
        ),
        (
            "cursor",
            text("`next_cursor` of an earlier answer. Only `limit` goes with it."),
        ),
    ])
}

/// One component as an answer reported it.
#[derive(Clone, Debug)]
pub(super) struct Seen {
    pub(super) id: u64,
    /// The ids of what it is in, from the inside out.
    pub(super) around: Vec<u64>,
    /// A number for where it is, whichever component is there. Two can share it.
    pub(super) place: u64,
    pub(super) value: Value,
    /// Fields that may be reported in part, with a number for the whole.
    pub(super) cut: Vec<(&'static str, u64)>,
}

/// What an answer looked for and reported, so that it can be looked at again.
pub(super) struct Seeing {
    pub(super) filter: Filter,
    sections: Sections,
}

impl Seeing {
    pub(super) fn see(&self, record: &ComponentInspection, tree: &Tree<'_>) -> Seen {
        let items = self.filter.items(record);
        Seen {
            id: record.id,
            around: tree.around(record.id).collect(),
            place: place(record, tree),
            cut: self.sections.cut(record, items.as_ref()),
            value: describe(record, &self.sections, items),
        }
    }
}

/// An answer that is kept, for later pages of it and to compare with.
pub(crate) struct Observation {
    pub(crate) id: u64,
    pub(super) header: Map<String, Value>,
    pub(super) seeing: Arc<Seeing>,
    pub(super) seen: Vec<Seen>,
    /// Whether every matching component is in `seen`.
    pub(super) complete: bool,
    /// What `ui_diff` answered; `ui_inspect` answers with `seen`.
    pub(super) changes: Option<Vec<Value>>,
}

impl Observation {
    pub(super) fn page(&self, start: usize, limit: usize) -> ToolOutput {
        let (list, count) = match &self.changes {
            Some(changes) => ("changes", changes.len()),
            None => ("components", self.seen.len()),
        };
        let mut bytes = 0;
        let rest = (start..count).filter_map(|index| match &self.changes {
            Some(changes) => changes.get(index),
            None => self.seen.get(index).map(|seen| &seen.value),
        });
        let page = rest.take(limit).take_while(|record| {
            let first = bytes == 0;
            bytes += record.to_string().len();
            first || bytes <= PAGE_BYTES
        });
        let page: Vec<_> = page.cloned().collect();
        let end = start.saturating_add(page.len());
        let mut answer = self.header.clone();
        answer.insert("start".into(), start.into());
        answer.insert(list.into(), page.into());
        if end < count {
            answer.insert("next_cursor".into(), format!("{}-{end}", self.id).into());
        }
        ToolOutput::new(answer.into())
    }
}

/// See [`Seen::place`]. A part without a path has the place of what it is in, and
/// its key there.
fn place(record: &ComponentInspection, tree: &Tree<'_>) -> u64 {
    let at = match &record.path {
        Some(path) => Ok(path),
        None => {
            let parent = record.parent.and_then(|id| tree.get(id));
            Err((parent.map(|parent| place(parent, tree)), &record.key))
        }
    };
    let role = record.details.semantics.as_ref().map(|s| s.role);
    values::digest(&(record.window, at, &record.exposed_part, role))
}

/// Finds components of a whole interface by their ids.
pub(super) struct Tree<'a>(BTreeMap<u64, &'a ComponentInspection>);

impl<'a> Tree<'a> {
    pub(super) fn new(all: &'a [ComponentInspection]) -> Self {
        Self(all.iter().map(|record| (record.id, record)).collect())
    }

    pub(super) fn get(&self, id: u64) -> Option<&'a ComponentInspection> {
        self.0.get(&id).copied()
    }

    /// The numbers of what `id` is in, from the inside out.
    pub(super) fn around(&self, id: u64) -> impl Iterator<Item = u64> {
        let parent = |id: u64| self.get(id)?.parent;
        std::iter::successors(parent(id), move |id| parent(*id))
    }

    pub(super) fn is_inside(&self, id: u64, outer: u64) -> bool {
        self.around(id).any(|id| id == outer)
    }
}

/// The components that match `filter` with their semantics, when they were read,
/// and whatever went wrong in that flush.
pub(super) fn read(
    session: &SessionShared,
    filter: &Filter,
    deadline: Deadline,
) -> Result<InspectionReply<(Duration, Vec<ComponentInspection>)>, ToolError> {
    let inspection = &session.host.inspection;
    let (mut value, flush_error) = match filter.query() {
        Some(query) => {
            let reply = deadline.reply(&inspection.query(query.detail(Detail::Semantics))?)?;
            ((reply.value.at, reply.value.components), reply.flush_error)
        }
        None => {
            let reply = deadline.reply(&inspection.snapshot()?)?;
            ((reply.value.at, reply.value.components), reply.flush_error)
        }
    };
    value.1.retain(|record| filter.matches(record));
    Ok(InspectionReply { value, flush_error })
}

/// Reads `next_cursor` again: the observation and where to go on.
fn parse_cursor(cursor: &str) -> Option<(u64, usize)> {
    let (id, start) = cursor.split_once('-')?;
    Some((id.parse().ok()?, start.parse().ok()?))
}

pub(super) fn read_limit(arguments: &mut Arguments) -> Result<usize, ToolError> {
    match arguments.number("limit")?.map(usize::try_from) {
        None => Ok(PAGE),
        Some(Ok(limit @ 1..=LARGEST_PAGE)) => Ok(limit),
        Some(_) => Err(invalid(format!("`limit` must be from 1 to {LARGEST_PAGE}"))),
    }
}

/// The page that `cursor` asks for, if it is given. `changes` is whether the
/// tool answers with changes.
pub(super) fn later_page(
    session: &SessionShared,
    arguments: &mut Arguments,
    limit: usize,
    changes: bool,
) -> Result<Option<ToolOutput>, ToolError> {
    let Some(cursor) = arguments.text("cursor")? else {
        return Ok(None);
    };
    if !arguments.is_empty() {
        return Err(invalid("only `limit` goes with `cursor`"));
    }
    let (id, start) = parse_cursor(&cursor).ok_or_else(|| invalid("`cursor` is not a cursor"))?;
    let observation = session.kept(id).ok_or(ToolError::ExpiredCursor)?;
    if observation.changes.is_some() != changes {
        return Err(invalid("`cursor` is from another tool"));
    }
    Ok(Some(observation.page(start, limit)))
}

/// What to keep of the components that were found: as many as there is room for.
pub(super) fn see(seeing: &Seeing, found: &[&ComponentInspection], tree: &Tree<'_>) -> Vec<Seen> {
    let mut bytes = 0;
    let found = found.iter().take(MATCHES);
    let seen = found.map(|record| seeing.see(record, tree));
    let kept = seen.take_while(|seen| {
        bytes += seen.value.to_string().len() + size_of_val(seen.around.as_slice());
        bytes <= KEPT_BYTES
    });
    kept.collect()
}

pub(super) fn run(
    session: &Arc<SessionShared>,
    mut arguments: Arguments,
    deadline: Deadline,
    call: &Slot,
) -> Result<ToolOutput, ToolError> {
    let limit = read_limit(&mut arguments)?;
    if let Some(page) = later_page(session, &mut arguments, limit, false)? {
        return Ok(page);
    }
    let seeing = Seeing {
        filter: Filter::read(&mut arguments)?,
        sections: Sections {
            geometry: arguments.flag("geometry")?,
            items: arguments.flag("items")?,
            properties: arguments.flag("properties")?,
            paths: arguments.flag("paths")?,
        },
    };
    arguments.finish()?;

    // Everything, since a comparison also asks what each component was in.
    let reply = deadline.reply(&session.host.inspection.snapshot()?)?;
    let id = session.observe();
    let mut header = header(id, &reply);
    let tree = Tree::new(&reply.value.components);
    let found = seeing.filter.pick(&reply.value.components, &tree);
    let (seen, matched) = (see(&seeing, &found, &tree), found.len());
    header.insert("runtime_ms".into(), values::milliseconds(reply.value.at));
    header.insert("matched".into(), matched.into());
    let complete = seen.len() == matched;
    if !complete {
        // Later pages end here; a narrower question finds the rest.
        header.insert("truncated_at".into(), seen.len().into());
    }
    let observation = Observation {
        id,
        header,
        seeing: Arc::new(seeing),
        seen,
        complete,
        changes: None,
    };
    let page = observation.page(0, limit);
    session.keep(observation, call);
    Ok(page)
}

#[cfg(test)]
mod tests;
