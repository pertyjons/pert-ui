use super::*;

#[test]
fn positive_measurements_survive_disparate_estimates_and_remeasurement() {
    for estimate in [100.0, f32::MAX] {
        let mut rows = VirtualAxis::estimated(estimate).unwrap().with_count(2);
        for extent in [1e-6, f32::from_bits(1), 2e-6] {
            rows.measure_line(0, extent, 0.0).unwrap();
            assert_eq!(rows.line_extent(0), extent);
            assert_eq!(rows.line_offset(1), f64::from(extent));
            assert_eq!(rows.line_at(f64::from(extent)), 1);
            rows.set_count(3);
            assert_eq!(rows.line_offset(1), f64::from(extent));
            rows.set_count(2);
        }
    }
}

#[test]
fn replacing_all_large_estimates_recovers_small_prefix_sums() {
    let mut rows = VirtualAxis::estimated(f32::MAX).unwrap().with_count(8);
    for extent in [1e-6, 1e-5, 1e-6] {
        for line in 0..8 {
            rows.measure_line(line, extent, 0.0).unwrap();
        }
        assert_eq!(rows.extent(), 8.0 * f64::from(extent));
        for line in 0..8 {
            assert_eq!(rows.line_offset(line), line as f64 * f64::from(extent));
            assert_eq!(rows.line_at(rows.line_offset(line)), line);
        }
    }
}

fn axis(count: usize, lanes: usize) -> VirtualAxis {
    VirtualAxis::new(10.0)
        .expect("valid extent")
        .with_count(count)
        .with_lanes(lanes)
        .expect("valid lanes")
}

#[test]
fn invalid_extents_and_lanes_are_rejected() {
    for (extent, error) in [
        (0.0, GeometryError::Empty),
        (-1.0, GeometryError::Negative),
        (f32::NAN, GeometryError::NonFinite),
        (f32::INFINITY, GeometryError::NonFinite),
    ] {
        assert_eq!(VirtualAxis::new(extent), Err(error));
    }
    assert_eq!(
        VirtualAxis::new(10.0).map(|axis| axis.with_lanes(0)),
        Ok(Err(LayoutError::NoLanes))
    );
}

#[test]
fn a_window_covers_whole_lines_and_stays_inside_the_items() {
    let list = axis(100, 1);
    assert_eq!(list.window(0.0, 35.0, 0), 0..4);
    assert_eq!(list.window(35.0, 30.0, 0), 3..7);
    assert_eq!(list.window(35.0, 30.0, 2), 1..9);
    assert_eq!(list.window(990.0, 50.0, 4), 95..100);
    // Nothing to mount without items, without a viewport or with a bad offset.
    assert_eq!(axis(0, 1).window(0.0, 50.0, 4), 0..0);
    assert_eq!(list.window(0.0, 0.0, 4), 0..0);
    assert_eq!(list.window(f64::NAN, 50.0, 4), 0..0);
    // A partly filled last line ends at the item count, not the line's end.
    let grid = axis(10, 4);
    assert_eq!((grid.lines(), grid.extent()), (3, 30.0));
    assert_eq!(grid.window(0.0, 100.0, 0), 0..10);
    assert_eq!(grid.window(10.0, 10.0, 0), 4..8);
    assert_eq!(
        (grid.line(9), grid.lane(9), grid.line_offset(9)),
        (2, 1, 20.0)
    );
}

#[test]
fn oversized_lines_use_the_requested_edge_or_center() {
    let list = axis(100, 1);
    for (alignment, expected) in [
        (RevealAlignment::Nearest, 30.),
        (RevealAlignment::Start, 30.),
        (RevealAlignment::Center, 32.5),
        (RevealAlignment::End, 35.),
    ] {
        assert_eq!(list.reveal_aligned(3, 0., 5., alignment), expected);
        assert_eq!(list.reveal_aligned(3, 0., 0., alignment), 30.);
    }
}

#[test]
fn reveal_moves_as_little_as_possible_and_never_past_the_ends() {
    let list = axis(100, 1);
    assert_eq!(list.reveal(5, 20.0, 50.0), 20.0, "already inside");
    assert_eq!(list.reveal(1, 20.0, 50.0), 10.0, "aligned to the start");
    assert_eq!(list.reveal(9, 20.0, 50.0), 50.0, "aligned to the end");
    assert_eq!(list.reveal(99, 0.0, 50.0), 950.0);
    assert_eq!(list.reveal(0, 500.0, 50.0), 0.0);
    assert_eq!(
        list.reveal(3, 0.0, 5.0),
        30.0,
        "a line longer than the view"
    );
    assert_eq!(axis(3, 1).reveal(2, 0.0, 50.0), 0.0, "everything fits");
    assert_eq!(list.lines_per_page(55.0), 5);
    assert_eq!(list.lines_per_page(3.0), 1);
}

#[test]
fn pinned_items_surround_the_window_in_order() {
    let list = axis(100, 1);
    assert_eq!(
        list.mount_order(10..13, [50, 2, 11, 2, 400]),
        [2, 10, 11, 12, 50]
    );
    assert_eq!(list.mount_order(0..0, []), Vec::<usize>::new());
}

fn estimated(count: usize) -> VirtualAxis {
    VirtualAxis::estimated(10.0)
        .map(|axis| axis.with_count(count))
        .expect("valid axis")
}

