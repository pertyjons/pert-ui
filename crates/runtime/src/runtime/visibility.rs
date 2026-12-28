//! Showing, hiding and unmounting components.

use super::{
    Entry, Invalidation, Node, Runtime, RuntimeError, WidgetId, native_windows::NativeWindowId,
};
use std::rc::Rc;

impl Runtime {
    /// Changes presentation visibility, retaining component state and subscriptions.
    ///
    /// Hidden dirtiness accumulates but never schedules evaluation. Hiding cancels
    /// edit ownership and deadlines. Showing schedules one layout/paint refresh
    /// with current binding values; a component may then resume live scheduling.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime, `Unmounted` for an
    /// unmounted ID, which every ID is after shutdown, and
    /// `WriteDuringDelivery` from inside a parameter delivery callback, such as
    /// a sink that holds the runtime in a shared cell.
    pub fn set_visible(&mut self, id: &WidgetId, visible: bool) -> Result<(), RuntimeError> {
        self.in_window(&self.window_of(id)?, |ui| {
            ui.set_visible_selected(id, visible)
        })
    }
    fn set_visible_selected(&mut self, id: &WidgetId, visible: bool) -> Result<(), RuntimeError> {
        let _timing = self.profile_target(id, crate::ProfileOperation::Visibility);
        id.0.local_visible.set(visible);
        let parent = id.0.presentation_parent_serial();
        let shown = parent.map_or_else(
            || self.window.shared.visible.get(),
            |parent| self.shows_child(parent, &self.entries[&id.0.serial].key),
        );
        self.refresh_visibility(id.0.serial, shown);
        if let Some(parent) = id.0.presentation_parent() {
            parent.invalidate(Invalidation::Layout);
        }
        #[cfg(debug_assertions)]
        self.refresh_validation();
        Ok(())
    }

    /// Whether `parent` is shown and shows its child `key`.
    pub(super) fn shows_child(&self, parent: u64, key: &str) -> bool {
        let parent = &self.entries[&parent];
        parent.node.visible.get() && parent.component.child_visible(key)
    }
    /// Follows a parent's answers about which of its children are shown.
    pub(super) fn refresh_child_visibility(&mut self, serial: u64) {
        for child in self.entries[&serial].children.clone() {
            let entry = &self.entries[&child];
            if !entry.node.detached.get() {
                let shown = self.shows_child(serial, &entry.key);
                self.refresh_visibility(child, shown);
            }
        }
    }
    /// Shows or hides `serial`, which its parent shows when `parent_shows` it,
    /// and what follows from that in its subtree. Hiding cancels the input the
    /// component takes part in.
    pub(super) fn refresh_visibility(&mut self, serial: u64, parent_shows: bool) {
        let Some(entry) = self.entries.get(&serial) else {
            return;
        };
        let node = entry.node.clone();
        let visible = parent_shows && node.local_visible.get();
        if node.visible.get() == visible {
            return;
        }
        if !visible {
            // A natively hidden (minimized or occluded) root only suspends its
            // presentation: an open modal session survives and is admitted
            // again when the root is shown.
            let suspended_modal = self.native_hiding
                && (entry.children.iter()).any(|child| self.is_modal_surface(*child));
            self.cancel_held_subtree(serial, crate::HeldCancellation::Unavailable);
            if !suspended_modal {
                self.defer_surface_dismissal(serial, crate::SurfaceDismissal::OwnerHidden);
            }
        }
        let hovered = node.hover_within.get();
        node.visible.set(visible);
        self.shared.source_visibility_dirty.set(true);
        if visible {
            node.invalidate(Invalidation::Layout);
        } else {
            node.invalidate_layout();
            self.withdraw(&node);
        }
        if let Some(entry) = self.entries.get_mut(&serial) {
            if !visible {
                // First, so that cancelling also ends a delay that this starts.
                if hovered {
                    let mut cx = crate::EventContext::new(&entry.node);
                    entry.component.hover_changed(&mut cx, false);
                }
                entry.cancel_input();
            }
            entry.component.visibility_changed(visible);
        }
        // A shown or hidden component changes what a still pointer is over.
        self.note_drag_layout_change();
        #[cfg(debug_assertions)]
        {
            if visible {
                self.validator.unmeasured(serial);
            }
            self.validator.flags(serial, visible, false);
        }
        self.window.shared.scene_dirty.set(true);
        self.shared
            .record(crate::EventKind::Visibility, Some(serial), None, || {
                crate::EventStatus::Succeeded
            });
        // A descendant's visibility depends only on its ancestors' and on
        // each parent's `child_visible` answer, which the parent's update
        // refreshes for its direct children. An unchanged node therefore
        // leaves its subtree unchanged, and the walk stops there.
        self.refresh_child_visibility(serial);
    }

