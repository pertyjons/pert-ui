//! Mounting described trees.

use super::{Entry, Invalidation, Node, Runtime, RuntimeError, WidgetId};
use crate::Element;
use std::{ops::Bound, rc::Rc};

impl Runtime {
    /// Mounts an owned component tree with sibling-scoped stable keys.
    ///
    /// Keys/identity capacity are validated before callbacks. Mount callbacks run
    /// parent first; teardown runs children first in logical sibling order. If a mount
    /// callback panics, completed mounts are cleaned up before unwinding resumes.
    /// New handles never reuse a removed incarnation. No callbacks may panic during
    /// teardown. First update/layout is scheduled automatically.
    ///
    /// # Errors
    /// Nothing is mounted after an error: a runtime phase error (see
    /// [`Runtime`]); [`RuntimeError::EmptyKey`] for a key without a
    /// non-whitespace character anywhere in the tree;
    /// [`RuntimeError::EmptyExposedPartName`] for a blank exposed-part name;
    /// [`RuntimeError::DuplicateKey`] for siblings sharing a key or a root key
    /// already in use; the error a component's
    /// [`Component::check_description`](crate::Component::check_description)
    /// returns, conventionally [`RuntimeError::Layout`] with
    /// [`LayoutError::InvalidChild`](crate::LayoutError::InvalidChild); or
    /// [`RuntimeError::Exhausted`] when the tree needs more identities than
    /// remain.
    pub fn mount_tree(&mut self, element: Element) -> Result<WidgetId, RuntimeError> {
        self.mount_root(element, None)
    }

    /// Replaces one attached root in the selected primary window on the UI
    /// thread. Use this to start a fresh session even with the same root key.
    /// Use [`Self::reconcile_children`] to retain compatible children instead.
    ///
    /// Checks the incumbent identity before validating the entire description.
    /// Mount callbacks run before old-tree teardown. A rejected mount leaves
    /// the old tree and focus intact. On success the old IDs are stale, focus
    /// in that tree is released, and the fresh root comes last in mount order.
    /// Other roots survive. The next flush uses normal focus fallback.
    /// Cleanup errors follow [`Self::unmount`]. As with [`Self::mount_tree`],
    /// teardown callbacks must not panic.
    ///
    /// The transaction covers mounted structure, not application side effects
    /// or the first update and layout. Switch application ownership only after
    /// success. Reactive data is checked on update as for [`Self::mount_tree`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext};
    /// struct Document(&'static str);
    /// impl Component for Document {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let mut active = ui.mount_tree(Element::new("document", Document("Draft")))?;
    /// active = ui.replace_root(&active, Element::new("document", Document("New")))?;
    /// assert_eq!(ui.key(&active)?, "document");
    /// # Ok::<(), RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::ForeignRuntime`] or [`RuntimeError::Unmounted`]
    /// for an invalid incumbent, [`RuntimeError::NotReplaceableRoot`] for a
    /// child, drag preview, detached root or a different selected window,
    /// and the errors of [`Self::mount_tree`] for the phase and candidate.
    /// Only the incumbent's own root key may be reused.
    pub fn replace_root(
        &mut self,
        incumbent: &WidgetId,
        element: Element,
    ) -> Result<WidgetId, RuntimeError> {
        self.shared.writable()?;
        self.check(incumbent)?;
        if incumbent.0.logical_parent_serial().is_some()
            || incumbent.0.detached.get()
            || self.current_window() != self.primary_window()
            || self.window_of(incumbent)? != self.current_window()
            || self.drag_preview_root() == Some(incumbent.0.serial)
        {
            return Err(RuntimeError::NotReplaceableRoot);
        }
        self.mount_root(element, Some(incumbent.0.serial))
    }

