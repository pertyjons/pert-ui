//! Which components an answer is about.

use super::{
    Tree,
    describe::{ESSENTIALS, closed, describe},
};
use crate::{
    ToolError,
    tools::{
        Arguments,
        arguments::exclusive,
        invalid,
        schema::{flag, id, path, properties, text},
        values::Matching,
    },
};
use pert_ui::inspection::{
    ComponentInspection, Depth, InspectionQuery, Selector, SemanticItem, SemanticRole, Semantics,
};
use serde_json::{Map, Value};

const ROLES: &str = "a role such as Button, Checkbox, ComboBox, Dialog, Label, Link, ListBox, \
     Menu, NumberInput, Slider, Switch, TabList, Table, TextInput or Tree";

/// The arguments that [`Filter::read`] reads.
pub(in crate::tools) fn filters() -> Map<String, Value> {
    properties([
        ("id", id("One component, by its id.")),
        (
            "path",
            path("The component at this key path, from the root."),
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
    ])
}

/// Which components to find.
#[derive(Default)]
pub(in crate::tools) struct Filter {
    id: Option<u64>,
    path: Option<Vec<String>>,
    key: Option<String>,
    role: Option<SemanticRole>,
    name: Option<String>,
    /// In lower case.
    name_contains: Option<String>,
    focused: bool,
    window: Option<u64>,
    within: Option<u64>,
    children: bool,
    hidden: bool,
    structure: bool,
}

impl Filter {
    pub(in crate::tools) fn read(arguments: &mut Arguments) -> Result<Self, ToolError> {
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
            return Err(invalid("`children` needs `within`"));
        }
        let id = ("id", filter.id.is_some());
        exclusive(&[id, ("path", filter.path.is_some())])?;
        exclusive(&[id, ("within", filter.within.is_some())])?;
        Ok(filter)
    }

    /// Whether anything says which components are meant.
    pub(in crate::tools) fn selects(&self) -> bool {
        self.query().is_some() || self.name.is_some() || self.name_contains.is_some()
    }

    /// The narrowest question that covers the filter, which [`Self::matches`]
    /// completes; `None` asks for everything.
    pub(super) fn query(&self) -> Option<InspectionQuery> {
        // `id` and `within` exclude each other.
        let selector = if let Some(id) = self.id.or(self.within) {
            Selector::id(id)
        } else if let Some(path) = &self.path {
            Selector::path(path.iter().cloned())
        } else if self.focused {
            Selector::Focused
        } else if let Some(key) = &self.key {
            Selector::key(key.clone())
        } else if let Some(role) = self.role {
            Selector::semantic(role, self.name.clone())
        } else {
            Selector::Window(self.window?)
        };
        let query = InspectionQuery::components(selector);
        Some(match self.within {
            None => query,
            Some(_) if self.children => query.depth(Depth::Children),
            Some(_) => query.depth(Depth::Subtree),
        })
    }

    /// The components in `all`, a whole interface, that match.
    pub(in crate::tools) fn pick<'a>(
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
    pub(in crate::tools) fn has_enabled(
        &self,
        record: &ComponentInspection,
        enabled: bool,
    ) -> bool {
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

    /// The items in `record` that have the name that was looked for.
    pub(super) fn items(&self, record: &ComponentInspection) -> Option<Matching> {
        let part = self.name_contains.as_deref()?;
        let semantics = record.details.semantics.as_ref()?;
        Some(Matching::of(matching(semantics, part)))
    }

    /// The essentials about a component that this filter found.
    pub(in crate::tools) fn summary(&self, record: &ComponentInspection) -> Value {
        describe(record, &ESSENTIALS, self.items(record))
    }

    /// Whether a component matches, except that `within` is not looked at.
    pub(super) fn matches(&self, record: &ComponentInspection) -> bool {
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
pub(super) fn rows(semantics: &Semantics) -> &[SemanticItem] {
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
