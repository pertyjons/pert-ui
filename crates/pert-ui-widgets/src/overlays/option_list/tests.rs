use crate::overlays::option_list::RowGeometry;

fn rows(count: usize) -> RowGeometry {
    let geometry = RowGeometry::default();
    geometry.row.set(20.0);
    geometry.count.set(count);
    geometry
}

#[test]
fn the_first_arrangement_applies_a_reveal_and_the_next_keeps_it() {
    let geometry = rows(30);
    geometry.reveal.set(Some(12));
    // The branch arranges first and places a submenu from this offset.
    geometry.settle(100.0);
    let placed = geometry.offset.get();
    assert_eq!(placed, 13.0 * 20.0 - 100.0);
    // The list arranges after it and must not move the rows again.
    geometry.settle(100.0);
    assert_eq!(geometry.offset.get(), placed);
}

#[test]
fn a_reveal_waits_until_the_rows_are_measured() {
    let geometry = rows(30);
    geometry.row.set(0.0);
    geometry.reveal.set(Some(12));
    geometry.settle(100.0);
    assert_eq!(geometry.offset.get(), 0.0);
    geometry.row.set(20.0);
    geometry.settle(100.0);
    assert_eq!(geometry.offset.get(), 160.0);
}

/// Rows of 20 with a heading band of `heading` before each of `headings`.
fn grouped(count: usize, headings: Vec<usize>, heading: f32) -> RowGeometry {
    let geometry = rows(count);
    geometry.heading.set(heading);
    *geometry.headings.borrow_mut() = headings;
    geometry
}

#[test]
fn revealing_upward_shows_the_row_before_its_heading() {
    // Each heading is taller than the 40-point viewport.
    let geometry = grouped(10, vec![0, 5], 50.0);
    geometry.offset.set(260.0);
    assert!(geometry.reveal_row(5, 40.0));
    let (top, offset) = (geometry.top(5), geometry.offset.get());
    assert!(
        top >= offset && top + 20.0 <= offset + 40.0,
        "row 5 at {top} in a view from {offset}"
    );
    // Home: the first row whole, under as much of its heading as fits.
    geometry.reveal_row(0, 40.0);
    assert_eq!(geometry.offset.get(), 50.0 + 20.0 - 40.0);
    // With room for both, the whole heading comes along.
    geometry.offset.set(200.0);
    geometry.reveal_row(0, 100.0);
    assert_eq!(geometry.offset.get(), 0.0);
    // A viewport lower than a row shows the row's top.
    geometry.reveal_row(5, 10.0);
    assert_eq!(geometry.offset.get(), geometry.top(5));
}

#[test]
fn positions_with_a_heading_before_every_row_follow_the_bands() {
    let count = 1000;
    let geometry = grouped(count, (0..count).collect(), 15.0);
    for index in [0, 1, 499, 999] {
        let top = index as f32 * 35.0 + 15.0;
        assert_eq!(geometry.top(index), top);
        assert_eq!(geometry.index_at(top + 5.0, count), Some(index));
        assert_eq!(geometry.index_at(top - 5.0, count), None, "over a heading");
    }
    assert_eq!(geometry.top(count), count as f32 * 35.0);
    assert_eq!(geometry.index_at(count as f32 * 35.0, count), None);
    // Row 10's heading at the top of a 100-point view leaves rows 10 and
    // 11 whole; row 12 ends past the view.
    geometry.count.set(count);
    geometry.offset.set(geometry.top(10) - 15.0);
    assert_eq!(geometry.page(100.0), 2);
    let offset = geometry.offset.get();
    assert_eq!(geometry.rows_between(count, offset, offset + 100.0), 10..13);
}

#[test]
fn settling_without_a_request_only_keeps_the_offset_inside_the_rows() {
    let geometry = rows(10);
    geometry.offset.set(500.0);
    geometry.settle(100.0);
    assert_eq!(geometry.offset.get(), 100.0);
    geometry.offset.set(40.0);
    geometry.settle(100.0);
    assert_eq!(geometry.offset.get(), 40.0, "a wheel scroll is kept");
}
