//! `ui_inspect`: the components that match a description, page by page.

use super::{Arguments, Deadline, arguments::exclusive, header, values};
use crate::{ToolError, ToolOutput, session::SessionShared};
use pert_ui::inspection::{
    ComponentInspection, Depth, Detail, InspectionQuery, InspectionReply, Selector, SemanticRole,
    SemanticValue,
};
use serde_json::{Map, Value, json};
use std::{sync::Arc, time::Duration};

pub(super) const DESCRIPTION: &str = "\
Finds components of the interface and reports their id, key path, role, name, \
value and state. A component must match every filter given. Without filters it \
lists everything that has a role and is shown, so filter by `role`, `name` \
or `within` in a large interface. An id belongs to one mounted component: when \
that is replaced, the id finds nothing. `placement` says whether a component is \
in view, partly clipped or out of view, not whether something covers it. When \
`next_cursor` is present there are more matches; pass it as `cursor` to get the \
next page of the same observation. After a change, pass `observation` to \
`ui_diff` to see what became different.";

const PAGE: usize = 50;
const LARGEST_PAGE: usize = 200;
/// The most components kept for later pages.
const MATCHES: usize = 5000;
/// A page ends early when its text grows beyond this.
const PAGE_BYTES: usize = 60_000;

const ROLES: &str = "a role such as Button, Checkbox, ComboBox, Dialog, Label, Link, ListBox, \
     Menu, NumberInput, Slider, Switch, TabList, Table, TextInput or Tree";

pub(super) fn schema() -> Value {
    let mut properties = filters();
    properties.append(&mut pages());
    let flag = |description: &str| json!({ "type": "boolean", "description": description });
    for (name, property) in [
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
    ] {
        properties.insert(name.into(), property);
    }
    json!({ "type": "object", "properties": properties, "additionalProperties": false })
}

/// The arguments that [`read_limit`] and [`later_page`] read.
pub(super) fn pages() -> Map<String, Value> {
    let pages = [
        (
            "limit",
            json!({
                "type": "integer",
                "minimum": 1,
                "maximum": LARGEST_PAGE,
                "description": format!("The most components in one answer, {PAGE} when missing.")
            }),
        ),
        (
            "cursor",
            json!({
                "type": "string",
                "description": "`next_cursor` of an earlier answer. Only `limit` goes with it."
            }),
        ),
    ];
    let pages = pages.into_iter();
    pages.map(|(name, value)| (name.into(), value)).collect()
}

/// The arguments that [`Filter::read`] reads.
pub(super) fn filters() -> Map<String, Value> {
    let id =
        |description: &str| json!({ "type": "integer", "minimum": 0, "description": description });
    let text = |description: &str| json!({ "type": "string", "description": description });
    let flag = |description: &str| json!({ "type": "boolean", "description": description });
    let filters = [
        ("id", id("One component, by its id.")),
        (
            "path",
            json!({
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "The component at this key path, from the root."
            }),
        ),
        ("key", text("Components with this key, wherever they are.")),
        ("role", text(&format!("Components with {ROLES}."))),
        ("name", text("Components with exactly this name.")),
        (
            "name_contains",
            text("Components whose name contains this text, in any case."),
        ),
        (
            "focused",
            flag("Only the component with keyboard focus in each window."),
        ),
        ("window", id("Only components in this window.")),
        ("within", id("Only components inside the one with this id.")),
        (
            "children",
            flag("With `within`: only its immediate children."),
        ),
        (
            "hidden",
            flag("Also list hidden components, and dialogs and tooltips that are not open."),
        ),
        (
            "structure",
            flag("Also list containers and parts without a role."),
        ),
    ];
    let filters = filters.into_iter();
    filters.map(|(name, value)| (name.into(), value)).collect()
}

