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
