//! Geometry for direct manipulation. All coordinates in a query share one space.
use crate::virtual_list::{AUTOSCROLL_INTERVAL, AUTOSCROLL_STEP, AUTOSCROLL_ZONE};
use crate::{CursorIcon, GeometryError, Length, Point, Rect, Size, SizeLimits};
use std::time::Duration;

/// Independent alignment guides chosen for a moving anchor in logical pixels.
/// An absent coordinate leaves that axis free. Draw a vertical line for
/// [`Self::x`] and a horizontal one for [`Self::y`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Length, Point, SnapGuides};
/// let anchor = Point::from_i16(21, 32);
/// let guides = SnapGuides::nearest(anchor, [Point::from_i16(20, 90),
///     Point::from_i16(50, 30)], Length::from(3));
/// assert_eq!(guides.apply(anchor), Point::from_i16(20, 30));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapGuides {
    x: Option<f32>,
    y: Option<f32>,
}
impl SnapGuides {
    /// Finds the nearest candidate on each axis within the inclusive tolerance.
    /// Ties keep the first candidate. Pass positions in view space for a
    /// constant on-screen tolerance. Linear time and constant extra space.
    #[must_use]
    pub fn nearest(
        anchor: Point,
        candidates: impl IntoIterator<Item = Point>,
        tolerance: Length,
    ) -> Self {
        let mut result = Self::default();
        let consider = |best: &mut Option<f32>, origin: f32, value: f32| {
            let distance = |v: f32| (f64::from(v) - f64::from(origin)).abs();
            let d = distance(value);
            if d <= f64::from(tolerance.get()) && best.is_none_or(|old| d < distance(old)) {
                *best = Some(value);
            }
        };
        for candidate in candidates {
            consider(&mut result.x, anchor.x(), candidate.x());
            consider(&mut result.y, anchor.y(), candidate.y());
        }
        result
    }
    /// Horizontal position of the vertical guide, if any.
    #[must_use]
    pub const fn x(self) -> Option<f32> {
        self.x
    }
    /// Vertical position of the horizontal guide, if any.
    #[must_use]
    pub const fn y(self) -> Option<f32> {
        self.y
    }
    /// Replaces only the coordinates with a matching guide.
    #[must_use]
    pub fn apply(self, anchor: Point) -> Point {
        // Each coordinate came from a finite Point.
        Point::new(self.x.unwrap_or(anchor.x()), self.y.unwrap_or(anchor.y())).unwrap_or(anchor)
    }
}

/// A rectangular selection's resize handles. Pick in view space, then apply
/// the pointer displacement in document space to the original bounds.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Length,Point,Rect,ResizeHandle,Size,SizeLimits};
/// let bounds = Rect::new(0.0,0.0,40.0,20.0)?;
/// let handle = ResizeHandle::pick(bounds, Point::from_i16(39,19), Length::from(4))?;
/// let limits = SizeLimits::at_least(Size::from([10,10]));
/// let next = handle.unwrap().resize(bounds, Point::from_i16(5,-15), limits)?;
/// assert_eq!(next.values(), [0.0,0.0,45.0,10.0]);
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResizeHandle {
    /// Upper left corner.
    TopLeft,
    /// Upper right corner.
    TopRight,
    /// Lower right corner.
    BottomRight,
    /// Lower left corner.
    BottomLeft,
    /// Top edge midpoint.
    Top,
    /// Right edge midpoint.
    Right,
    /// Bottom edge midpoint.
    Bottom,
    /// Left edge midpoint.
    Left,
}

impl ResizeHandle {
    /// Cursor for this handle on an axis-aligned rectangle in view space.
    /// Use the picked handle on hover and retain it throughout a captured resize.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{CursorIcon, ResizeHandle};
    /// assert_eq!(ResizeHandle::TopRight.cursor_icon(), CursorIcon::ResizeAntiDiagonal);
    /// ```
    #[must_use]
    pub const fn cursor_icon(self) -> CursorIcon {
        match self {
            Self::Left | Self::Right => CursorIcon::ResizeHorizontal,
            Self::Top | Self::Bottom => CursorIcon::ResizeVertical,
            Self::TopLeft | Self::BottomRight => CursorIcon::ResizeDiagonal,
            Self::TopRight | Self::BottomLeft => CursorIcon::ResizeAntiDiagonal,
        }
    }