    /// Takes a component that is hidden or unmounted out of what its window
    /// follows: focus, hover, help and scheduled work.
    fn withdraw(&mut self, node: &Rc<Node>) {
        let serial = node.serial;
        // Hidden help forgets its side, so showing it again picks one.
        self.window.help_sides.forget(serial);
        // An ancestor hidden with the focused component is not told later that
        // focus left it.
        self.window.focus_within.retain(|id| *id != serial);
        self.window.hover_within.retain(|id| *id != serial);
        node.hover_within.set(false);
        if let Some(target) = &self.window.pointer_target
            && target.0.serial == serial
        {
            self.window.pointer_target = None;
            self.window.shared.stack_hover_pending.set(true);
        }
        node.stop_deadline();
        self.window.shared.pending.borrow_mut().remove(&serial);
        self.drop_focus(node);
    }

    /// Recursively releases a mount and descendants, children before their parent.
    ///
    /// Teardown, including the dismissal of a transient surface the subtree owns,
    /// completes inside this call. Failed cleanup callbacks retain typed errors
    /// for later flushes on a surviving window, or the shutdown report; they
    /// keep a visible surviving window due until consumed and never retry
    /// the removed owner.
    /// [`Runtime::next_deadline`] reports work afterwards only for what survives:
    /// a remaining parent that must arrange its other children, or focus that was
    /// inside the subtree and has to be restored, or a retained cleanup error.
    ///
    /// # Errors
    /// Returns a runtime phase error (see [`Runtime`]), [`RuntimeError::ForeignRuntime`]
    /// for an ID of another runtime or [`RuntimeError::Unmounted`] for an
    /// already unmounted one. Its old identity remains invalid after another
    /// component is mounted using the same logical key.
    pub fn unmount(&mut self, id: &WidgetId) -> Result<(), RuntimeError> {
        let _timing = self.profile_target(id, crate::ProfileOperation::Unmount);
        self.shared.writable()?;
        self.check(id)?;
        let parent = id.0.logical_parent_serial();
        if let Some(parent) = parent.and_then(|parent| self.entries.get_mut(&parent)) {
            parent.release_child(id.0.serial);
        }
        self.remove_subtree(id.0.serial);
        #[cfg(debug_assertions)]
        self.refresh_validation();
        Ok(())
    }

    /// Unmounts `serial` and what it owns, in whichever windows present them.
    pub(super) fn remove_subtree(&mut self, serial: u64) {
        let Some(node) = self.entries.get(&serial).map(|e| e.node.clone()) else {
            return;
        };
        let previous = self.current_window();
        let window = NativeWindowId(node.window());
        // The root is retained until its last subtree cleanup completes.
        if let Err(error) = self.select_window(&window) {
            self.window.focus_errors.push_back(error);
            return;
        }
        let detached = node.detached.get();
        // A session in a window that is about to be retired ends first, while
        // its preview root can still be reached and unmounted.
        if detached && self.drag_in_window() {
            self.cancel_drag_infallibly();
        }
        self.remove_subtree_in_window(serial);
        if detached {
            let primary = self.primary_window();
            if let Err(error) = self.select_window(&primary) {
                self.window.focus_errors.push_back(error);
            }
            self.retire_window(&window);
        }
        self.restore_selection(&previous);
    }
    fn remove_subtree_in_window(&mut self, serial: u64) {
        let detached = |entry: &Entry| entry.node.detached.get();
        if self.entries.get(&serial).is_some_and(detached) {
            self.window.surfaces.clear();
        } else if self
            .window
            .surfaces
            .iter()
            .any(|surface| surface.root == serial || surface.owner == serial)
        {
            // Keep the surface record until `sync_surfaces` runs so focus
            // restores to `opener` before removing it.
            self.window.shared.layout_pending.set(true);
        }
        if self.shared.application_modal.get() == Some(serial) {
            self.shared.application_modal.set(None);
        }
        self.defer_surface_dismissal(serial, crate::SurfaceDismissal::OwnerRemoved);
        self.forget_home(serial);
        self.structure_generation = self.structure_generation.wrapping_add(1);
        let Some(mut entry) = self.entries.remove(&serial) else {
            return;
        };
        for child in std::mem::take(&mut entry.children) {
            self.remove_subtree(child);
        }
        self.remove_held_registration(serial);
        self.remove_scoped_commands(serial);
        self.shared.nodes.borrow_mut().remove(&serial);
        self.window.shared.scene_dirty.set(true);
        self.note_drag_layout_change();
        entry.node.mounted.set(false);
        self.withdraw(&entry.node);
        // A same-key replacement already owns the mapping at teardown.
        let key = (entry.node.logical_parent_serial(), entry.key.clone());
        if let std::collections::btree_map::Entry::Occupied(key) = self.keys.entry(key)
            && *key.get() == serial
        {
            key.remove();
        }
        #[cfg(debug_assertions)]
        {
            self.validator.remove(serial);
            let window = &self.window.shared;
            window.measure_changes.borrow_mut().remove(&serial);
        }
        entry.subscriptions.clear();
        entry.series.clear();
        entry.cancel_input();
        entry.component.unmounted();
        self.shared
            .record(crate::EventKind::Unmount, Some(serial), None, || {
                crate::EventStatus::Succeeded
            });
    }
}
