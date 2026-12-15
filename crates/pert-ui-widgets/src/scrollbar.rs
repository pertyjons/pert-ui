//! The one overlay scrollbar geometry, shared by scroll areas and text editors.
//!
//! Scroll areas and multiline fields present the same bar, so they derive it here
//! instead of each repeating the lane, thumb and travel arithmetic. The extents
//! are the theme's scrollbar metrics, so the bar follows density like every other
//! control extent.
use crate::{Color, ColorRole, MeasureContext, MetricRole, Painter, Point, Rect, ThemeMetrics};

/// The thumb's color: translucent at rest, more opaque while the pointer is
/// over its bar or dragging it, so the bar shows that it can be dragged.
fn thumb_color(painter: &Painter, active: bool) -> Color {
    painter.color(if active {
        ColorRole::ScrollbarThumbHover
    } else {
        ColorRole::ScrollbarThumb
    })
}

/// The bar's theme extents in logical pixels, as read during arrangement.
///
/// Input and hit testing have no metric access, so a component reads these once
/// per arrangement and retains them beside its other arranged geometry; painting
/// uses the same retained values, which keeps what is drawn and what is hit
/// identical. Reading through the context registers the metric dependency, so a
/// density change arranges the component again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarMetrics {
    /// [`MetricRole::ScrollbarLane`].
    pub(crate) lane: f32,
    /// [`MetricRole::ScrollbarThumb`].
    pub(crate) thumb: f32,
    /// [`MetricRole::ScrollbarMinimumThumb`].
    pub(crate) minimum_thumb: f32,
}
impl ScrollbarMetrics {
    const fn of(metrics: &ThemeMetrics) -> Self {
        Self {
            lane: metrics.metric(MetricRole::ScrollbarLane),
            thumb: metrics.metric(MetricRole::ScrollbarThumb),
            minimum_thumb: metrics.metric(MetricRole::ScrollbarMinimumThumb),
        }
    }
    /// Lane width in logical pixels for reserving a crossing bar.
    #[must_use]
    pub const fn lane(self) -> f32 {
        self.lane
    }
    /// The Standard-density defaults, held until the first arrangement.
    pub const STANDARD: Self = Self::of(&ThemeMetrics::for_density(crate::Density::Standard));
    /// Reads all scrollbar metrics and subscribes the layout to their changes.
    pub fn read(cx: &MeasureContext<'_>) -> Self {
        Self {
            lane: cx.metric(MetricRole::ScrollbarLane),
            thumb: cx.metric(MetricRole::ScrollbarThumb),
            minimum_thumb: cx.metric(MetricRole::ScrollbarMinimumThumb),
        }
    }
}

/// One axis's bar: the track lane, the thumb and the maximum scroll offset, with
/// the dragging arithmetic every scrollbar shares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGeometry {
    /// The pointer lane along the trailing edge.
    pub(crate) track: Rect,
    /// The visible thumb.
    thumb: Rect,
    /// The largest scroll offset, nonpositive when the content fits.
    maximum: f64,
    offset: f64,
    vertical: bool,
}
/// A held thumb, in the coordinate space of its [`ScrollbarGeometry`].
/// Retain until release or capture loss. Recompute the bar as the view changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGrab {
    inset: f32,
    original: Option<(f32, f32, f32, f64, f64)>,
}

