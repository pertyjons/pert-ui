//! What components read of the values they all share: measurements, fonts,
//! colors, surface recipes and the like, and who to tell when one changes.

use super::{Invalidation, Node, Shared};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

/// The roles that something read, a bit each.
#[derive(Debug, Default)]
pub(crate) struct Roles(Cell<u64>);
impl Roles {
    pub(crate) fn add(&self, mask: u64) {
        self.0.set(self.0.get() | mask);
    }
    pub(crate) fn has(&self, mask: u64) -> bool {
        self.0.get() & mask != 0
    }
    #[cfg(test)]
    pub(crate) fn mask(&self) -> u64 {
        self.0.get()
    }
}

/// The reads of one layout callback.
#[derive(Debug, Default)]
pub(crate) struct LayoutReads {
    pub(crate) metrics: Roles,
    pub(crate) fonts: Roles,
}
impl LayoutReads {
    pub(super) fn clear(&self) {
        self.metrics.0.set(0);
        self.fonts.0.set(0);
    }
}

/// The reads of a component's last update.
#[derive(Debug, Default)]
pub(super) struct UpdateReads {
    pub(super) motion: Cell<bool>,
    pub(super) viewport: Cell<bool>,
    pub(super) focus: Cell<bool>,
    pub(super) hover: Cell<bool>,
}
impl UpdateReads {
    pub(super) fn clear(&self) {
        for read in [&self.motion, &self.viewport, &self.focus, &self.hover] {
            read.set(false);
        }
    }
}

/// The reads of a component's retained drawing.
#[derive(Debug, Default)]
pub(crate) struct PaintReads {
    pub(crate) metrics: Roles,
    pub(crate) fonts: Roles,
    pub(crate) colors: Roles,
    pub(crate) paints: Roles,
    pub(crate) focus: Cell<bool>,
    pub(crate) viewport: Cell<bool>,
}

/// Everything a component read, by the callback that read it. Each part but the
/// measurements' is replaced when its callback runs again.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    pub(super) limits: LayoutReads,
    /// Kept until the layout is invalidated: these are the reads of every
    /// retained measurement, and of an evicted one that an ancestor's retained
    /// result may have been computed from.
    pub(super) measure: LayoutReads,
    pub(super) arrange: LayoutReads,
    /// Whether a retained measurement or arrangement read the window extent.
    pub(crate) layout_viewport: Cell<bool>,
    pub(super) update: UpdateReads,
    pub(super) paint: RefCell<PaintReads>,
}
impl Reads {
    /// What to refresh when `changed` metrics, or fonts, got a new value.
    pub(super) fn affected(
        &self,
        layout: fn(&LayoutReads) -> &Roles,
        paint: fn(&PaintReads) -> &Roles,
        changed: u64,
    ) -> Option<Invalidation> {
        let passes = [&self.limits, &self.measure, &self.arrange];
        if passes.iter().any(|pass| layout(pass).has(changed)) {
            Some(Invalidation::Layout)
        } else {
            paint(&self.paint.borrow())
                .has(changed)
                .then_some(Invalidation::Paint)
        }
    }
}

impl Shared {
    /// Invalidates the mounted components as `judge` says.
    ///
    /// Every component is judged before any is invalidated: a layout
    /// invalidation clears the measurement reads of the component and its
    /// ancestors, which would otherwise hide an ancestor's own reads.
    pub(super) fn invalidate_readers(&self, judge: impl Fn(&Rc<Node>) -> Option<Invalidation>) {
        let readers = self.nodes.borrow();
        let invalidated: Vec<_> = readers
            .values()
            .filter_map(Weak::upgrade)
            .filter_map(|node| judge(&node).map(|kind| (node, kind)))
            .collect();
        drop(readers);
        for (node, kind) in invalidated {
            node.invalidate(kind);
        }
    }
    /// [`Self::invalidate_readers`] after a change that people see content move
    /// by, which ends the gestures on what it moves.
    pub(super) fn invalidate_moved(&self, judge: impl Fn(&Reads) -> Option<Invalidation>) {
        self.invalidate_readers(|node| {
            let kind = judge(&node.reads);
            if kind == Some(Invalidation::Layout) && node.visible.get() {
                node.window().theme_geometry_change.set(true);
            }
            kind
        });
    }
}
