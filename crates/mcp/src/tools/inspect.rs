//! `ui_inspect`: the components that match a description, page by page.

use super::{Arguments, Deadline, arguments::exclusive, header, values, values::Matching};
use crate::{ToolError, ToolOutput, call::Slot, session::SessionShared};
use pert_ui::inspection::{
    ComponentInspection, Depth, Detail, InspectionQuery, InspectionReply, Selector, SemanticItem,
    SemanticRole, SemanticValue, Semantics,
};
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
/// The most bytes of keys in a path.
const PATH_BYTES: usize = 4000;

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
        (
            "paths",
            flag(
                "Report the key path from the root. It is long; `id` is enough for the other \
                 tools, and `parent` says what a component is in.",
            ),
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
        (
            "name",
            text("Components with exactly this name of their own."),
        ),
        (
            "name_contains",
            text(
                "Components whose own name, or the name of an item in them, contains this \
                 text, in any case.",
            ),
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
        Seen {
            id: record.id,
            around: tree.around(record.id).collect(),
            place: place(record, tree),
            value: describe(record, &self.sections, self.filter.name_contains.as_deref()),
            cut: (self.sections).cut(record, self.filter.name_contains.as_deref()),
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

/// Whether this is a surface that is not open. Its component stays mounted and
/// has the place of the content that opens it.
pub(super) fn closed(record: &ComponentInspection) -> bool {
    use SemanticRole::{AlertDialog, Dialog, Menu, Popover, Tooltip};
    let semantics = record.details.semantics.as_ref();
    semantics.is_some_and(|semantics| {
        let surface = match semantics.role {
            AlertDialog | Dialog | Popover | Tooltip => true,
            // The title of a menu in a menu bar can be opened, or is disabled.
            Menu => semantics.actions.is_empty() && !semantics.disabled,
            _ => false,
        };
        surface && semantics.expanded == Some(false)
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

    /// The components in `all`, a whole interface, that match.
    pub(super) fn pick<'a>(
        &self,
        all: &'a [ComponentInspection],
        tree: &Tree<'_>,
    ) -> Vec<&'a ComponentInspection> {
        let inside = |record: &&ComponentInspection| match self.within {
            None => true,
            Some(within) if self.children => record.parent == Some(within),
            Some(within) => tree.is_inside(record.id, within),
        };
        let all = all.iter().filter(|record| self.matches(record));
        all.filter(inside).collect()
    }

    /// Whether what the filter found in `record` is enabled, or disabled: one of
    /// the items, when only they have the name, or else the component.
    pub(super) fn has_enabled(&self, record: &ComponentInspection, enabled: bool) -> bool {
        let Some(semantics) = &record.details.semantics else {
            return false;
        };
        let by_item = self.name_contains.as_ref();
        let by_item = by_item.filter(|part| !contains(semantics.name.as_ref(), part));
        match by_item {
            None => semantics.disabled != enabled,
            Some(part) => matching(semantics, part)
                .any(|(_, item)| (semantics.disabled || item.disabled) != enabled),
        }
    }

    /// The essentials about a component that this filter found.
    pub(super) fn summary(&self, record: &ComponentInspection) -> Value {
        describe(record, &ESSENTIALS, self.name_contains.as_deref())
    }

    /// Whether a component matches, except that `within` is not looked at.
    fn matches(&self, record: &ComponentInspection) -> bool {
        fn is<T: PartialEq>(wanted: &Option<T>, actual: Option<&T>) -> bool {
            wanted.is_none() || wanted.as_ref() == actual
        }
        let semantics = record.details.semantics.as_ref();
        let name = semantics.and_then(|semantics| semantics.name.as_ref());
        let named = self.name_contains.as_ref().is_none_or(|part| {
            contains(name, part)
                || semantics.is_some_and(|semantics| matching(semantics, part).next().is_some())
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

fn contains(name: Option<&String>, part: &str) -> bool {
    name.is_some_and(|name| name.to_lowercase().contains(part))
}

/// The rows a component may tell of: none when it conceals what it shows.
fn rows(semantics: &Semantics) -> &[SemanticItem] {
    if semantics.protected {
        &[]
    } else {
        &semantics.items
    }
}

/// The items whose name contains `part`, which is in lower case.
fn matching<'a>(
    semantics: &'a Semantics,
    part: &str,
) -> impl Iterator<Item = (usize, &'a SemanticItem)> {
    let items = rows(semantics).iter().enumerate();
    items.filter(move |(_, item)| contains(item.name.as_ref(), part))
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

/// What to report about each component besides the essentials.
struct Sections {
    geometry: bool,
    items: bool,
    properties: bool,
    paths: bool,
}

impl Sections {
    /// See [`Seen::cut`].
    fn cut(&self, record: &ComponentInspection, part: Option<&str>) -> Vec<(&'static str, u64)> {
        let mut cut = Vec::new();
        if let Some(semantics) = &record.details.semantics {
            let value = semantics.value.as_ref().filter(|_| !semantics.protected);
            let values = match value {
                Some(SemanticValue::Text(text)) => [Some(text), None],
                Some(SemanticValue::Choice { label, group, .. }) => {
                    [label.as_ref(), group.as_ref()]
                }
                _ => [None, None],
            };
            for (name, texts) in [
                ("name", [semantics.name.as_ref(), None]),
                ("description", [semantics.description.as_ref(), None]),
                ("value", values),
            ] {
                if texts.iter().flatten().any(|text| values::is_cut(text)) {
                    cut.push((name, values::digest(&texts)));
                }
            }
            if self.items
                && let Some(all) = values::cut_items(rows(semantics))
            {
                cut.push(("items", all));
            }
            if let Some(part) = part
                && let Some(all) = Matching::of(matching(semantics, part)).cut
            {
                cut.push(("matching_items", all));
            }
        }
        if self.paths
            && let Some(path) = record.path.as_ref().filter(|path| too_long(path))
        {
            cut.push(("path_too_long", values::digest(path)));
        }
        for (name, text) in [
            ("key", Some(&record.key)),
            ("part", record.exposed_part.as_ref()),
        ] {
            if let Some(text) = text.filter(|text| values::is_cut(text)) {
                cut.push((name, values::digest(text)));
            }
        }
        if self.properties && !record.details.properties.is_empty() {
            cut.push(("properties", values::digest(&record.details.properties)));
        }
        cut
    }
}

fn too_long(path: &[String]) -> bool {
    path.iter()
        .map(|key| values::whole_size(key))
        .sum::<usize>()
        > PATH_BYTES
}

/// `part` is what the name of an item to report contains.
fn describe(record: &ComponentInspection, sections: &Sections, part: Option<&str>) -> Value {
    let mut fields = Map::new();
    fields.insert("id".into(), record.id.into());
    fields.insert("key".into(), values::text(&record.key));
    if let Some(path) = record.path.as_ref().filter(|_| sections.paths) {
        // One that is cut would lead nowhere.
        if too_long(path) {
            fields.insert("path_too_long".into(), true.into());
        } else {
            fields.insert("path".into(), path.clone().into());
        }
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
            values::items(&mut fields, rows(semantics));
        }
        if let Some(part) = part {
            Matching::of(matching(semantics, part)).report(&mut fields);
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

const ESSENTIALS: Sections = Sections {
    geometry: false,
    items: false,
    properties: false,
    paths: false,
};

/// The essentials about one component.
pub(super) fn summary(record: &ComponentInspection) -> Value {
    describe(record, &ESSENTIALS, None)
}

/// The same with numbers for what it leaves out: [`Seen::cut`] and the rows, to
/// tell whether the component has changed. Where the rows are does not count, as
/// for the component itself.
pub(super) fn state(record: &ComponentInspection) -> (Value, Vec<(&'static str, u64)>) {
    let mut left_out = ESSENTIALS.cut(record, None);
    if let Some(semantics) = &record.details.semantics {
        left_out.push(("items", values::digest_rows(rows(semantics))));
    }
    (summary(record), left_out)
}

/// The components that match `filter`, when they were read, and whatever
/// went wrong in that flush.
pub(super) fn read(
    session: &SessionShared,
    filter: &Filter,
    detail: Detail,
    deadline: Deadline,
) -> Result<InspectionReply<(Duration, Vec<ComponentInspection>)>, ToolError> {
    let inspection = &session.host.inspection;
    let (mut value, flush_error) = match filter.query() {
        Some(query) => {
            let reply = deadline.reply(&inspection.query(query.detail(detail))?)?;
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
        Some(_) => {
            let message = format!("`limit` must be from 1 to {LARGEST_PAGE}");
            Err(ToolError::InvalidArguments(message))
        }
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
    let invalid = |message: &str| ToolError::InvalidArguments(message.into());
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
    let mut header = header(session, &reply);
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
        id: header["observation"].as_u64().unwrap_or_default(),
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