    /// Clockwise corners followed by clockwise edge midpoints, in pick priority order.
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomRight,
        Self::BottomLeft,
        Self::Top,
        Self::Right,
        Self::Bottom,
        Self::Left,
    ];

    fn direction(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (-1., -1.),
            Self::TopRight => (1., -1.),
            Self::BottomRight => (1., 1.),
            Self::BottomLeft => (-1., 1.),
            Self::Top => (0., -1.),
            Self::Right => (1., 0.),
            Self::Bottom => (0., 1.),
            Self::Left => (-1., 0.),
        }
    }

    /// The centre of this handle on the supplied bounds.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] if the position overflows.
    pub fn position(self, bounds: Rect) -> Result<Point, GeometryError> {
        let (u, v) = self.direction();
        let [x, y, w, h] = bounds.values();
        Point::new(x + w * ((u + 1.) * 0.5), y + h * ((v + 1.) * 0.5))
    }

    /// Finds the nearest handle within a circular hit radius, including the
    /// boundary. Equal distances choose the first handle in [`Self::ALL`].
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] if a handle position overflows.
    pub fn pick(bounds: Rect, at: Point, radius: Length) -> Result<Option<Self>, GeometryError> {
        let mut best = None;
        let mut limit = f64::from(radius.get());
        for handle in Self::ALL {
            let p = handle.position(bounds)?;
            let d =
                (f64::from(p.x()) - f64::from(at.x())).hypot(f64::from(p.y()) - f64::from(at.y()));
            if d < limit || (best.is_none() && d == limit) {
                best = Some(handle);
                limit = d;
            }
        }
        Ok(best)
    }

    /// Moves the grabbed edges by the total displacement since press,
    /// keeping opposite edges fixed. Crossing an opposite edge stops at the
    /// minimum size. Limits apply only to dimensions being resized,
    /// even for zero displacement when the original size is outside the limits.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] on arithmetic overflow.
    pub fn resize(
        self,
        bounds: Rect,
        delta: Point,
        limits: SizeLimits,
    ) -> Result<Rect, GeometryError> {
        let (u, v) = self.direction();
        let [x, y, w, h] = bounds.values();
        // A bounded axis can still have a representable result when the
        // unconstrained sum overflows. Keep overflow visible on unbounded axes.
        let maximum = limits.maximum();
        let size = limits.constrain(Size::new(
            (w + u * delta.x())
                .max(0.)
                .min(maximum.width().unwrap_or(f32::INFINITY)),
            (h + v * delta.y())
                .max(0.)
                .min(maximum.height().unwrap_or(f32::INFINITY)),
        )?);
        Rect::new(
            if u < 0. { x + (w - size.width()) } else { x },
            if v < 0. { y + (h - size.height()) } else { y },
            if u == 0. { w } else { size.width() },
            if v == 0. { h } else { size.height() },
        )
    }
}

pub(crate) fn edge_step(along: f32, main: f32) -> f32 {
    let zone = AUTOSCROLL_ZONE.min(main / 3.0);
    if zone <= 0.0 {
        return 0.0;
    }
    let depth = if along < zone {
        -(zone - along.max(0.0)) / zone
    } else if along > main - zone {
        (along.min(main) - (main - zone)) / zone
    } else {
        0.0
    };
    depth * AUTOSCROLL_STEP
}

/// Scroll request for one timer tick during a captured gesture.
/// Positive coordinates advance toward the right and bottom. The owner
/// clamps its scroll position, refreshes the drag anchor mapping and arms
/// another tick only while scrolling can continue. Cancel on release or
/// input cancellation. This value owns no timer or capture.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{EdgeScroll,Point,Size};
/// let step = EdgeScroll::at(Point::from_i16(101,50),Size::from([100,100]));
/// assert!(step.unwrap().delta().x()>0.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeScroll(Point);
impl EdgeScroll {
    /// Delay between steps, matching collection drag scrolling.
    pub const INTERVAL: Duration = AUTOSCROLL_INTERVAL;