    fn mount_root(
        &mut self,
        element: Element,
        incumbent: Option<u64>,
    ) -> Result<WidgetId, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Mount, None, "");
        self.shared.writable()?;
        self.admit(std::slice::from_ref(&element))
            .map_err(|refusal| refusal.error)?;
        // The candidate may claim the incumbent's key. Restore the old
        // mapping only on rollback. Teardown checks the mapped incarnation.
        let key = (None, element.key.clone());
        let existing = self.keys.get(&key).copied();
        if existing.is_some() && existing != incumbent {
            return Err(self.refuse_root_key(element.key));
        }
        let id = self.or_unmount(
            |ui| ui.mount_description(element, None),
            |ui| {
                if let Some(old) = existing {
                    ui.keys.insert(key, old);
                }
            },
        );
        if let Some(old) = incumbent {
            self.remove_subtree(old);
            #[cfg(debug_assertions)]
            self.refresh_validation();
        }
        self.apply_pending_workspace();
        Ok(id)
    }

    /// Reports a root whose key another root already has.
    fn refuse_root_key(&mut self, key: String) -> RuntimeError {
        #[cfg(debug_assertions)]
        if let Some(existing) = self.keys.get(&(None, key.clone())) {
            self.validator.duplicate(*existing, &key);
            self.refresh_validation();
        }
        let error = RuntimeError::DuplicateKey(key);
        self.shared.record(crate::EventKind::Mount, None, None, || {
            crate::EventStatus::Failed(error.to_string())
        });
        error
    }

    /// Runs `mount`. A mount callback that panics unmounts what `mount` has
    /// mounted, then runs `undo`, before the panic goes on.
    pub(super) fn or_unmount<T>(
        &mut self,
        mount: impl FnOnce(&mut Self) -> T,
        undo: impl FnOnce(&mut Self),
    ) -> T {
        let start = self.serial;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mount(self))) {
            Ok(mounted) => mounted,
            Err(panic) => {
                self.rollback_new(start);
                undo(self);
                std::panic::resume_unwind(panic)
            }
        }
    }

    fn rollback_new(&mut self, after: u64) {
        // An interrupted mount may not yet be linked into its parent's children.
        // Link the new ones before teardown, so that each parent goes last.
        let serials: Vec<_> = self
            .entries
            .range((Bound::Excluded(after), Bound::Unbounded))
            .map(|(id, _)| *id)
            .collect();
        for serial in &serials {
            if let Some(parent) = self.entries[serial]
                .node
                .logical_parent_serial()
                .filter(|id| *id > after)
                && let Some(entry) = self.entries.get_mut(&parent)
                && !entry.children.contains(serial)
            {
                entry.children.push(*serial);
            }
        }
        for serial in serials {
            self.remove_subtree(serial);
        }
    }

    /// Mounts an [admitted](Self::admit) description under `parent`, whose
    /// children it does not enter, and what it describes below itself.
    pub(super) fn mount_description(
        &mut self,
        mut element: Element,
        parent: Option<u64>,
    ) -> WidgetId {
        let owner = parent.map(|id| self.entries[&id].node.clone());
        let (window, visible) = match (&owner, parent) {
            (Some(owner), Some(parent)) => (owner.window(), self.shows_child(parent, &element.key)),
            _ => {
                let window = self.window.shared.clone();
                let visible = window.visible.get();
                (window, visible)
            }
        };
        // Admission counted the identities.
        let serial = self.serial + 1;
        let children = std::mem::take(&mut element.children);
        let detachable = std::mem::take(&mut element.detachable);
        let node = Rc::new(Node::new(
            serial,
            self.shared.clone(),
            window,
            owner.as_ref(),
            visible,
            detachable,
            element.component.retain_initial_children(),
        ));
        self.serial = serial;
        let mut entry = Entry::new(
            element,
            node.clone(),
            parent,
            self.shared.text_rendering.get(),
        );
        entry.component.mounted();
        self.keys.insert((parent, entry.key.clone()), serial);
        self.entries.insert(serial, entry);
        self.shared
            .nodes
            .borrow_mut()
            .insert(serial, Rc::downgrade(&node));
        self.structure_generation = self.structure_generation.wrapping_add(1);
        self.start_view_scale(serial);
        if !visible && let Some(entry) = self.entries.get_mut(&serial) {
            entry.component.visibility_changed(false);
        }
        #[cfg(debug_assertions)]
        self.validator.mounted();
        node.invalidate(Invalidation::Layout);
        self.shared
            .record(crate::EventKind::Mount, Some(serial), None, || {
                crate::EventStatus::Succeeded
            });
        for child in children {
            let child = self.mount_description(child, Some(serial)).0.serial;
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry.children.push(child);
            }
        }
        WidgetId(node)
    }
}