#[test]
fn an_unmeasured_estimated_axis_answers_like_a_fixed_one() {
    let (fixed, rows) = (axis(1_000, 1), estimated(1_000));
    assert!(rows.is_estimated() && !fixed.is_estimated());
    for (offset, viewport, overscan) in [(0.0, 35.0, 0), (35.0, 30.0, 2), (9_990.0, 50.0, 4)] {
        assert_eq!(
            rows.window(offset, viewport, overscan),
            fixed.window(offset, viewport, overscan),
            "{offset}"
        );
    }
    assert_eq!(rows.extent(), fixed.extent());
    assert_eq!(rows.line_at(35.0), 3);
    assert_eq!(rows.line_at(40.0), 4, "a boundary belongs to the next line");
    assert_eq!(rows.line_at(1e9), 999);
    assert_eq!(estimated(0).line_at(5.0), 0);
}

#[test]
fn measured_lines_move_everything_after_them_and_nothing_before() {
    let mut rows = estimated(100);
    assert_eq!(rows.measure_line(2, 50.0, 0.0), Ok(0.0));
    assert_eq!(rows.line_extent(2), 50.0);
    assert_eq!((rows.line_offset(2), rows.line_offset(3)), (20.0, 70.0));
    assert_eq!(rows.extent(), 1_040.0);
    // Lines 0, 1 and the tall line 2 fill a 60-pixel viewport at the top.
    assert_eq!(rows.window(0.0, 60.0, 0), 0..3);
    assert_eq!(rows.line_at(69.0), 2);
    assert_eq!(rows.line_at(70.0), 3);
    // Revealing the tall line from above aligns its end to the viewport's.
    assert_eq!(rows.reveal(2, 0.0, 60.0), 10.0);
    // A line can shrink again, and repeating a measurement changes nothing.
    assert_eq!(rows.measure_line(2, 5.0, 0.0), Ok(0.0));
    assert_eq!(rows.measure_line(2, 5.0, 0.0), Ok(0.0));
    assert_eq!(rows.extent(), 995.0);
}

#[test]
fn measuring_above_the_viewport_anchors_what_is_on_screen() {
    let mut rows = estimated(100);
    // The viewport is at 300, so line 30 is at its top.
    let top = rows.line_at(300.0);
    let offset = rows.measure_line(5, 45.0, 300.0).expect("valid");
    assert_eq!(offset, 335.0, "line 5 grew by 35 above the viewport");
    assert_eq!(
        rows.line_at(offset),
        top,
        "the same line is still at the top"
    );
    // A line at or below the viewport's start leaves the offset alone.
    assert_eq!(rows.measure_line(top, 80.0, offset), Ok(offset));
    assert_eq!(rows.measure_line(90, 80.0, offset), Ok(offset));
}

#[test]
fn measurements_survive_a_count_change_and_are_rejected_when_invalid() {
    let mut rows = estimated(10);
    rows.measure_line(1, 30.0, 0.0).expect("valid");
    rows.measure_line(8, 40.0, 0.0).expect("valid");
    rows.set_count(5);
    assert_eq!(rows.extent(), 70.0, "line 8 is gone, line 1 remains");
    rows.set_count(20);
    assert_eq!(rows.extent(), 220.0);
    rows.forget();
    assert_eq!(rows.extent(), 200.0);
    for extent in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(matches!(
            rows.measure_line(0, extent, 0.0),
            Err(crate::RuntimeError::Geometry(_))
        ));
    }
    assert_eq!(
        rows.measure_line(20, 10.0, 0.0),
        Err(LayoutError::InvalidChild.into())
    );
    // A fixed axis ignores measurements, so a container may always report them.
    let mut fixed = axis(10, 1);
    assert_eq!(fixed.measure_line(3, 99.0, 7.0), Ok(7.0));
    assert_eq!(fixed.extent(), 100.0);
}

// Past 2^24 pixels `f32` no longer holds every whole pixel; 20 million
// 24-pixel rows reach 480 million, where `f32` values are 32 apart.
#[test]
fn line_starts_stay_exact_far_past_the_precision_of_f32() {
    let count = 20_000_000;
    let fixed = VirtualAxis::new(24.0).expect("valid").with_count(count);
    assert_eq!(fixed.extent(), 480_000_000.0);
    let mut rows = VirtualAxis::estimated(24.0)
        .expect("valid")
        .with_count(count);
    rows.measure_line(3, 30.0, 0.0).expect("valid");
    for line in [count - 1_000, count - 999, count - 2, count - 1] {
        assert_eq!(fixed.line_offset(line), line as f64 * 24.0);
        assert_eq!(rows.line_offset(line), line as f64 * 24.0 + 6.0);
        assert_eq!(fixed.line_at(fixed.line_offset(line)), line);
        assert_eq!(rows.line_at(rows.line_offset(line) + 1.0), line);
    }
    // Neighbouring lines never share a start, and a one-pixel scroll at the
    // far end still moves the window's first line boundary by one pixel.
    let last = fixed.maximum_offset(240.0);
    assert!(fixed.line_offset(count - 2) < fixed.line_offset(count - 1));
    assert_eq!(last - 1.0 + 1.0, last);
    assert_eq!(fixed.window(last - 1.0, 240.0, 0), count - 11..count);
    assert_eq!(fixed.window(last, 240.0, 0), count - 10..count);
    assert_eq!(fixed.reveal(count - 1, 0.0, 240.0), last);
}

#[test]
fn a_long_axis_stays_consistent_between_its_two_directions() {
    let mut rows = estimated(200_000);
    for line in (0..200_000).step_by(7) {
        rows.measure_line(line, 10.0 + (line % 13) as f32, 0.0)
            .expect("valid");
    }
    for line in [0, 1, 6, 7, 99_999, 123_456, 199_999] {
        let start = rows.line_offset(line);
        assert_eq!(rows.line_at(start), line, "start of {line}");
        let inside = start + f64::from(rows.line_extent(line)) / 2.0;
        assert_eq!(rows.line_at(inside), line, "inside {line}");
    }
}
