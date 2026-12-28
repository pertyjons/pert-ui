//! Arranging the children that a component presents as surfaces.

use super::Staged;
use crate::{
    Rect, RuntimeError, Size, SurfaceKind,
    layout::rect,
    runtime::{Runtime, geometry::Geometry, surfaces},
};

impl Runtime {
    /// Arranges a child that `owner` presents as a surface of `kind`.
    ///
    /// `placement` is where the owner's arrangement puts the child in the
    /// window; `anchor` is the owner's own geometry.
    pub(super) fn arrange_surface(
        &self,
        owner: u64,
        child: u64,
        kind: crate::SurfaceKind,
        placement: Rect,
        anchor: &Geometry,
        staged: &mut Vec<Staged>,
    ) -> Result<(), RuntimeError> {
        let bounds = anchor.bounds;
        let viewport = self.window.shared.viewport.get();
        let window = rect(0.0, 0.0, viewport.width(), viewport.height())?;
        let (surface, clip) = match kind {
            SurfaceKind::Dialog | SurfaceKind::ApplicationDialog => (window, window),
            SurfaceKind::ViewDialog => {
                let scope = bounds.intersection(anchor.children_clip);
                (scope, scope)
            }
            SurfaceKind::Notification => (surfaces::place_notification(placement, window)?, window),
            SurfaceKind::Submenu | SurfaceKind::ContextMenu => {
                let flip_from = (kind == SurfaceKind::Submenu).then_some(bounds);
                (surfaces::place_menu(placement, flip_from, window)?, window)
            }
            SurfaceKind::Popover => (surfaces::place_popover(bounds, placement, window)?, window),
            SurfaceKind::Tooltip => {
                return self.arrange_help(owner, child, placement, bounds, window, staged);
            }
        };
        self.arrange_node(child, surface, clip, staged)
    }

    /// Arranges help beside its owner, on the side the pointer chose.
    fn arrange_help(
        &self,
        owner: u64,
        child: u64,
        placement: Rect,
        bounds: Rect,
        window: Rect,
        staged: &mut Vec<Staged>,
    ) -> Result<(), RuntimeError> {
        let node = &self.entries[&owner].node;
        let [bx, by, _, _] = bounds.values();
        let [_, _, w, h] = placement.values();
        // Help anchors to the whole owner unless its arrangement named a part
        // of itself, such as the one button of a painted row the help
        // describes.
        let anchor = match node.help_anchor.get() {
            // In the owner's own pixels, not its content's: a view offset
            // moves its children, not its parts.
            Some(part) => {
                pert_ui_scene::map_rect(part, (f64::from(bx), f64::from(by)), node.scale.get())
                    .ok_or(crate::GeometryError::NonFinite)?
            }
            None => bounds,
        };
        // The side is chosen when help is first laid out after being shown,
        // from a pointer whose hit is the anchor or inside it, and the side it
        // took is kept while it fits.
        let kept = self.window.help_sides.borrow().get(&child).copied();
        let side = kept.unwrap_or_else(|| {
            let side = self.help_preferred(owner, anchor);
            if !self.window.help_rechosen.borrow_mut().remove(&child) {
                self.window
                    .help_chosen
                    .borrow_mut()
                    .push((child, owner, anchor, side));
            }
            side
        });
        // Runtime placement reads the gap for the owner, so a changed gap
        // arranges the owner and places help again.
        let gap = crate::MetricRole::TooltipGap;
        node.reads.arrange.metrics.add(gap.mask());
        let gap = self.metric(gap);
        let (surface, taken) = surfaces::place_help(
            anchor,
            Size::new(w, h)?,
            Size::new(window.width(), window.height())?,
            gap,
            side,
        )?;
        self.window.help_sides.borrow_mut().insert(child, taken);
        // A panel cut to fit must keep its hard minimum from painting outside
        // that allocation. Otherwise allow its outer shadow in the space up to
        // the anchor.
        let content_clip = surface.intersection(window);
        let shadow_clip = if surface.is_empty() || surface.height() < h || surface.width() < w {
            content_clip
        } else {
            taken.shadow_clip(anchor, window)?
        };
        self.arrange_with_shadow_clip(child, surface, content_clip, shadow_clip, staged)
    }

    /// The side tooltip help of `owner` at `bounds` prefers: from the pointer
    /// when its hit is the owner or inside it, otherwise north.
    fn help_preferred(&self, owner: u64, bounds: Rect) -> surfaces::HelpSide {
        let pointer = self.window.shared.pointer_position.get().filter(|point| {
            self.pointer_hit(*point)
                .is_some_and(|hit| self.descendant(hit, owner))
        });
        surfaces::HelpSide::preferred(bounds, pointer)
    }

    /// Checks the help sides this pass chose against its committed geometry:
    /// a sibling it moved over the pointer, or an anchor it moved away, leaves
    /// a side the pointer no longer chooses, which the next pass of the same
    /// flush chooses again, once.
    pub(super) fn recheck_help_sides(&self) {
        let chosen = std::mem::take(&mut *self.window.help_chosen.borrow_mut());
        for (child, owner, bounds, side) in chosen {
            let Some(entry) = self.entries.get(&owner) else {
                continue;
            };
            if self.help_preferred(owner, bounds) != side {
                self.window.help_sides.borrow_mut().remove(&child);
                self.window.help_rechosen.borrow_mut().insert(child);
                entry.node.invalidate_layout();
            }
        }
    }
}