/// One component as an answer reported it.
#[derive(Clone, Debug)]
pub(super) struct Seen {
    pub(super) id: u64,
    pub(super) value: Value,
    /// Fields that may be reported in part, with a number for the whole.
    pub(super) cut: Vec<(&'static str, u64)>,
}

/// What an answer looked for and reported, so that it can be looked at again.
pub(super) struct Seeing {
    filter: Filter,
    sections: Sections,
}

impl Seeing {
    pub(super) fn see(&self, record: &ComponentInspection) -> Seen {
        Seen {
            id: record.id,
            value: describe(record, &self.sections),
            cut: self.sections.cut(record),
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

/// Whether this is a surface that is not open. Its component stays mounted and
/// has the place of the content that opens it.
pub(super) fn closed(record: &ComponentInspection) -> bool {
    use SemanticRole::{AlertDialog, Dialog, Popover, Tooltip};
    let semantics = record.details.semantics.as_ref();
    semantics.is_some_and(|semantics| {
        matches!(semantics.role, AlertDialog | Dialog | Popover | Tooltip)
            && semantics.expanded == Some(false)
    })
}

/// Where a component is. Another one can still cover it.
fn placement(record: &ComponentInspection) -> &'static str {
    if !record.visible {
        return "hidden";
    }
    if closed(record) {
        return "closed";
    }
    let Some(bounds) = record.details.box_model.border_box else {
        return "not_laid_out";
    };
    match record.details.validation.clip {
        Some([_, _, width, height]) if width <= 0.0 || height <= 0.0 => "out_of_view",
        Some(clip) if clip != bounds => "clipped",
        _ => "in_view",
    }
}

/// Which components to find.
#[derive(Default)]
pub(super) struct Filter {
    id: Option<u64>,
    path: Option<Vec<String>>,
    key: Option<String>,
    role: Option<SemanticRole>,
    name: Option<String>,
    name_contains: Option<String>,
    focused: bool,
    window: Option<u64>,
    within: Option<u64>,
    children: bool,
    hidden: bool,
    structure: bool,
}

impl Filter {
    pub(super) fn read(arguments: &mut Arguments) -> Result<Self, ToolError> {
        let filter = Self {
            id: arguments.number("id")?,
            path: arguments.path("path")?,
            key: arguments.text("key")?,
            role: arguments.named("role", ROLES)?,
            name: arguments.text("name")?,
            name_contains: arguments
                .text("name_contains")?
                .map(|text| text.to_lowercase()),
            focused: arguments.flag("focused")?,
            window: arguments.number("window")?,
            within: arguments.number("within")?,
            children: arguments.flag("children")?,
            hidden: arguments.flag("hidden")?,
            structure: arguments.flag("structure")?,
        };
        if filter.children && filter.within.is_none() {
            let message = "`children` needs `within`".to_owned();
            return Err(ToolError::InvalidArguments(message));
        }
        let id = ("id", filter.id.is_some());
        exclusive(&[id, ("path", filter.path.is_some())])?;
        exclusive(&[id, ("within", filter.within.is_some())])?;
        Ok(filter)
    }

    /// Whether anything says which components are meant.
    pub(super) fn selects(&self) -> bool {
        self.query().is_some() || self.name.is_some() || self.name_contains.is_some()
    }

    /// The narrowest question that covers the filter, which [`Self::matches`]
    /// completes; `None` asks for everything.
    fn query(&self) -> Option<InspectionQuery> {
        let query = if let Some(id) = self.id {
            InspectionQuery::components(Selector::id(id))
        } else if let Some(within) = self.within {
            let depth = if self.children {
                Depth::Children
            } else {
                Depth::Subtree
            };
            InspectionQuery::components(Selector::id(within)).depth(depth)
        } else if let Some(path) = &self.path {
            InspectionQuery::components(Selector::path(path.iter().cloned()))
        } else if self.focused {
            InspectionQuery::components(Selector::Focused)
        } else if let Some(key) = &self.key {
            InspectionQuery::components(Selector::key(key.clone()))
        } else if let Some(role) = self.role {
            InspectionQuery::components(Selector::semantic(role, self.name.clone()))
        } else {
            let window = self.window?;
            InspectionQuery::components(Selector::Window(window))
        };
        Some(query)
    }

    pub(super) fn matches(&self, record: &ComponentInspection) -> bool {
        fn is<T: PartialEq>(wanted: &Option<T>, actual: Option<&T>) -> bool {
            wanted.is_none() || wanted.as_ref() == actual
        }
        let semantics = record.details.semantics.as_ref();
        let name = semantics.and_then(|semantics| semantics.name.as_ref());
        let named = self.name_contains.as_ref().is_none_or(|part| {
            name.is_some_and(|name| name.to_lowercase().contains(part.as_str()))
        });
        // Someone who points out a component wants it, whatever it is.
        let pointed_out =
            self.id.is_some() || self.path.is_some() || self.key.is_some() || self.focused;
        named
            && is(&self.id, Some(&record.id))
            && is(&self.path, record.path.as_ref())
            && is(&self.key, Some(&record.key))
            && is(&self.role, semantics.map(|semantics| &semantics.role))
            && is(&self.name, name)
            && is(&self.window, Some(&record.window))
            && self.within != Some(record.id)
            && (!self.focused || record.focused)
            && (self.hidden || pointed_out || (record.visible && !closed(record)))
            && (self.structure || pointed_out || semantics.is_some())
    }
}

/// What to report about each component besides the essentials.
struct Sections {
    geometry: bool,
    items: bool,
    properties: bool,
}

impl Sections {
    /// See [`Seen::cut`].
    fn cut(&self, record: &ComponentInspection) -> Vec<(&'static str, u64)> {
        let mut cut = Vec::new();
        if let Some(semantics) = &record.details.semantics {
            let value = match &semantics.value {
                Some(SemanticValue::Text(text)) if !semantics.protected => Some(text),
                _ => None,
            };
            for (name, text) in [
                ("name", semantics.name.as_ref()),
                ("description", semantics.description.as_ref()),
                ("value", value),
            ] {
                if let Some(text) = text.filter(|text| values::is_cut(text)) {
                    cut.push((name, values::digest(text)));
                }
            }
            if self.items && !semantics.items.is_empty() {
                cut.push(("items", values::digest(&semantics.items)));
            }
        }
        if self.properties && !record.details.properties.is_empty() {
            cut.push(("properties", values::digest(&record.details.properties)));
        }
        cut
    }
}

fn describe(record: &ComponentInspection, sections: &Sections) -> Value {
    let mut fields = Map::new();
    fields.insert("id".into(), record.id.into());
    if let Some(path) = &record.path {
        fields.insert("path".into(), path.clone().into());
    } else {
        fields.insert("key".into(), values::text(&record.key));
    }
    if let Some(parent) = record.parent {
        fields.insert("parent".into(), parent.into());
    }
    fields.insert("window".into(), record.window.into());
    if let Some(part) = &record.exposed_part {
        fields.insert("part".into(), values::text(part));
    }
    if let Some(semantics) = &record.details.semantics {
        fields.insert("role".into(), values::name(&semantics.role));
        for (name, value) in [
            ("name", &semantics.name),
            ("description", &semantics.description),
        ] {
            if let Some(value) = value {
                fields.insert(name.into(), values::text(value));
            }
        }
        // A protected control reports no value; this holds if one ever does.
        if let Some(value) = semantics.value.as_ref().filter(|_| !semantics.protected) {
            fields.insert("value".into(), values::semantic(value));
        }
        for (name, state) in [
            ("disabled", semantics.disabled),
            ("read_only", semantics.read_only),
            ("invalid", semantics.invalid),
            ("warning", semantics.warning),
            ("required", semantics.required),
            ("protected", semantics.protected),
        ] {
            if state {
                fields.insert(name.into(), true.into());
            }
        }
        if let Some(expanded) = semantics.expanded {
            fields.insert("expanded".into(), expanded.into());
        }
        if !semantics.actions.is_empty() {
            fields.insert("actions".into(), values::name(&semantics.actions));
        }
        if sections.items {
            values::items(&mut fields, &semantics.items);
        }
    }
    if record.focused {
        fields.insert("focused".into(), true.into());
    }
    fields.insert("placement".into(), placement(record).into());
    if sections.geometry {
        for (name, area) in [
            ("bounds", record.details.box_model.border_box),
            ("visible_bounds", record.details.validation.clip),
        ] {
            if let Some(area) = area {
                fields.insert(name.into(), values::pixels(area));
            }
        }
    }
    if sections.properties && !record.details.properties.is_empty() {
        let properties = values::properties(&record.details.properties);
        fields.insert("properties".into(), properties);
    }
    fields.into()
}

/// The essentials about one component.
pub(super) fn summary(record: &ComponentInspection) -> Value {
    let sections = Sections {
        geometry: false,
        items: false,
        properties: false,
    };
    describe(record, &sections)
}

/// The components that `filter` may match, when they were read, and whatever
/// went wrong in that flush.
pub(super) fn read(
    session: &SessionShared,
    filter: &Filter,
    detail: Detail,
    deadline: Deadline,
) -> Result<InspectionReply<(Duration, Vec<ComponentInspection>)>, ToolError> {
    let inspection = &session.host.inspection;
    match filter.query() {
        Some(query) => {
            let reply = deadline.reply(&inspection.query(query.detail(detail))?)?;
            Ok(InspectionReply {
                value: (reply.value.at, reply.value.components),
                flush_error: reply.flush_error,
            })
        }
        None => {
            let reply = deadline.reply(&inspection.snapshot()?)?;
            Ok(InspectionReply {
                value: (reply.value.at, reply.value.components),
                flush_error: reply.flush_error,
            })
        }
    }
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
        Some(_) => {
            let message = format!("`limit` must be from 1 to {LARGEST_PAGE}");
            Err(ToolError::InvalidArguments(message))
        }
    }
}

/// The page that `cursor` asks for, if it is given.
pub(super) fn later_page(
    session: &SessionShared,
    arguments: &mut Arguments,
    limit: usize,
) -> Result<Option<ToolOutput>, ToolError> {
    let Some(cursor) = arguments.text("cursor")? else {
        return Ok(None);
    };
    let (id, start) = parse_cursor(&cursor)
        .ok_or_else(|| ToolError::InvalidArguments("`cursor` is not a cursor".into()))?;
    let observation = session.kept(id).ok_or(ToolError::ExpiredCursor)?;
    Ok(Some(observation.page(start, limit)))
}

type Look = (Duration, Vec<Seen>, usize);

/// Looks at the components that `seeing` means: when, what was seen, and how
/// many there are, which can be more.
pub(super) fn look(
    session: &SessionShared,
    seeing: &Seeing,
    deadline: Deadline,
) -> Result<InspectionReply<Look>, ToolError> {
    let detail = if seeing.sections.properties {
        Detail::Full
    } else {
        Detail::Semantics
    };
    let reply = read(session, &seeing.filter, detail, deadline)?;
    let (at, components) = reply.value;
    let found: Vec<_> = components
        .iter()
        .filter(|record| seeing.filter.matches(record))
        .collect();
    let matched = found.len();
    let seen = found.into_iter().take(MATCHES);
    let seen = seen.map(|record| seeing.see(record)).collect();
    Ok(InspectionReply {
        value: (at, seen, matched),
        flush_error: reply.flush_error,
    })
}

pub(super) fn run(
    session: &SessionShared,
    mut arguments: Arguments,
    deadline: Deadline,
) -> Result<ToolOutput, ToolError> {
    let limit = read_limit(&mut arguments)?;
    if let Some(page) = later_page(session, &mut arguments, limit)? {
        arguments.finish()?;
        return Ok(page);
    }
    let seeing = Seeing {
        filter: Filter::read(&mut arguments)?,
        sections: Sections {
            geometry: arguments.flag("geometry")?,
            items: arguments.flag("items")?,
            properties: arguments.flag("properties")?,
        },
    };
    arguments.finish()?;

    let reply = look(session, &seeing, deadline)?;
    let mut header = header(session, &reply);
    let (at, seen, matched) = reply.value;
    header.insert("runtime_ms".into(), values::milliseconds(at));
    header.insert("matched".into(), matched.into());
    let complete = seen.len() == matched;
    if !complete {
        // Later pages end here; a narrower question finds the rest.
        header.insert("truncated_at".into(), MATCHES.into());
    }
    let observation = Observation {
        id: header["observation"].as_u64().unwrap_or_default(),
        header,
        seeing: Arc::new(seeing),
        seen,
        complete,
        changes: None,
    };
    let page = observation.page(0, limit);
    session.keep(Arc::new(observation));
    Ok(page)
}

#[cfg(test)]
mod tests;
