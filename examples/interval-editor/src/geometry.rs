//! Where rows and intervals are. Painting, hit testing and the cursor all ask
//! the same `Geometry`, so they cannot disagree after a resize or a zoom.
use crate::model::{Interval, IntervalId, RowId, Sheet};
use pert_ui::{AxisMapping, GeometryError, Point, Rect, Size, VirtualAxis};
use std::ops::Range;

/// The width of the row names, equal in every view so that their axes align.
pub const GUTTER: f32 = 72.0;
/// The widest an edge handle gets.
const HANDLE: f64 = 6.0;
/// How far a rectangle may reach outside the view. Its true edge can be
/// billions of pixels away, where `f32` has no precision left.
const OVERHANG: f64 = 48.0;
/// How far outside the view an interval still counts as in view, since its
/// shadow may reach in. At most `OVERHANG`.
const REACH: f64 = 40.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Zone {
    Start,
    Body,
    End,
}

/// What is at a point of a view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Interval { id: IntervalId, zone: Zone },
    Cell { row: RowId, tick: i64 },
    Gutter(RowId),
    Outside,
}

#[derive(Clone, Debug)]
pub struct Geometry {
    size: Size,
    axis: AxisMapping,
    end: i64,
    rows: VirtualAxis,
    row_height: f32,
    offset: f64,
}

impl Geometry {
    /// `offset` is limited to what `size` can scroll, which
    /// [`Self::offset`] returns.
    pub fn new(
        size: Size,
        axis: AxisMapping,
        end: i64,
        (count, row_height): (usize, f32),
        offset: f64,
    ) -> Result<Self, GeometryError> {
        let rows = VirtualAxis::new(row_height)?.with_count(count);
        Ok(Self {
            offset: rows.clamp_offset(offset, size.height()),
            size,
            axis,
            end,
            rows,
            row_height,
        })
    }
    pub fn offset(&self) -> f64 {
        self.offset
    }
    /// The area right of the gutter.
    pub fn content(&self) -> Result<Rect, GeometryError> {
        let width = (self.size.width() - GUTTER).max(0.0);
        Rect::new(GUTTER, 0.0, width, self.size.height())
    }
    pub fn visible_rows(&self) -> Range<usize> {
        self.rows.window(self.offset, self.size.height(), 0)
    }
    pub fn row_rect(&self, index: usize) -> Result<Rect, GeometryError> {
        let top = (self.rows.line_offset(index) - self.offset) as f32;
        Rect::new(0.0, top, self.size.width(), self.row_height)
    }
    pub fn x(&self, tick: i64) -> f64 {
        f64::from(GUTTER) + self.axis.pixel(tick as f64)
    }
    /// The position under a pixel, not limited to the document.
    pub fn tick(&self, x: f32) -> f64 {
        self.axis.value(f64::from(x - GUTTER))
    }
    /// The row under a pixel, counted on past the first and last one, which
    /// is what dragging outside the rows needs.
    pub fn row_at(&self, y: f32) -> i64 {
        ((f64::from(y) + self.offset) / f64::from(self.row_height)).floor() as i64
    }

    /// The edges of an interval, whether in view or not. Even the shortest
    /// one is wide enough to be seen and pressed.
    fn extent(&self, start: i64, end: i64) -> (f64, f64) {
        let left = self.x(start);
        (left, self.x(end).max(left + 2.0))
    }

    /// The rectangle of an interval on the row at `row`, or `None` when
    /// neither it nor its shadow is in view.
    pub fn interval_rect(
        &self,
        row: usize,
        start: i64,
        end: i64,
    ) -> Result<Option<Rect>, GeometryError> {
        let (gutter, width) = (f64::from(GUTTER), f64::from(self.size.width()));
        let (left, right) = self.extent(start, end);
        let row = self.row_rect(row)?;
        let reach = REACH as f32;
        if right <= gutter - REACH
            || left >= width + REACH
            || row.y() + row.height() <= -reach
            || row.y() >= self.size.height() + reach
        {
            return Ok(None);
        }
        let left = left.max(gutter - OVERHANG) as f32;
        let right = right.min(width + OVERHANG) as f32;
        Rect::new(left, row.y() + 1.0, right - left, row.height() - 2.0).map(Some)
    }

    fn zone(&self, interval: &Interval, x: f32) -> Zone {
        let (left, right) = self.extent(interval.start, interval.end);
        let handle = ((right - left) / 4.0).min(HANDLE);
        let x = f64::from(x);
        if x < left + handle {
            Zone::Start
        } else if x >= right - handle {
            Zone::End
        } else {
            Zone::Body
        }
    }