impl ScrollbarGeometry {
    /// An overlay on the right or bottom edge of `area`. All distances are
    /// logical pixels. `content` is the full length, `offset` is clamped for
    /// presentation, and `reserved` shortens the track for a crossing bar.
    /// Returns `None` if content fits or the track has no area. The caller
    /// owns hover, capture, cancellation and writes to the actual position.
    ///
    /// # Errors
    /// Returns [`crate::GeometryError`] for negative or nonfinite distances
    /// or unrepresentable track geometry.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{ScrollbarGeometry, ScrollbarMetrics, Orientation, Rect, Point};
    /// let area = Rect::new(0., 0., 300., 200.)?;
    /// let bar = ScrollbarGeometry::new(ScrollbarMetrics::STANDARD, area,
    ///     Orientation::Vertical, 1e9, 0., 0.)?.unwrap();
    /// let press = Point::new(299., 2.)?;
    /// if bar.track().contains(press) {
    ///     let grab = bar.grab(press);
    ///     assert_eq!(bar.offset_for_pointer(Point::new(299., 205.)?, grab), Some(1e9 - 200.));
    /// }
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    pub fn new(
        metrics: ScrollbarMetrics,
        area: Rect,
        orientation: crate::Orientation,
        content: f64,
        offset: f64,
        reserved: f32,
    ) -> Result<Option<Self>, crate::GeometryError> {
        if !content.is_finite() || !offset.is_finite() || !reserved.is_finite() {
            return Err(crate::GeometryError::NonFinite);
        }
        if content < 0. || offset < 0. || reserved < 0. {
            return Err(crate::GeometryError::Negative);
        }
        let bar = geometry(
            metrics,
            area,
            orientation == crate::Orientation::Vertical,
            content,
            offset,
            reserved,
        )?;
        Ok((bar.maximum > 0. && !bar.track.is_empty()).then_some(bar))
    }

    /// The hit lane in the supplied area's coordinates.
    #[must_use]
    pub const fn track(self) -> Rect {
        self.track
    }
    /// The visible thumb, for custom painting.
    #[must_use]
    pub const fn thumb(self) -> Rect {
        self.thumb
    }
    /// Draws the standard thumb. Set `active` while hovering or dragging.
    pub fn paint(&self, painter: &mut Painter, active: bool) {
        painter.fill_rect(self.thumb, thumb_color(painter, active));
    }
    fn along(&self, point: Point) -> f32 {
        if self.vertical { point.y() } else { point.x() }
    }
    fn axis(&self, rect: Rect) -> (f32, f32) {
        if self.vertical {
            (rect.y(), rect.height())
        } else {
            (rect.x(), rect.width())
        }
    }
    /// Starts a grab at a point in the track. Pressing beside the thumb
    /// centers it on the pointer when the offset is first evaluated.
    #[must_use]
    pub fn grab(&self, point: Point) -> ScrollbarGrab {
        let along = self.along(point);
        let (start, length) = self.axis(self.thumb);
        let (origin, track) = self.axis(self.track);
        let hit = (start..start + length).contains(&along);
        ScrollbarGrab {
            inset: if hit { along - start } else { length / 2. },
            original: hit.then_some((along, origin, track - length, self.maximum, self.offset)),
        }
    }
    /// Clamped offset for a held thumb, increasing right or down. Returns
    /// `None` without travel. An unmoved thumb keeps the exact logical
    /// offset even if the drawn position lost precision.
    #[must_use]
    pub fn offset_for_pointer(&self, point: Point, grab: ScrollbarGrab) -> Option<f64> {
        let (start, length) = self.axis(self.track);
        let travel = length - self.axis(self.thumb).1;
        if travel <= 0. || self.maximum <= 0. {
            return None;
        }
        let along = self.along(point);
        if let Some((at, origin, distance, max, offset)) = grab.original
            && (at, origin, distance, max) == (along, start, travel, self.maximum)
        {
            return Some(offset);
        }
        let fraction =
            (f64::from(along) - f64::from(start) - f64::from(grab.inset)) / f64::from(travel);
        Some(fraction.clamp(0., 1.) * self.maximum)
    }
}

