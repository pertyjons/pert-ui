//! Which components a selector names.

use crate::{
    Detail, Selector,
    runtime::{Runtime, node::Entry},
};
use std::collections::BTreeSet;

impl Runtime {
    /// The incarnations `selector` matches, in incarnation order, among
    /// `scope` when given.
    pub(in crate::runtime) fn resolve_selector(
        &self,
        selector: &Selector,
        scope: Option<&BTreeSet<u64>>,
    ) -> Vec<u64> {
        let in_scope = |serial: &u64| scope.is_none_or(|scope| scope.contains(serial));
        let matching = |accept: &dyn Fn(&Entry) -> bool| -> Vec<u64> {
            self.entries
                .iter()
                .filter(|(serial, entry)| in_scope(serial) && accept(entry))
                .map(|(serial, _)| *serial)
                .collect()
        };
        let by_path = |accept: &dyn Fn(&[String]) -> bool| {
            matching(&|entry| {
                self.workspace_segments(entry.node.serial)
                    .is_some_and(|segments| accept(&segments))
            })
        };
        match selector {
            Selector::Path(path) => by_path(&|segments| segments == path.as_slice()),
            Selector::Children(path) => {
                by_path(&|segments| segments.len() == path.len() + 1 && segments.starts_with(path))
            }
            Selector::Descendants(path) => {
                by_path(&|segments| segments.len() > path.len() && segments.starts_with(path))
            }
            Selector::Id(id) => {
                let known = in_scope(id) && self.entries.contains_key(id);
                known.then_some(*id).into_iter().collect()
            }
            Selector::Key(key) => matching(&|entry| entry.key == *key),
            Selector::Focused => {
                matching(&|entry| entry.node.window().focused_serial() == Some(entry.node.serial))
            }
            Selector::Window(window) => matching(&|entry| entry.node.window().serial == *window),
            Selector::Semantic { role, name } => {
                // Described, since the name can come from above.
                self.describe(matching(&|_| true), Detail::Semantics)
                    .into_iter()
                    .filter(|component| {
                        let semantics = component.details.semantics.as_ref();
                        semantics.is_some_and(|semantics| {
                            semantics.role == *role && (name.is_none() || semantics.name == *name)
                        })
                    })
                    .map(|component| component.id)
                    .collect()
            }
            Selector::Within(ancestor, inner) => {
                let ancestors: BTreeSet<u64> =
                    self.resolve_selector(ancestor, scope).into_iter().collect();
                let inside = matching(&|entry| {
                    self.owned_by(entry.node.serial)
                        .skip(1)
                        .any(|owner| ancestors.contains(&owner.node.serial))
                });
                self.resolve_selector(inner, Some(&inside.into_iter().collect()))
            }
        }
    }
}
