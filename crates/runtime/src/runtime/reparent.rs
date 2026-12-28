//! Moving mounted subtrees to another owner.

use super::{Invalidation, Runtime, RuntimeError, WidgetId};
use crate::LayoutError;
use std::rc::Rc;

impl Runtime {
    /// Moves a mounted subtree to another owner, or to another position under its
    /// current owner, without remounting it.
    ///
    /// The subtree keeps its incarnations, keys, component values, local state,
    /// subscriptions, parameter edits, pointer capture and keyboard focus: this is
    /// a change of ownership, not a rebuild. `index` is the insertion position
    /// among `parent`'s current children and is clamped to their count; it decides
    /// layout and keyboard navigation order exactly like a mounted position.
    /// Both owners and the moved subtree are scheduled for layout.
    ///
    /// Visibility is reevaluated against the new owner: a parent whose
    /// `Component::child_visible` rejects the key, or that is itself hidden, hides
    /// the subtree with the ordinary hiding rules, which cancel its gestures,
    /// drafts and held actions. Moving into a visible owner shows it again with
    /// its retained state. The new owner's `Component::child_surface` decides
    /// promotion as it does for a mounted child.
    ///
    /// The move also decides which description lists the subtree. Moved to an
    /// owner inside the subtree of the parent whose description lists it, such
    /// as a container's own overflow surface, it stays described by that
    /// parent: [`Self::reconcile_children`] on the parent matches it by key
    /// where it is now, applies its new description there and unmounts it when
    /// the description omits it, while descriptions of the owner holding it
    /// neither list nor remove it. Moved anywhere else, `parent` describes it
    /// from then on, so a later description of `parent` must list it to keep it
    /// and one of its former parent no longer does. Moving it back into the
    /// describing parent's subtree keeps that parent. An owner that is itself
    /// unmounted takes the moved children it holds with it.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext};
    /// struct Node;
    /// impl Component for Node {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Element::new("root", Node).children([
    ///     Element::new("strip", Node).children([Element::new("tools", Node)]),
    ///     Element::new("overflow", Node),
    /// ]))?;
    /// let slots = ui.children(&root)?;
    /// let (strip, overflow) = (slots[0].clone(), slots[1].clone());
    /// let tools = ui.children(&strip)?[0].clone();
    /// ui.reparent(&tools, &overflow, 0)?;
    /// assert_eq!(ui.children(&overflow)?, [tools.clone()]);
    /// assert!(ui.children(&strip)?.is_empty());
    /// ui.reparent(&tools, &strip, 0)?; // the same subtree returns
    /// assert_eq!(ui.children(&strip)?, [tools]);
    /// # Ok::<(), RuntimeError>(())
    /// ```
    ///
    /// The move applies in the window that shows `child`; the selected window
    /// stays selected.
    ///
    /// # Errors
    /// Rejects foreign or unmounted handles, a parent inside the moved subtree
    /// (`LayoutError::InvalidChild`), and a key already used by
    /// another child of `parent` or by a child `parent` describes elsewhere
    /// (`DuplicateKey`). Returns `NotMovable` when the move would leave the
    /// subtree's native presentation root, when the subtree contains a detached
    /// view, when the moved component is itself a promoted surface root, whose
    /// presentation is anchored to its current owner, or when the subtree holds
    /// a component moved into it that would leave the subtree of the parent
    /// describing it.
    pub fn reparent(
        &mut self,
        child: &WidgetId,
        parent: &WidgetId,
        index: usize,
    ) -> Result<(), RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Reconcile, None, "");
        self.shared.writable()?;
        self.check(child)?;
        self.check(parent)?;
        // Focus, hover and the scene are the state of the window that shows
        // the subtree, which need not be the selected one.
        self.in_window(&self.window_of(child)?, |ui| {
            ui.reparent_selected(child, parent, index)
        })
    }

    fn reparent_selected(
        &mut self,
        child: &WidgetId,
        parent: &WidgetId,
        index: usize,
    ) -> Result<(), RuntimeError> {
        let serial = child.0.serial;
        let target = parent.0.serial;
        let home = self.admit_move(child, parent)?;
        let key = self.entries[&serial].key.clone();
        // Focus/hover readers on the old path must repaint before the move, and
        // readers on the new path after it; both paths are otherwise unchanged.
        child.0.invalidate_focus_path();
        let previous = child.0.logical_parent_serial();
        if let Some(previous) = previous.and_then(|previous| self.entries.get_mut(&previous)) {
            previous.release_child(serial);
        }
        self.keys.remove(&(previous, key.clone()));
        *child.0.parent.borrow_mut() = Some(Rc::downgrade(&parent.0));
        child.0.parent_serial.set(Some(target));
        self.keys.insert((Some(target), key.clone()), serial);
        self.forget_home(serial);
        if let Some(entry) = self.entries.get_mut(&serial) {
            entry.home = Some(home);
        }
        if home != target {
            self.homes.insert((home, key.clone()), serial);
        }
        let entry = self
            .entries
            .get_mut(&target)
            .ok_or(RuntimeError::Unmounted)?;
        let index = index.min(entry.children.len());
        entry.children.insert(index, serial);
        entry.node.invalidate(Invalidation::Layout);
        self.apply_view_scale(serial, self.inherited_scale(serial));
        child.0.invalidate(Invalidation::Layout);
        child.0.invalidate_focus_path();
        self.window.shared.stack_hover_pending.set(true);
        self.window.shared.scene_dirty.set(true);
        self.refresh_visibility(serial, self.shows_child(target, &key));
        // Focus that stays inside the moved subtree changes which ancestors it
        // is within: the old path's lose it, the new path's gain it.
        if let Some(focus) = self.window.focus.clone()
            && (focus.0.serial == serial || Self::focus_ancestors(&focus.0).contains(&serial))
        {
            let (leaving, entering) = self.focus_within_transfer(Some(&focus), &focus);
            let mut errors = self.notify_focus_within(leaving, false);
            errors.extend(self.notify_focus_within(entering, true));
            self.window.focus_errors.extend(errors);
        }
        #[cfg(debug_assertions)]
        {
            let window = child.0.window().serial;
            self.validator.relocate(serial, window, Some(target));
            // A component's requested move runs inside a flush, before the moved
            // subtree and its new siblings are arranged; this defers to the flush.
            self.refresh_validation();
        }
        self.shared
            .record(crate::EventKind::Reparent, Some(serial), None, || {
                crate::EventStatus::Succeeded
            });
        Ok(())
    }

    /// Refuses a move that `parent` cannot take or that would leave the window,
    /// and tells which parent describes `child` after it.
    fn admit_move(&self, child: &WidgetId, parent: &WidgetId) -> Result<u64, RuntimeError> {
        let serial = child.0.serial;
        let target = parent.0.serial;
        if self.owns(serial, target) {
            return Err(LayoutError::InvalidChild.into());
        }
        if !child.0.in_window(&parent.0.window())
            || self.surface_kind(serial).is_some()
            || self.contains_detached(serial)
        {
            return Err(RuntimeError::NotMovable);
        }
        let entry = &self.entries[&serial];
        // A move deeper into the describing parent's subtree keeps that parent
        // as the one describing the child; any other move hands it to `target`.
        let home = entry
            .home
            .filter(|home| self.owns(*home, target))
            .unwrap_or(target);
        // Moved descendants must stay inside the parents that describe them.
        if self.homes.iter().any(|((described_by, _), moved)| {
            *moved != serial
                && self.owns(serial, *moved)
                && !self.owns(serial, *described_by)
                && !self.owns(*described_by, target)
        }) {
            return Err(RuntimeError::NotMovable);
        }
        let key = &entry.key;
        let taken = (child.0.logical_parent_serial() != Some(target)
            && self.keys.contains_key(&(Some(target), key.clone())))
            || (home == target
                && self
                    .homes
                    .get(&(target, key.clone()))
                    .is_some_and(|moved| *moved != serial));
        if taken {
            let error = RuntimeError::DuplicateKey(key.clone());
            self.shared
                .record(crate::EventKind::Reparent, Some(serial), None, || {
                    crate::EventStatus::Failed(error.to_string())
                });
            return Err(error);
        }
        Ok(home)
    }

    /// Forgets which parent describes a component that is mounted elsewhere than
    /// among that parent's own children.
    pub(super) fn forget_home(&mut self, serial: u64) {
        if let Some(entry) = self.entries.get(&serial)
            && let Some(home) = entry.home
            && let std::collections::btree_map::Entry::Occupied(moved) =
                self.homes.entry((home, entry.key.clone()))
            && *moved.get() == serial
        {
            moved.remove();
        }
    }

    fn contains_detached(&self, serial: u64) -> bool {
        self.entries.get(&serial).is_some_and(|entry| {
            entry.node.detached.get()
                || entry
                    .children
                    .iter()
                    .any(|child| self.contains_detached(*child))
        })
    }
}
