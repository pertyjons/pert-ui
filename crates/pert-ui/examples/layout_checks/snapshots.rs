//! What changed between two inspections of one part of the interface.
use crate::Checked;
use pert_ui::{prelude::*, testing::*};
use std::collections::BTreeMap;

/// One inspection with what it needs to be compared: the query it answers and
/// a window of the runtime it came from, since component numbers of two
/// runtimes are unrelated.
pub struct Scope {
    query: InspectionQuery,
    runtime: NativeWindowId,
    result: QueryResult,
}
impl Scope {
    pub fn take(ui: &Runtime, query: InspectionQuery) -> Self {
        Self {
            runtime: ui.primary_window(),
            result: ui.query(&query),
            query,
        }
    }
}

/// Why two inspections cannot be compared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// They come from two runtimes, queries or inspection schemas.
    Incompatible,
    /// A limit left components out of one of them.
    Incomplete,
    /// The query left out values: it needs `Detail::Semantics` or more.
    NoValues,
    /// Two components share one path.
    Ambiguous,
}

/// A difference at a key path.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Added(Vec<String>),
    Removed(Vec<String>),
    /// Another component took the place under the same keys; state the old one
    /// held is gone even where the two look the same.
    Replaced(Vec<String>),
    /// The same component reports another value.
    Value(Vec<String>),
}

impl Change {
    fn path(&self) -> &[String] {
        match self {
            Self::Added(path) | Self::Removed(path) | Self::Replaced(path) | Self::Value(path) => {
                path
            }
        }
    }
}

type Paths<'a> = BTreeMap<&'a Vec<String>, &'a ComponentInspection>;

fn by_path(scope: &Scope) -> Result<Paths<'_>, Refused> {
    if scope.result.truncated {
        return Err(Refused::Incomplete);
    }
    let mut paths = Paths::new();
    for component in &scope.result.components {
        if let Some(path) = &component.path
            && paths.insert(path, component).is_some()
        {
            return Err(Refused::Ambiguous);
        }
    }
    Ok(paths)
}

/// The differences from `before` to `after` in path order, among components
/// with a key path of their own. Library-internal parts of a control have
/// none and are left out, so compare the control's own value.
pub fn changes(before: &Scope, after: &Scope) -> Result<Vec<Change>, Refused> {
    if before.runtime != after.runtime
        || before.query != after.query
        || before.result.schema_version != after.result.schema_version
    {
        return Err(Refused::Incompatible);
    }
    if before.query.detail_value() < Detail::Semantics {
        return Err(Refused::NoValues);
    }
    let (old, new) = (by_path(before)?, by_path(after)?);
    let value = |component: &ComponentInspection| {
        let semantics = component.details.semantics.as_ref();
        semantics.and_then(|semantics| semantics.value.clone())
    };
    let mut changes = Vec::new();
    for (path, was) in &old {
        match new.get(*path) {
            None => changes.push(Change::Removed(path.to_vec())),
            Some(is) if is.id != was.id => changes.push(Change::Replaced(path.to_vec())),
            Some(is) if value(is) != value(was) => changes.push(Change::Value(path.to_vec())),
            Some(_) => {}
        }
    }
    let added = new.keys().filter(|path| !old.contains_key(**path));
    changes.extend(added.map(|path| Change::Added(path.to_vec())));
    changes.sort_by(|a, b| a.path().cmp(b.path()));
    Ok(changes)
}

pub fn check() -> Checked {
    let mut ui = crate::fixture::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    let gain = ui.signal(3_i64);
    let root = ui.mount_tree(Element::new("form", Column::new([])))?;
    let field = |value: &Signal<i64>| Element::new("gain", IntegerInput::new(value.clone()));
    ui.reconcile_children(&root, vec![field(&gain)])?;
    Driver::new(&mut ui).settle()?;

    let query = InspectionQuery::components(Selector::path(["form"]))
        .depth(Depth::Subtree)
        .detail(Detail::Semantics);
    let path = vec!["form".to_owned(), "gain".to_owned()];
    let first = Scope::take(&ui, query.clone());
    assert_eq!(
        changes(&first, &Scope::take(&ui, query.clone())),
        Ok(vec![])
    );

    gain.set(4)?;
    Driver::new(&mut ui).settle()?;
    let second = Scope::take(&ui, query.clone());
    let expected = vec![Change::Value(path.clone())];
    assert_eq!(changes(&first, &second), Ok(expected));

    // Removed and mounted again under the same key, with the same value.
    ui.reconcile_children(&root, vec![])?;
    Driver::new(&mut ui).settle()?;
    let without = Scope::take(&ui, query.clone());
    ui.reconcile_children(&root, vec![field(&gain)])?;
    Driver::new(&mut ui).settle()?;
    let third = Scope::take(&ui, query.clone());
    let expected = vec![Change::Replaced(path.clone())];
    assert_eq!(changes(&second, &third), Ok(expected));
    let expected = vec![Change::Removed(path.clone())];
    assert_eq!(changes(&second, &without), Ok(expected));
    let expected = vec![Change::Added(path.clone())];
    assert_eq!(changes(&without, &third), Ok(expected));

    // An addition is listed in its place in path order.
    let note = Element::new("a-note", Label::new("Note"));
    ui.reconcile_children(&root, vec![field(&gain), note])?;
    gain.set(5)?;
    Driver::new(&mut ui).settle()?;
    let fourth = Scope::take(&ui, query.clone());
    let note = vec!["form".to_owned(), "a-note".to_owned()];
    let expected = vec![Change::Added(note), Change::Value(path)];
    assert_eq!(changes(&third, &fourth), Ok(expected));

    // A limited answer, another query and another runtime are refused.
    let limited = Scope::take(&ui, query.clone().limit(1));
    assert_eq!(changes(&limited, &limited), Err(Refused::Incomplete));
    let narrower = Scope::take(&ui, query.clone().detail(Detail::Identity));
    assert_eq!(changes(&third, &narrower), Err(Refused::Incompatible));
    assert_eq!(changes(&narrower, &narrower), Err(Refused::NoValues));
    let other = Scope::take(&crate::fixture::noto_runtime(), query);
    assert_eq!(changes(&third, &other), Err(Refused::Incompatible));
    Ok(())
}