/// The bar for one axis.
///
/// `area` is the scrolled region in the coordinate space the caller hit-tests and
/// paints in, `content` the total extent along the axis and `offset` the current
/// scroll position. `reserved` withholds space at the far end for a crossing bar.
/// Callers present a bar only while the content overflows; a nonpositive maximum
/// simply parks the thumb at the start.
pub(crate) fn geometry(
    extents: ScrollbarMetrics,
    area: Rect,
    vertical: bool,
    content: impl Into<f64>,
    offset: impl Into<f64>,
    reserved: f32,
) -> Result<ScrollbarGeometry, crate::GeometryError> {
    let (content, offset) = (content.into(), offset.into());
    let [x, y, width, height] = area.values();
    let (length, cross) = if vertical {
        (height, width)
    } else {
        (width, height)
    };
    let track = (length - reserved).max(0.0);
    let thumb = if content > 0.0 {
        (f64::from(track) * f64::from(length) / content) as f32
    } else {
        track
    }
    .max(extents.minimum_thumb)
    .min(track);
    let maximum = content - f64::from(length);
    let start = if maximum > 0.0 {
        let fraction = (offset / maximum).clamp(0.0, 1.0);
        (fraction * f64::from((track - thumb).max(0.0))) as f32
    } else {
        0.0
    };
    let lane = cross.min(extents.lane);
    let thickness = cross.min(extents.thumb);
    let near = (cross - extents.thumb).max(0.0);
    let (track_rect, thumb_rect) = if vertical {
        (
            Rect::new(x + width - lane, y, lane, track)?,
            Rect::new(x + near, y + start, thickness, thumb)?,
        )
    } else {
        (
            Rect::new(x, y + height - lane, track, lane)?,
            Rect::new(x + start, y + near, thumb, thickness)?,
        )
    };
    Ok(ScrollbarGeometry {
        track: track_rect,
        thumb: thumb_rect,
        maximum,
        offset: offset.clamp(0., maximum.max(0.)),
        vertical,
    })
}

/// The share of the viewport that Page Up and Page Down scroll, leaving a tenth
/// of the previous view visible for continuity.
pub(crate) const PAGE_STEP_FRACTION: f32 = 0.9;