    /// Samples a local pointer against a viewport starting at the origin.
    /// Each edge zone is 24 logical pixels or a third of that axis, whichever
    /// is smaller. Speed grows linearly to 12 pixels per step at and beyond
    /// the edge. Returns `None` in the interior or when either viewport extent is zero.
    #[must_use]
    pub fn at(local: Point, size: Size) -> Option<Self> {
        if size.width() == 0. || size.height() == 0. {
            return None;
        }
        let delta = Point::new(
            edge_step(local.x(), size.width()),
            edge_step(local.y(), size.height()),
        )
        .ok()?;
        (delta != Point::ZERO).then_some(Self(delta))
    }
    /// Requested scroll displacement in logical pixels.
    #[must_use]
    pub const fn delta(self) -> Point {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapping_is_independent_inclusive_and_stable() {
        let p = Point::from_i16;
        let guides = SnapGuides::nearest(p(5, 6), [p(3, 10), p(7, 11)], Length::from(2));
        assert_eq!(guides.apply(p(5, 6)), p(3, 6));
        assert_eq!(guides.y(), None);
        assert_eq!(
            SnapGuides::nearest(p(1, 1), [], Length::from(4)),
            SnapGuides::default()
        );
    }

    #[test]
    fn bounded_resize_clamps_before_validating_the_result() {
        let bounds = Rect::new(0., 0., f32::MAX, 10.).unwrap();
        let delta = Point::new(f32::MAX, 0.).unwrap();
        let fixed = SizeLimits::exact(Size::from([40, 40]));
        assert_eq!(
            ResizeHandle::Right
                .resize(bounds, delta, fixed)
                .unwrap()
                .width(),
            40.
        );
        assert!(
            ResizeHandle::Right
                .resize(bounds, delta, SizeLimits::at_least(Size::ZERO))
                .is_err()
        );
    }

    #[test]
    fn each_handle_picks_and_resizes_from_the_original() {
        let r = Rect::new(1., 2., 50., 20.).unwrap();
        let limits = SizeLimits::at_least(Size::from([5, 5]));
        assert_eq!(
            ResizeHandle::pick(r, Point::from_i16(26, 12), Length::from(2)),
            Ok(None)
        );
        assert_eq!(
            ResizeHandle::pick(r, Point::from_i16(26, 4), Length::from(2)),
            Ok(Some(ResizeHandle::Top))
        );
        let fixed = SizeLimits::exact(Size::from([40, 40]));
        assert_eq!(
            ResizeHandle::Left
                .resize(r, Point::ZERO, fixed)
                .unwrap()
                .values(),
            [11., 2., 40., 20.]
        );
        for h in ResizeHandle::ALL {
            let at = h.position(r).unwrap();
            assert_eq!(ResizeHandle::pick(r, at, Length::from(3)), Ok(Some(h)));
            let moved = h.resize(r, Point::from_i16(4, 3), limits).unwrap();
            let (x, y) = h.direction();
            assert_eq!(
                h.position(moved),
                at.offset(if x == 0. { 0. } else { 4. }, if y == 0. { 0. } else { 3. })
            );
        }
        let tiny = ResizeHandle::TopLeft
            .resize(r, Point::from_i16(100, 100), limits)
            .unwrap();
        assert_eq!(tiny.values(), [46., 17., 5., 5.]);
        assert_eq!(
            ResizeHandle::pick(Rect::from_size(Size::ZERO), Point::ZERO, Length::from(1)),
            Ok(Some(ResizeHandle::TopLeft))
        );
    }

    #[test]
    fn edge_steps_ramp_on_both_axes_and_stop_in_the_middle() {
        let p = Point::from_i16;
        let s = Size::from([100, 30]);
        assert_eq!(EdgeScroll::at(p(50, 15), s), None);
        assert_eq!(EdgeScroll::at(p(12, 40), s).unwrap().delta(), p(-6, 12));
        assert_eq!(EdgeScroll::at(p(-5, 5), s).unwrap().delta(), p(-12, -6));
        assert_eq!(EdgeScroll::at(p(1, 1), Size::ZERO), None);
    }
}
