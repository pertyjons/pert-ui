//! The accumulated scale of nested views, and when content is prepared for it.

use super::{Entry, Invalidation, Node, Runtime, VIEW_SCALE_SETTLE};
use std::{
    rc::{Rc, Weak},
    time::Duration,
};

/// Keeps accumulated nested view scales strictly finite and positive so deep
/// `ViewTransform` nesting cannot underflow to `0.0` or overflow to infinity.
fn clamp_view_scale(scale: f32) -> f32 {
    if scale.is_nan() {
        1.0
    } else {
        scale.clamp(1.0 / 1_048_576.0, 1_048_576.0)
    }
}

/// The scale `entry` shows its children at when it is shown at `scale` itself.
fn content_scale(entry: &Entry, scale: f32) -> f32 {
    clamp_view_scale(scale * entry.component.child_transform().scale().get())
}

impl Runtime {
    /// The accumulated view scale `serial` receives from its presentation parent:
    /// 1 for a root, a detached view or a promoted surface, which leave every
    /// view transform.
    pub(super) fn inherited_scale(&self, serial: u64) -> f32 {
        let node = &self.entries[&serial].node;
        if node.detached.get() || self.surface_kind(serial).is_some() {
            return 1.0;
        }
        node.presentation_parent_serial()
            .and_then(|parent| self.entries.get(&parent))
            .map_or(1.0, |parent| parent.node.content_scale.get())
    }
    /// Gives a component being mounted the scale it is shown at.
    pub(super) fn start_view_scale(&self, serial: u64) {
        let scale = clamp_view_scale(self.inherited_scale(serial));
        let entry = &self.entries[&serial];
        entry.node.scale.set(scale);
        entry.node.prepared_scale.set(scale);
        entry.node.content_scale.set(content_scale(entry, scale));
    }
    /// Gives `serial` an accumulated view scale and carries the consequence down
    /// its subtree. A component whose scale changes prepares its text for another
    /// size, so its layout is invalidated; an unchanged one ends the walk.
    pub(super) fn apply_view_scale(&self, serial: u64, scale: f32) {
        let Some(entry) = self.entries.get(&serial) else {
            return;
        };
        let scale = clamp_view_scale(scale);
        let content = content_scale(entry, scale);
        if entry.node.scale.replace(scale) != scale {
            self.prepare_view_scale(&entry.node);
        }
        if entry.node.content_scale.replace(content) != content {
            self.pass_view_scale(entry);
        }
    }
    fn pass_view_scale(&self, entry: &Entry) {
        for child in &entry.children {
            self.apply_view_scale(*child, self.inherited_scale(*child));
        }
    }
    /// Prepares `node` for its changed view scale, or stretches its drawing when
    /// the change continues a zoom; see [`VIEW_SCALE_SETTLE`].
    fn prepare_view_scale(&self, node: &Rc<Node>) {
        let now = self.shared.now.get();
        let last = node.scale_changed.replace(Some(now));
        let continuing = last.is_some_and(|last| now > last && now - last < VIEW_SCALE_SETTLE);
        if !continuing {
            node.prepared_scale.set(node.scale.get());
            node.invalidate(Invalidation::Layout);
            return;
        }
        // Back at the scale it was prepared at, nothing is stretched; the list
        // may still hold it from an earlier step, which settling tolerates.
        if node.prepared_scale.get() == node.scale.get() {
            return;
        }
        let shared = &self.shared;
        if !node.stretched.replace(true) {
            shared.stretched.borrow_mut().push(Rc::downgrade(node));
        }
        let settle = now.saturating_add(VIEW_SCALE_SETTLE);
        let next = shared
            .scale_settle
            .get()
            .map_or(settle, |due| due.min(settle));
        shared.scale_settle.set(Some(next));
    }
    /// Prepares the components a continuous zoom stretched whose scale has
    /// rested for [`VIEW_SCALE_SETTLE`], and schedules the rest.
    pub(super) fn settle_view_scale(&self, now: Duration) {
        let shared = &self.shared;
        if !shared.scale_settle.get().is_some_and(|due| due <= now) {
            return;
        }
        let stretched = std::mem::take(&mut *shared.stretched.borrow_mut());
        let mut waiting = Vec::new();
        let mut next: Option<Duration> = None;
        for node in stretched.iter().filter_map(Weak::upgrade) {
            if !node.mounted.get() || node.prepared_scale.get() == node.scale.get() {
                node.stretched.set(false);
                continue;
            }
            let due = node
                .scale_changed
                .get()
                .map_or(now, |changed| changed.saturating_add(VIEW_SCALE_SETTLE));
            if due <= now {
                node.stretched.set(false);
                node.prepared_scale.set(node.scale.get());
                node.invalidate(Invalidation::Layout);
            } else {
                next = Some(next.map_or(due, |next| next.min(due)));
                waiting.push(Rc::downgrade(&node));
            }
        }
        *shared.stretched.borrow_mut() = waiting;
        shared.scale_settle.set(next);
    }
    /// Notices a changed `Component::child_transform` scale after an update,
    /// and a child that its parent started or stopped promoting to a surface,
    /// which enters or leaves the view transform without any scale changing.
    pub(super) fn sync_view_scale(&self, serial: u64) {
        let Some(entry) = self.entries.get(&serial) else {
            return;
        };
        self.apply_view_scale(serial, entry.node.scale.get());
        // Outside every view there is nothing a promotion could change.
        if entry.node.content_scale.get() != 1.0 {
            self.pass_view_scale(entry);
        }
    }
}
