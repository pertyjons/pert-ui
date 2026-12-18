//! Queries on line segments in logical coordinates.
use crate::Point;

/// Nearest position on a segment or polyline in the query point's coordinate space.
/// Distances use double precision, before rounding the nearest point to logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    /// Nearest point on the closed segment, rounded to `Point` precision.
    pub point: Point,
    /// Straight-line distance from the query in logical pixels.
    pub distance: f64,
    /// Length along the line from its first vertex to the projection in logical pixels.
    pub along: f64,
    /// Zero-based index of the segment's first vertex, zero for a single segment.
    pub segment: usize,
    /// Fraction along this segment in 0..=1, zero for coincident endpoints.
    pub fraction: f64,
}

impl Point {
    /// Projects this point onto the closed segment from `a` to `b`.
    /// Coincident endpoints are treated as a single point.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::Point;
    /// let hit = Point::from_i16(3, 4).project_onto_segment(Point::ZERO, Point::from_i16(10, 0));
    /// assert_eq!((hit.distance, hit.along), (4.0, 3.0));
    /// ```
    #[must_use]
    pub fn project_onto_segment(self, a: Self, b: Self) -> Projection {
        let (ax, ay) = (f64::from(a.x()), f64::from(a.y()));
        let (bx, by) = (f64::from(b.x()), f64::from(b.y()));
        let (x, y) = (f64::from(self.x()), f64::from(self.y()));
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx.hypot(dy);
        let start = (x - ax) * dx + (y - ay) * dy;
        let end = (bx - x) * dx + (by - y) * dy;
        let (point, distance, fraction) = if start <= 0.0 {
            (a, (x - ax).hypot(y - ay), 0.0)
        } else if end <= 0.0 {
            (b, (x - bx).hypot(y - by), 1.0)
        } else {
            // Compute the perpendicular from the query to avoid losing small
            // offsets near the middle of a very long segment.
            let (rx, ry) = if start < end {
                (x - ax, y - ay)
            } else {
                (x - bx, y - by)
            };
            let cross = rx * dy - ry * dx;
            let scale = cross / (dx * dx + dy * dy);
            let px = (x - scale * dy).clamp(ax.min(bx), ax.max(bx));
            let py = (y + scale * dx).clamp(ay.min(by), ay.max(by));
            (
                Self::trusted(px as f32, py as f32),
                cross.abs() / len,
                start / (start + end),
            )
        };
        Projection {
            point,
            distance,
            along: fraction * len,
            segment: 0,
            fraction,
        }
    }

    /// Finds the nearest position on an open chain of consecutive vertices.
    /// Returns `None` with fewer than two vertices. Equal computed distances
    /// choose the first segment, including at a shared vertex. Repeat the first
    /// point at the end for a closed chain. Linear time, no allocation.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::Point;
    /// let path = [Point::ZERO, Point::from_i16(4, 0), Point::from_i16(4, 8)];
    /// let hit = Point::from_i16(5, 3).project_onto_polyline(&path).unwrap();
    /// assert_eq!((hit.segment, hit.along), (1, 7.0));
    /// ```
    #[must_use]
    pub fn project_onto_polyline(self, vertices: &[Self]) -> Option<Projection> {
        let mut best: Option<Projection> = None;
        let mut length = 0.0;
        for (segment, &[a, b]) in vertices.array_windows().enumerate() {
            let hit = self.project_onto_segment(a, b);
            if best.is_none_or(|old| hit.distance < old.distance) {
                best = Some(Projection {
                    segment,
                    along: length + hit.along,
                    ..hit
                });
            }
            length +=
                (f64::from(b.x()) - f64::from(a.x())).hypot(f64::from(b.y()) - f64::from(a.y()));
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    #[test]
    fn small_extents_survive_large_origins() {
        let item = Rect::new(f32::MAX, 0., 1., 1.).unwrap();
        for x in [-1., 0., 1.] {
            let outer = Rect::new(x, 0., f32::MAX, 1.).unwrap();
            assert_eq!(outer.contains_rect(item), x == 1.);
            assert_eq!(outer.intersects(item), x == 1.);
            assert_eq!(item.intersection(outer).width(), x.max(0.));
        }
    }

    #[test]
    fn overlap_requires_area_and_containment_includes_edges() {
        let r = Rect::new(-1.0, -1.0, 3.0, 4.0).unwrap();
        assert!(r.contains_rect(r));
        assert!(r.intersects(r));
        for other in [
            r.offset(3.0, 0.0).unwrap(),
            r.offset(3.0, 4.0).unwrap(),
            Rect::new(0.0, 0.0, 0.0, 1.0).unwrap(),
        ] {
            assert!(!r.intersects(other));
            assert!(!other.intersects(r));
        }
        assert!(r.contains_rect(Rect::new(2.0, 3.0, 0.0, 0.0).unwrap()));
        assert!(!r.contains_rect(Rect::new(2.0, 3.0, 0.1, 0.0).unwrap()));
        let huge = Rect::new(f32::MAX, 0.0, 2.0, 1.0).unwrap();
        assert!(huge.intersects(huge));
        assert_eq!(huge.intersection(huge), huge);
        assert!(!huge.contains_rect(Rect::new(f32::MAX, 0.0, 3.0, 1.0).unwrap()));
    }

    #[test]
    fn projection_clamps_and_preserves_the_first_tie() {
        let p = Point::from_i16;
        let (a, b) = (p(0, 0), p(4, 4));
        assert_eq!(p(-1, 0).project_onto_segment(a, b).point, a);
        assert_eq!(p(8, 7).project_onto_segment(a, b).point, b);
        let hit = p(3, 1).project_onto_segment(a, b);
        assert_eq!((hit.point, hit.fraction), (p(2, 2), 0.5));
        let first = p(5, 1).project_onto_polyline(&[a, p(4, 0), b]).unwrap();
        assert_eq!((first.segment, first.along, first.fraction), (1, 5.0, 0.25));
        assert!(a.project_onto_polyline(&[b]).is_none());
        let hit = b.project_onto_polyline(&[a, b, b, a]).unwrap();
        assert_eq!((hit.segment, hit.fraction), (0, 1.0));
        assert_eq!(b.project_onto_segment(a, a).fraction, 0.0);
        let hit = p(3, 4).project_onto_segment(
            Point::new(-f32::MAX, 0.0).unwrap(),
            Point::new(f32::MAX, 0.0).unwrap(),
        );
        assert_eq!((hit.point, hit.distance), (p(3, 0), 4.0));
    }
}