    /// What is at a point. Where intervals overlap, the one painted last wins.
    pub fn hit(&self, sheet: &Sheet, at: Point) -> Result<Hit, GeometryError> {
        if !Rect::from_size(self.size).contains(at) {
            return Ok(Hit::Outside);
        }
        // `VirtualAxis::line_at` answers with the last row below it, so the
        // space there is left out by index.
        let Some((index, row)) = usize::try_from(self.row_at(at.y()))
            .ok()
            .and_then(|index| Some((index, sheet.rows.get(index)?)))
        else {
            return Ok(Hit::Outside);
        };
        if at.x() < GUTTER {
            return Ok(Hit::Gutter(row.id));
        }
        for interval in sheet.intervals.iter().rev().filter(|i| i.row == row.id) {
            if self
                .interval_rect(index, interval.start, interval.end)?
                .is_some_and(|rect| rect.contains(at))
            {
                return Ok(Hit::Interval {
                    id: interval.id,
                    zone: self.zone(interval, at.x()),
                });
            }
        }
        let tick = self.tick(at.x()).round() as i64;
        Ok(if (0..=self.end).contains(&tick) {
            Hit::Cell { row: row.id, tick }
        } else {
            Hit::Outside
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Row;

    /// Rows of 20 pixels, half a pixel per tick, 1000 ticks.
    fn geometry(width: f32, height: f32, rows: usize, offset: f64) -> Geometry {
        Geometry::new(
            Size::new(width, height).unwrap(),
            AxisMapping::new(100.0, 0.5).unwrap(),
            1000,
            (rows, 20.0),
            offset,
        )
        .unwrap()
    }
    fn sheet(rows: u32, intervals: &[(u32, i64, i64)]) -> Sheet {
        Sheet {
            rows: (0..rows)
                .map(|id| Row {
                    id: RowId(id + 10),
                    name: String::new(),
                    shaded: false,
                })
                .collect::<Vec<_>>()
                .into(),
            intervals: (1..)
                .zip(intervals)
                .map(|(id, &(row, start, end))| Interval {
                    id: IntervalId(id),
                    row: RowId(row),
                    start,
                    end,
                    label: String::new(),
                    level: 1,
                    inner: None,
                })
                .collect(),
        }
    }
    fn hit(geometry: &Geometry, sheet: &Sheet, x: f32, y: f32) -> Hit {
        geometry.hit(sheet, Point::new(x, y).unwrap()).unwrap()
    }
    fn zone(id: u32, zone: Zone) -> Hit {
        Hit::Interval {
            id: IntervalId(id),
            zone,
        }
    }

    #[test]
    fn positions_round_trip() {
        let g = geometry(400.0, 100.0, 5, 0.0);
        assert_eq!(g.x(100), 72.0);
        assert_eq!(g.x(200), 122.0);
        assert_eq!(g.tick(122.0), 200.0);
    }

    #[test]
    fn edges_resize_and_narrow_intervals_keep_a_body() {
        let g = geometry(400.0, 100.0, 5, 0.0);
        // 50 pixels wide from 122, and 8 pixels wide from 272.
        let s = sheet(5, &[(10, 200, 300), (10, 500, 516)]);
        assert_eq!(hit(&g, &s, 123.0, 10.0), zone(1, Zone::Start));
        assert_eq!(hit(&g, &s, 129.0, 10.0), zone(1, Zone::Body));
        assert_eq!(hit(&g, &s, 170.0, 10.0), zone(1, Zone::End));
        assert_eq!(hit(&g, &s, 273.0, 10.0), zone(2, Zone::Start));
        assert_eq!(hit(&g, &s, 276.0, 10.0), zone(2, Zone::Body));
        assert_eq!(hit(&g, &s, 279.0, 10.0), zone(2, Zone::End));
    }

    #[test]
    fn an_interval_shorter_than_its_box_still_has_three_zones() {
        // One tick is half a pixel, in a box of two from 122.
        let g = geometry(400.0, 100.0, 5, 0.0);
        let s = sheet(5, &[(10, 200, 201)]);
        let rect = g.interval_rect(0, 200, 201).unwrap().unwrap();
        assert_eq!((rect.x(), rect.width()), (122.0, 2.0));
        assert_eq!(hit(&g, &s, 122.25, 10.0), zone(1, Zone::Start));
        assert_eq!(hit(&g, &s, 123.0, 10.0), zone(1, Zone::Body));
        assert_eq!(hit(&g, &s, 123.75, 10.0), zone(1, Zone::End));
    }

    #[test]
    fn the_interval_on_top_wins_and_a_hidden_edge_is_no_handle() {
        let g = geometry(400.0, 100.0, 5, 0.0);
        let s = sheet(5, &[(10, 0, 400), (10, 200, 300)]);
        assert_eq!(hit(&g, &s, 140.0, 10.0), zone(2, Zone::Body));
        // The first one starts 50 pixels left of the view.
        assert_eq!(hit(&g, &s, 73.0, 10.0), zone(1, Zone::Body));
    }

    #[test]
    fn cells_gutter_and_outside_are_distinct() {
        let g = geometry(400.0, 100.0, 2, 0.0);
        let s = sheet(2, &[]);
        let cell = Hit::Cell {
            row: RowId(11),
            tick: 200,
        };
        assert_eq!(hit(&g, &s, 122.0, 30.0), cell);
        assert_eq!(hit(&g, &s, 10.0, 30.0), Hit::Gutter(RowId(11)));
        assert_eq!(hit(&g, &s, 122.0, 41.0), Hit::Outside, "below the last row");
        assert_eq!(hit(&g, &s, 401.0, 10.0), Hit::Outside);
        let empty = geometry(400.0, 100.0, 0, 0.0);
        assert_eq!(hit(&empty, &sheet(0, &[]), 122.0, 1.0), Hit::Outside);
        assert!(empty.visible_rows().is_empty());
        let wide = geometry(700.0, 100.0, 2, 0.0);
        assert_eq!(hit(&wide, &s, 530.0, 10.0), Hit::Outside, "after the end");
    }

    #[test]
    fn scrolled_rows_are_partly_in_view_and_a_larger_view_clamps() {
        let g = geometry(400.0, 50.0, 10, 30.0);
        assert_eq!(g.visible_rows(), 1..4);
        assert_eq!(g.row_rect(1).unwrap().y(), -10.0);
        assert_eq!(g.row_at(0.0), 1);
        assert_eq!(g.row_at(-31.0), -1);
        let end = geometry(400.0, 50.0, 10, 1e9);
        assert_eq!(end.offset(), 150.0);
        assert_eq!(geometry(400.0, 120.0, 10, end.offset()).offset(), 80.0);
        assert_eq!(geometry(400.0, 500.0, 10, end.offset()).offset(), 0.0);
    }
}
