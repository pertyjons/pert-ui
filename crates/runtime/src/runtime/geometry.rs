//! Where layout put a component, and the way between window and local pixels.

use super::Node;
use crate::{Point, Rect, Size};

/// Where the last successful layout put a component.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Geometry {
    /// The allocation in the window.
    pub(crate) bounds: Rect,
    /// The same allocation in the component's own local pixels, which differ
    /// from the window's by `scale`.
    pub(crate) size: Size,
    pub(crate) clip: Rect,
    pub(crate) inherited_clip: Rect,
    pub(crate) children_clip: Rect,
    /// The accumulated view scale the rest was computed at. The node's own
    /// scale can change before a layout commits it.
    pub(crate) scale: f32,
    /// The component's `child_transform` offset as of its last arrangement.
    pub(crate) view_offset: Point,
    /// The serial of the window laid out. A move to another window changes the
    /// node's window at once, and the geometry stays the source's until the
    /// destination's layout commits it.
    pub(crate) window: u64,
}

impl Geometry {
    /// What the window shows of `local`, a rectangle in the component's own
    /// local pixels, or `None` when nothing of it is visible.
    pub(super) fn shown(&self, local: Rect) -> Option<[f32; 4]> {
        let [x, y, w, h] = local.values().map(f64::from);
        let [clip_x, clip_y, clip_w, clip_h] = self.clip.values().map(f64::from);
        let scale = f64::from(self.scale);
        let left = f64::from(self.bounds.x()) + scale * x;
        let top = f64::from(self.bounds.y()) + scale * y;
        let (right, bottom) = (left + scale * w, top + scale * h);
        let (left, top) = (left.max(clip_x), top.max(clip_y));
        let right = right.min(clip_x + clip_w);
        let bottom = bottom.min(clip_y + clip_h);
        let shown = [left, top, right - left, bottom - top].map(|value| value as f32);
        let finite = shown.iter().all(|value| value.is_finite());
        (finite && shown[2] > 0.0 && shown[3] > 0.0).then_some(shown)
    }
}

impl Node {
    /// The allocation in the window.
    pub(crate) fn bounds(&self) -> Option<Rect> {
        Some(self.geometry.get()?.bounds)
    }
    /// The allocation in this component's own local pixels.
    pub(crate) fn size(&self) -> Option<Size> {
        Some(self.geometry.get()?.size)
    }
    pub(crate) fn clip(&self) -> Option<Rect> {
        Some(self.geometry.get()?.clip)
    }
    /// The geometry, when it was laid out in the window this node is now in:
    /// `None` before the first layout, and after a move to another window until
    /// a layout there commits the node.
    pub(crate) fn committed_geometry(&self) -> Option<Geometry> {
        self.geometry
            .get()
            .filter(|geometry| geometry.window == self.window().serial)
    }
    /// Whether layout left any of the component inside its clip.
    pub(super) fn has_area(&self) -> bool {
        self.clip().is_some_and(|clip| !clip.is_empty())
    }
    /// Whether the visible part of the component contains the window-logical
    /// `point`.
    pub(super) fn covers(&self, point: Point) -> bool {
        self.clip().is_some_and(|clip| clip.contains(point))
    }
    /// Whether anything of the component can be on screen.
    pub(crate) fn is_presented(&self) -> bool {
        self.visible.get()
            && self.window().visible.get()
            && !self.clip().is_some_and(Rect::is_empty)
    }
    /// The scale of the last layout, or the current one before the first.
    #[cfg(debug_assertions)]
    fn laid_out_scale(&self) -> f64 {
        f64::from(
            self.geometry
                .get()
                .map_or(self.scale.get(), |geometry| geometry.scale),
        )
    }
    /// The width and height this node was last measured at, in window pixels at
    /// its committed scale, for development validation's fixed-size checks. It
    /// is multiplied in `f64`, so a valid measurement times a valid scale
    /// stays finite.
    #[cfg(debug_assertions)]
    pub(crate) fn measured_extent(&self) -> Option<[f64; 2]> {
        let size = self.measured.get().latest()?;
        let scale = self.laid_out_scale();
        Some([size.width(), size.height()].map(|extent| f64::from(extent) * scale))
    }
    /// The fixed slot its parent last placed it into with
    /// [`ArrangeContext::place_fixed_slot`](crate::ArrangeContext::place_fixed_slot):
    /// the fixed axis and its extent, in window pixels like
    /// [`Self::measured_extent`].
    #[cfg(debug_assertions)]
    pub(crate) fn slot_extent(&self) -> Option<(crate::Orientation, f64)> {
        let placement = self.placement.get()?;
        let axis = placement.fixed?;
        let extent = match axis {
            crate::Orientation::Vertical => placement.rect.height(),
            crate::Orientation::Horizontal => placement.rect.width(),
        };
        Some((axis, f64::from(extent) * self.laid_out_scale()))
    }
    /// Physical pixels per local logical pixel at which this component's
    /// coverage is prepared: the window's effective scale times the accumulated
    /// view scale. When a view magnifies, the cap is the greater of the window
    /// scale and [`Viewport::MAX_VIEW_RASTER_SCALE`](crate::Viewport::MAX_VIEW_RASTER_SCALE), preserving a denser window.
    pub(crate) fn raster_scale(&self) -> f64 {
        crate::Viewport::raster_scale(
            self.window().viewport.get().scale(),
            self.prepared_scale.get(),
        )
    }
    /// Maps a window-logical point into this component's local space.
    pub(super) fn window_to_local(&self, point: Point) -> Option<Point> {
        localize(point, self.bounds()?, self.scale.get())
    }
    /// Maps a window-logical point into this component's local space at the
    /// scale of its last layout in its current window, or `None` if no layout
    /// has committed this node there yet.
    pub(super) fn committed_window_to_local(&self, point: Point) -> Option<Point> {
        let geometry = self.committed_geometry()?;
        localize(point, geometry.bounds, geometry.scale)
    }
}

/// The local point of a component that shows `scale` at `bounds`.
fn localize(point: Point, bounds: Rect, scale: f32) -> Option<Point> {
    let local = |point: f32, origin: f32| {
        ((f64::from(point) - f64::from(origin)) / f64::from(scale)) as f32
    };
    Point::new(local(point.x(), bounds.x()), local(point.y(), bounds.y())).ok()
}
