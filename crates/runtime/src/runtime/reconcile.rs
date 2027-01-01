//! Applying a new description to mounted children.

use super::{Component, Invalidation, Node, Phase, Runtime, RuntimeError, WidgetId};
use crate::{
    Element, LayoutError,
    layout::{Metadata, Reconcile},
};
use std::{
    collections::BTreeSet,
    rc::{Rc, Weak},
};

/// Why a description was refused.
pub(super) struct Refusal {
    pub(super) error: RuntimeError,
    /// The keys down to the element the error names, innermost first: a
    /// duplicated key, an element whose description failed, or the parent of an
    /// empty key. Empty for an error that names no element.
    pub(super) trail: Vec<String>,
}
impl From<RuntimeError> for Refusal {
    fn from(error: RuntimeError) -> Self {
        Self {
            error,
            trail: Vec::new(),
        }
    }
}
impl Refusal {
    fn within(mut self, key: &str) -> Self {
        self.trail.push(key.to_owned());
        self
    }
}

/// Checks a description, and counts the elements it mounts.
fn validate(elements: &[Element]) -> Result<u64, Refusal> {
    let mut keys = BTreeSet::new();
    let mut count = 0u64;
    for element in elements {
        let key = &element.key;
        if key.trim().is_empty() {
            return Err(RuntimeError::EmptyKey.into());
        }
        let exposed = element.metadata.exposed_part.as_ref();
        let own = if exposed.is_some_and(|name| name.trim().is_empty()) {
            Err(RuntimeError::EmptyExposedPartName)
        } else if !keys.insert(key) {
            Err(RuntimeError::DuplicateKey(key.clone()))
        } else {
            element.component.check_description()
        };
        let below = own
            .map_err(Refusal::from)
            .and_then(|()| validate(&element.children))
            .map_err(|refusal| refusal.within(key))?;
        count = count
            .checked_add(1)
            .and_then(|n| n.checked_add(below))
            .ok_or(RuntimeError::Exhausted)?;
    }
    Ok(count)
}

/// What a new description changes, filled in while it mounts what is new.
#[derive(Default)]
struct Redescription {
    /// The described children of each parent that stays, in order.
    orders: Vec<(u64, Vec<u64>)>,
    /// The children that stay, with their new descriptions.
    retained: Vec<(u64, Element)>,
    /// Those of them that a move placed deeper in their parent's subtree.
    moved: BTreeSet<u64>,
}

impl Runtime {
    /// Refuses a description that cannot be mounted, before anything mounts.
    pub(super) fn admit(&self, elements: &[Element]) -> Result<(), Refusal> {
        let count = validate(elements)?;
        match self.serial.checked_add(count) {
            Some(_) => Ok(()),
            None => Err(RuntimeError::Exhausted.into()),
        }
    }

    /// Reconciles a composed parent's children by key and concrete component type.
    ///
    /// Surviving components retain their state, subscriptions and identity. Their
    /// new descriptions are applied through [`Component::reconcile`], which
    /// separates replaceable properties from retained local state. Descendants are
    /// reconciled recursively, except for components opting into
    /// [`Component::retain_initial_children`]: their incoming descendants are
    /// discarded before admission while their mounted children stay.
    /// Display labels update independently of retained
    /// component values. New mounts complete before removals/order changes;
    /// a mounting panic cleans new mounts without changing surviving topology.
    /// Removing children cancels edits and subscriptions recursively. A
    /// surviving component that has requested its own children through
    /// [`UpdateContext::request_children`](crate::UpdateContext::request_children), such as a `VirtualList`, keeps them:
    /// only its own description is applied.
    ///
    /// A child that was moved deeper into the subtree of the parent describing
    /// it, as a container moves its content into its own overflow surface, is
    /// matched by key where it is now (see [`Self::reparent`]): it keeps its
    /// owner, position and state, its new description is applied there, and a
    /// description that omits it unmounts it. The owner holding it keeps it
    /// through that owner's own descriptions, which do not list it.
    ///
    /// # Errors
    /// Rejects invalid IDs, blank exposed-part names, duplicate/empty keys (including a key that names a
    /// child moved here from a parent that still describes it), changed
    /// surviving component types,
    /// identity exhaustion, children described for a surviving
    /// component that manages its own (`LayoutError::InvalidChild`, except for
    /// [`Component::retain_initial_children`]) or forbidden phases before mutation.
    pub fn reconcile_children(
        &mut self,
        parent: &WidgetId,
        children: Vec<Element>,
    ) -> Result<(), RuntimeError> {
        self.describe_children(parent, children)
            .map_err(|refusal| refusal.error)
    }

