//! The orders in which a window's components are drawn, composed and navigated.

use super::{Phase, Runtime, native_windows::WindowShared};

/// What an order of components is for.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Purpose {
    /// Everything shown, in the order it is drawn.
    Drawing,
    /// The drawing order without the components an empty clip removes entirely.
    Composition,
    /// The order keyboard focus moves in, which raising a component leaves alone.
    Navigation,
}

/// A walk over a window's presentation trees. Every component comes twice,
/// before and after its children: for what it draws below and above them.
struct Walk<'a> {
    runtime: &'a Runtime,
    purpose: Purpose,
    order: Vec<(u64, bool)>,
    /// Surface roots, which come after the ordinary content.
    surfaces: Vec<u64>,
}

impl Walk<'_> {
    fn visit(&mut self, serial: u64) {
        let runtime = self.runtime;
        let entry = &runtime.entries[&serial];
        if !entry.node.visible.get() {
            return;
        }
        // An empty clip is the component's own allocation intersected with
        // its ancestors', so it removes that component's drawing without
        // saying anything about a child that its parent does not clip.
        // Keep non-opaque components in composition order even when they
        // are not themselves drawn (e.g. non-clipping opacity wrappers such
        // as PreviewRoot) so compose opens and closes their opacity layer
        // around their descendants.
        let drawn = self.purpose != Purpose::Composition
            || entry.node.is_presented()
            || !entry.component.opacity().is_opaque();
        if drawn {
            self.order.push((serial, false));
        }
        // Ordinary parents use their logical child slice without allocating.
        // Stacking parents retain raised recency within each priority tier.
        let mut sorted = Vec::new();
        let children = if self.purpose != Purpose::Navigation && entry.component.stacks_children() {
            let raised = &entry.raised_children;
            let resting = entry.children.iter().filter(|id| !raised.contains(id));
            sorted.extend(resting.chain(raised).copied());
            sorted.sort_by_key(|id| {
                let key = &runtime.entries[id].key;
                entry.component.child_stacking_priority(key)
            });
            &sorted
        } else {
            &entry.children
        };
        for &child in children {
            let child_entry = &runtime.entries[&child];
            if child_entry.node.detached.get() {
                continue;
            }
            // This parent owns the child, so its own answer is the child's
            // surface kind; `surface_kind` would look both entries up again.
            if entry.component.child_surface(&child_entry.key).is_some() {
                self.surfaces.push(child);
            } else {
                self.visit(child);
            }
        }
        if drawn {
            self.order.push((serial, true));
        }
    }
}

/// The components of an order, each once.
fn once(order: Vec<(u64, bool)>) -> Vec<u64> {
    order
        .into_iter()
        .filter_map(|(id, foreground)| (!foreground).then_some(id))
        .collect()
}

impl Runtime {
    /// The roots a window presents, in mount order.
    pub(super) fn root_order_in(&self, window: &WindowShared) -> Vec<u64> {
        self.entries
            .iter()
            .filter(|(_, entry)| {
                entry.node.presentation_parent_serial().is_none() && entry.node.in_window(window)
            })
            .map(|(id, _)| *id)
            .collect()
    }
    pub(super) fn root_order(&self) -> Vec<u64> {
        self.root_order_in(&self.window.shared)
    }
    pub(super) fn paint_order(&self) -> Vec<u64> {
        once(self.drawing_order())
    }
    pub(super) fn navigation_order(&self) -> Vec<u64> {
        once(self.order_in(&self.window.shared, Purpose::Navigation))
    }
    pub(super) fn drawing_order(&self) -> Vec<(u64, bool)> {
        self.drawing_order_in(&self.window.shared)
    }
    pub(super) fn drawing_order_in(&self, window: &WindowShared) -> Vec<(u64, bool)> {
        self.order_in(window, Purpose::Drawing)
    }
    /// Drawing order without the components an empty clip removes entirely,
    /// except non-opaque components (which remain in order so scene composition
    /// opens and closes their group opacity layer around unclipped descendants).
    ///
    /// Composition would translate and clip every command of a scrolled-out
    /// component only to discard it, so a dense collection costs a scene
    /// proportional to what is on screen instead of to what is mounted.
    /// `needs_paint` checks presentation alongside `paint_dirty` and tracks
    /// opacity transitions via `scene_dirty`, so scrolled-out components stay
    /// out of composition order without looping frames.
    pub(super) fn composition_order(&self) -> Vec<(u64, bool)> {
        self.order_in(&self.window.shared, Purpose::Composition)
    }

    fn order_in(&self, window: &WindowShared, purpose: Purpose) -> Vec<(u64, bool)> {
        let _guard = self.shared.enter(Phase::Inspect);
        let mut walk = Walk {
            runtime: self,
            purpose,
            order: Vec::with_capacity(self.entries.len() * 2),
            surfaces: Vec::new(),
        };
        let preview = self.drag_preview_root();
        let roots = self.root_order_in(window);
        for root in roots.iter().filter(|root| Some(**root) != preview) {
            walk.visit(*root);
        }
        // Modal surfaces come above the others.
        while !walk.surfaces.is_empty() {
            let index = walk
                .surfaces
                .iter()
                .position(|id| !self.is_modal_surface(*id))
                .unwrap_or(0);
            let root = walk.surfaces.remove(index);
            walk.visit(root);
        }
        // A drag preview draws above every view and surface, and is absent from
        // keyboard navigation.
        if purpose != Purpose::Navigation
            && let Some(preview) = preview.filter(|root| roots.contains(root))
        {
            walk.visit(preview);
        }
        walk.order
    }

    /// Whether the presentation parent of `serial` raises its children.
    pub(super) fn stacked_child(&self, serial: u64) -> bool {
        self.presentation_parent_of(serial)
            .is_some_and(|parent| self.entries[&parent].component.stacks_children())
    }

    /// Raises `serial`, and what presents it, above their stacked siblings.
    pub(super) fn raise_ancestors(&mut self, mut serial: u64) {
        while let Some(parent) = self.presentation_parent_of(serial) {
            if let Some(entry) = self.entries.get_mut(&parent)
                && entry.component.stacks_children()
                && entry.raised_children.last() != Some(&serial)
            {
                entry.raised_children.retain(|id| *id != serial);
                entry.raised_children.push(serial);
                self.note_drag_layout_change();
                self.window.shared.stack_hover_pending.set(true);
                self.window.shared.scene_dirty.set(true);
            }
            serial = parent;
        }
    }
}
