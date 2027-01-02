//! What an answer says about one component.

use super::filter::rows;
use crate::tools::values::{self, Matching};
use pert_ui::inspection::{ComponentInspection, SemanticRole, SemanticValue, Semantics};
use serde_json::{Map, Value};

/// The most bytes of keys in a path.
const PATH_BYTES: usize = 4000;

/// Whether this is a surface that is not open. Its component stays mounted and
/// has the place of the content that opens it.
pub(in crate::tools) fn closed(record: &ComponentInspection) -> bool {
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

/// The value to tell of. A protected control reports none; this holds if one
/// ever does.
fn value(semantics: &Semantics) -> Option<&SemanticValue> {
    semantics.value.as_ref().filter(|_| !semantics.protected)
}

/// What to report about each component besides the essentials.
pub(super) struct Sections {
    pub(super) geometry: bool,
    pub(super) items: bool,
    pub(super) properties: bool,
    pub(super) paths: bool,
}

impl Sections {
    /// See [`Seen::cut`](super::Seen::cut). `items` are those to report because
    /// their name was looked for.
    pub(super) fn cut(
        &self,
        record: &ComponentInspection,
        items: Option<&Matching>,
    ) -> Vec<(&'static str, u64)> {
        let mut cut = Vec::new();
        if let Some(semantics) = &record.details.semantics {
            let values = match value(semantics) {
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
        }
        if let Some(all) = items.and_then(|items| items.cut) {
            cut.push(("matching_items", all));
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

/// `items` are those to report because their name was looked for.
pub(super) fn describe(
    record: &ComponentInspection,
    sections: &Sections,
    items: Option<Matching>,
) -> Value {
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
        if let Some(value) = value(semantics) {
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
    }
    if let Some(items) = items {
        items.report(&mut fields);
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

pub(super) const ESSENTIALS: Sections = Sections {
    geometry: false,
    items: false,
    properties: false,
    paths: false,
};

/// The essentials about one component.
pub(in crate::tools) fn summary(record: &ComponentInspection) -> Value {
    describe(record, &ESSENTIALS, None)
}

/// The same with numbers for what it leaves out: [`Seen::cut`](super::Seen::cut) and the rows, to
/// tell whether the component has changed. Where the rows are does not count, as
/// for the component itself.
pub(in crate::tools) fn state(record: &ComponentInspection) -> (Value, Vec<(&'static str, u64)>) {
    let mut left_out = ESSENTIALS.cut(record, None);
    if let Some(semantics) = &record.details.semantics {
        left_out.push(("items", values::digest_rows(rows(semantics))));
    }
    (summary(record), left_out)
}