    /// [`Self::reconcile_children`], with where in `children` an error lies.
    pub(super) fn describe_children(
        &mut self,
        parent: &WidgetId,
        mut children: Vec<Element>,
    ) -> Result<(), Refusal> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Reconcile, None, "");
        self.shared.writable()?;
        self.check(parent)?;
        self.discard_owned_descriptions(parent.0.serial, &mut children)?;
        self.admit(&children)?;
        self.check_retained(parent.0.serial, &children)?;
        let Redescription {
            orders,
            retained,
            moved,
        } = self.or_unmount(
            |ui| {
                let mut plan = Redescription::default();
                ui.prepare_children(parent.0.serial, children, &mut plan);
                plan
            },
            |_| {},
        );
        let mut properties = Vec::new();
        for (serial, element) in retained {
            self.redescribe(serial, element.metadata, element.detachable);
            properties.push((serial, element.reconcile, element.component));
        }
        self.adopt_orders(orders, &moved);
        self.apply_pending_workspace();
        self.apply_properties(properties);
        #[cfg(debug_assertions)]
        self.refresh_validation();
        Ok(())
    }

    /// The mounted child that `parent`'s description names `key`: a direct
    /// child it describes, or one moved deeper into its subtree.
    fn described_child(&self, parent: u64, key: &str) -> Option<u64> {
        self.keys
            .get(&(Some(parent), key.to_owned()))
            .filter(|serial| self.entries[serial].home == Some(parent))
            .or_else(|| self.homes.get(&(parent, key.to_owned())))
            .copied()
    }

    /// Ignores constructor parts only for compatible mounted owners. Newly
    /// mounted descriptions still receive recursive admission and validation.
    ///
    /// # Errors
    /// `DuplicateKey` when the direct child with a described key was moved here
    /// from another describing parent, which still describes it.
    fn discard_owned_descriptions(
        &self,
        parent: u64,
        children: &mut [Element],
    ) -> Result<(), Refusal> {
        for element in children {
            let key = &element.key;
            let direct = self.keys.get(&(Some(parent), key.clone()));
            if direct.is_some_and(|serial| self.entries[serial].home != Some(parent)) {
                let error = RuntimeError::DuplicateKey(key.clone());
                return Err(Refusal::from(error).within(key));
            }
            let Some(serial) = self.described_child(parent, key) else {
                continue;
            };
            let entry = &self.entries[&serial];
            if entry.kind == element.kind && entry.node.initial_children_owned {
                element.children.clear();
            } else {
                self.discard_owned_descriptions(serial, &mut element.children)
                    .map_err(|refusal| refusal.within(key))?;
            }
        }
        Ok(())
    }

    /// Refuses a description that the mounted children it names cannot take.
    fn check_retained(&self, parent: u64, children: &[Element]) -> Result<(), Refusal> {
        for element in children {
            let key = &element.key;
            let Some(serial) = self.described_child(parent, key) else {
                continue;
            };
            let entry = &self.entries[&serial];
            let own = if entry.kind != element.kind {
                Err(RuntimeError::ChildTypeChanged(key.clone()))
            } else if entry.node.self_managed.get() && !element.children.is_empty() {
                Err(LayoutError::InvalidChild.into())
            } else {
                Ok(())
            };
            own.map_err(Refusal::from)
                .and_then(|()| self.check_retained(serial, &element.children))
                .map_err(|refusal| refusal.within(key))?;
        }
        Ok(())
    }

    /// Mounts what is new in a checked description of `parent`'s children, and
    /// notes in `plan` what the rest changes.
    fn prepare_children(&mut self, parent: u64, children: Vec<Element>, plan: &mut Redescription) {
        let mut order = Vec::new();
        for mut element in children {
            let descendants = std::mem::take(&mut element.children);
            let retained = self.described_child(parent, &element.key);
            let serial = match retained {
                Some(serial) => {
                    plan.retained.push((serial, element));
                    serial
                }
                None => self.mount_description(element, Some(parent)).0.serial,
            };
            let node = &self.entries[&serial].node;
            // A child moved deeper into this parent's subtree stays with its
            // current owner, in its position there.
            if node.logical_parent_serial() == Some(parent) {
                order.push(serial);
            } else {
                plan.moved.insert(serial);
            }
            // A component that requested its own children owns them: a new
            // description of it must not unmount the rows it decided to show.
            let keeps_own = node.self_managed.get() || node.initial_children_owned;
            if retained.is_none() || !keeps_own {
                self.prepare_children(serial, descendants, plan);
            }
        }
        plan.orders.push((parent, order));
    }

    /// Takes over what a new description says about a mounted child beside its
    /// component.
    fn redescribe(&mut self, serial: u64, metadata: Metadata, detachable: crate::Permission) {
        let Some(entry) = self.entries.get_mut(&serial) else {
            return;
        };
        let node = entry.node.clone();
        let old = std::mem::replace(&mut entry.metadata, metadata);
        let new = &mut entry.metadata;
        let searchable = old.searchable != new.searchable;
        let pass_through = old.pass_through != new.pass_through;
        let same_label = old.label.same_as(&new.label);
        let same_permission = node.detachable.borrow().same_as(&detachable);
        let changed = searchable
            || !same_label
            || old.grow != new.grow
            || old.column_span != new.column_span
            || !same_permission;
        // The same binding keeps the text the parent read.
        if same_label {
            new.label = old.label;
        }
        // Permissions are the same in any order of their bindings, which are read
        // in the order they came.
        if !same_permission {
            node.detachable.replace(detachable);
        }
        if changed && let Some(parent) = node.logical_parent() {
            parent.invalidate(Invalidation::Layout);
        }
        if pass_through {
            node.window().stack_hover_pending.set(true);
            self.note_drag_layout_change();
        }
        // A content search may have queued the children of an element that
        // has just opted out; it must not search them.
        if searchable {
            self.structure_generation = self.structure_generation.wrapping_add(1);
        }
    }

    /// Gives each parent its described children in order, and unmounts those the
    /// description no longer names. Focus lost with one goes to a sibling when
    /// its component asks for that.
    fn adopt_orders(&mut self, orders: Vec<(u64, Vec<u64>)>, moved: &BTreeSet<u64>) {
        // Moved children whose describing parent was reconciled without them.
        let described: BTreeSet<u64> = orders.iter().map(|(serial, _)| *serial).collect();
        let dropped: Vec<u64> = self
            .homes
            .iter()
            .filter(|((home, _), serial)| described.contains(home) && !moved.contains(serial))
            .map(|(_, serial)| *serial)
            .collect();
        let focused: Vec<(u64, u64)> = self
            .windows()
            .filter_map(|w| w.focus.as_ref().map(|id| (w.shared.serial, id.0.serial)))
            .collect();
        let mut removed = Vec::new();
        let mut successors = Vec::new();
        for (serial, mut order) in orders {
            // Children another parent describes are not listed here; they keep
            // their positions among the described ones.
            let current = &self.entries[&serial].children;
            for (index, child) in current.iter().enumerate() {
                if self.entries[child].home != Some(serial) && !dropped.contains(child) {
                    order.insert(index.min(order.len()), *child);
                }
            }
            for &(window, focused) in &focused {
                let next = self.focus_successors(focused, current, &order);
                if !next.is_empty() {
                    successors.push((window, next));
                }
            }
            removed.extend(current.iter().filter(|id| !order.contains(id)).copied());
            if let Some(entry) = self.entries.get_mut(&serial)
                && entry.children != order
            {
                entry.raised_children.retain(|id| order.contains(id));
                entry.children = order;
                entry.node.invalidate(Invalidation::Layout);
            }
        }
        for serial in dropped {
            let owner = self.entries.get(&serial);
            let owner = owner.and_then(|entry| entry.node.logical_parent_serial());
            if let Some(owner) = owner.and_then(|owner| self.entries.get_mut(&owner))
                && owner.children.contains(&serial)
            {
                owner.release_child(serial);
                removed.push(serial);
            }
        }
        for serial in removed {
            self.remove_subtree(serial);
        }
        for (window, mut successors) in successors {
            if let Some(window) = self.window_mut(window)
                && window.focus.is_none()
            {
                successors.append(&mut window.focus_fallback);
                window.focus_fallback = successors;
            }
        }
    }

    /// The siblings that take over when the `focused` child of the children
    /// `current` is not in their new `order`: the following ones of its type,
    /// nearest first, then the preceding ones.
    fn focus_successors(&self, focused: u64, current: &[u64], order: &[u64]) -> Vec<Weak<Node>> {
        let Some(position) = current.iter().position(|id| *id == focused) else {
            return Vec::new();
        };
        let lost = &self.entries[&focused];
        if order.contains(&focused) || !lost.component.focus_siblings_on_removal() {
            return Vec::new();
        }
        current[position + 1..]
            .iter()
            .chain(current[..position].iter().rev())
            .filter(|id| order.contains(id) && self.entries[*id].kind == lost.kind)
            .map(|id| Rc::downgrade(&self.entries[id].node))
            .collect()
    }

    /// Hands the components that stay their new properties.
    fn apply_properties(&mut self, properties: Vec<(u64, Reconcile, Box<dyn Component>)>) {
        let _guard = self.shared.enter(Phase::Update);
        for (serial, apply, next) in properties {
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry.role.set(None);
                if let Some(kind) = apply(entry.component.as_mut(), next) {
                    entry.node.invalidate(kind);
                }
            }
        }
    }
}