/// The smallest scroll change along one axis that brings `target..target +
/// length` into `start..start + extent`: nothing when it is already inside,
/// otherwise aligning its near edge. A target longer than the view aligns its
/// start rather than its end.
pub(crate) fn reveal_delta(start: f32, extent: f32, target: f32, length: f32) -> f32 {
    if target < start {
        target - start
    } else {
        (target + length - start - extent)
            .max(0.0)
            .min(target - start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(vertical: bool) -> ScrollbarGeometry {
        // A 100-pixel view over 400 pixels of content, scrolled to 150, inside
        // an area whose origin is not zero.
        let area = Rect::new(20.0, 10.0, 50.0, 100.0).unwrap();
        let area = if vertical {
            area
        } else {
            Rect::new(10.0, 20.0, 100.0, 50.0).unwrap()
        };
        geometry(
            ScrollbarMetrics::STANDARD,
            area,
            vertical,
            400.0,
            150.0,
            0.0,
        )
        .unwrap()
    }

    #[test]
    fn a_press_on_the_thumb_keeps_its_position_and_a_track_press_centers_it() {
        for vertical in [true, false] {
            let bar = bar(vertical);
            let [x, y, w, h] = bar.thumb.values();
            let (start, length) = if vertical { (y, h) } else { (x, w) };
            let at = |along: f32| {
                if vertical {
                    Point::new(x, along).unwrap()
                } else {
                    Point::new(along, y).unwrap()
                }
            };
            assert_eq!(bar.grab(at(start + 3.0)).inset, 3.0);
            assert_eq!(bar.grab(at(start + length)).inset, length / 2.0);
            assert_eq!(bar.grab(at(start - 1.0)).inset, length / 2.0);
        }
    }

    #[test]
    fn dragging_keeps_the_grabbed_point_under_the_pointer_and_clamps() {
        for vertical in [true, false] {
            let bar = bar(vertical);
            let [x, y, w, h] = bar.thumb.values();
            let (start, travel_start) = if vertical {
                (y, bar.track.y())
            } else {
                (x, bar.track.x())
            };
            let at = |along: f32| {
                if vertical {
                    Point::new(x + w / 2.0, along).unwrap()
                } else {
                    Point::new(along, y + h / 2.0).unwrap()
                }
            };
            // Holding the pointer where it grabbed reproduces the current offset,
            // whatever the area's origin.
            let grab = bar.grab(at(start + 2.));
            let offset = bar.offset_for_pointer(at(start + 2.0), grab).unwrap();
            assert!((offset - 150.0).abs() < 1e-3, "{offset}");
            assert_eq!(
                bar.offset_for_pointer(at(travel_start - 50.0), grab),
                Some(0.0)
            );
            assert_eq!(
                bar.offset_for_pointer(at(travel_start + 1000.0), grab),
                Some(bar.maximum)
            );
        }
    }

    #[test]
    fn a_thumb_that_fills_its_track_does_not_travel() {
        let area = Rect::new(0.0, 0.0, 50.0, 100.0).unwrap();
        let bar = geometry(ScrollbarMetrics::STANDARD, area, true, 100.0, 0.0, 0.0).unwrap();
        assert_eq!(
            bar.offset_for_pointer(Point::new(0.0, 50.0).unwrap(), bar.grab(Point::default())),
            None
        );
    }

    #[test]
    fn crossing_and_tiny_tracks() -> Result<(), crate::GeometryError> {
        let metrics = ScrollbarMetrics::STANDARD;
        let make = |height, reserved| {
            ScrollbarGeometry::new(
                metrics,
                Rect::new(0., 0., 40., height)?,
                crate::Orientation::Vertical,
                400.,
                0.,
                reserved,
            )
        };
        assert_eq!(
            make(100., metrics.lane())?.unwrap().track().height(),
            100. - metrics.lane()
        );
        assert!(make(8., 8.)?.is_none());
        assert_eq!(make(8., -1.), Err(crate::GeometryError::Negative));
        assert_eq!(make(8., f32::NAN), Err(crate::GeometryError::NonFinite));
        let tiny = make(8., 0.)?.unwrap();
        let press = Point::new(39., 4.)?;
        assert_eq!(tiny.offset_for_pointer(press, tiny.grab(press)), None);
        Ok(())
    }

    #[test]
    fn exact_grab_on_long_content_and_validation() -> Result<(), crate::GeometryError> {
        use crate::Orientation;
        let area = Rect::new(1., 2., 300., 200.)?;
        for orientation in [Orientation::Horizontal, Orientation::Vertical] {
            let make = |total, offset| {
                ScrollbarGeometry::new(
                    ScrollbarMetrics::STANDARD,
                    area,
                    orientation,
                    total,
                    offset,
                    0.,
                )
            };
            let start = 42_000_000.123456;
            let bar = make(1e9, start)?.unwrap();
            let at = Point::new(bar.thumb().x() + 1., bar.thumb().y() + 1.)?;
            assert_eq!(bar.offset_for_pointer(at, bar.grab(at)), Some(start));
            assert_eq!(make(f64::NAN, 0.), Err(crate::GeometryError::NonFinite));
            assert_eq!(make(2., -1.), Err(crate::GeometryError::Negative));
            assert!(make(20., 0.)?.is_none());
        }
        Ok(())
    }

    #[test]
    fn reveal_moves_only_as_far_as_needed() {
        // Already visible: no change.
        assert_eq!(reveal_delta(0.0, 100.0, 20.0, 30.0), 0.0);
        // Before the view: align its start.
        assert_eq!(reveal_delta(50.0, 100.0, 20.0, 10.0), -30.0);
        // After the view: align its end.
        assert_eq!(reveal_delta(0.0, 100.0, 120.0, 10.0), 30.0);
        // Longer than the view: align its start, not its end.
        assert_eq!(reveal_delta(0.0, 100.0, 120.0, 300.0), 120.0);
    }
}
