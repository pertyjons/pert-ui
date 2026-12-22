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
mod tests;
