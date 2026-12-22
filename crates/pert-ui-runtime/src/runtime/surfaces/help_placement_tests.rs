use super::{HelpSide, place_help};
use crate::layout::rect;
use crate::{Point, Rect, Size};

fn size(w: f32, h: f32) -> Size {
    Size::new(w, h).unwrap()
}
fn at(x: f32, y: f32) -> Option<Point> {
    Some(Point::new(x, y).unwrap())
}
fn place(anchor: Rect, help: Size, side: HelpSide) -> [f32; 4] {
    place_help(anchor, help, size(400.0, 300.0), 6.0, side)
        .unwrap()
        .0
        .values()
}

#[test]
fn the_pointer_picks_one_of_eight_sides_and_the_middle_prefers_north() {
    let anchor = rect(100.0, 100.0, 90.0, 30.0).unwrap();
    let cases = [
        ((105.0, 102.0), HelpSide::NorthWest),
        ((145.0, 102.0), HelpSide::North),
        ((185.0, 102.0), HelpSide::NorthEast),
        ((105.0, 115.0), HelpSide::West),
        ((145.0, 115.0), HelpSide::North),
        ((185.0, 115.0), HelpSide::East),
        ((105.0, 128.0), HelpSide::SouthWest),
        ((145.0, 128.0), HelpSide::South),
        ((185.0, 128.0), HelpSide::SouthEast),
    ];
    for ((x, y), side) in cases {
        assert_eq!(HelpSide::preferred(anchor, at(x, y)), side, "{x},{y}");
    }
    assert_eq!(HelpSide::preferred(anchor, at(10.0, 10.0)), HelpSide::North);
    assert_eq!(HelpSide::preferred(anchor, None), HelpSide::North);
}

#[test]
fn every_side_keeps_the_gap_and_never_covers_the_anchor() {
    let anchor = rect(150.0, 120.0, 60.0, 30.0).unwrap();
    let help = size(50.0, 20.0);
    let expected = [
        (HelpSide::North, [155.0, 94.0]),
        (HelpSide::South, [155.0, 156.0]),
        (HelpSide::East, [216.0, 125.0]),
        (HelpSide::West, [94.0, 125.0]),
        (HelpSide::NorthEast, [216.0, 94.0]),
        (HelpSide::NorthWest, [94.0, 94.0]),
        (HelpSide::SouthEast, [216.0, 156.0]),
        (HelpSide::SouthWest, [94.0, 156.0]),
    ];
    for (side, [x, y]) in expected {
        let placed = place(anchor, help, side);
        assert_eq!(placed, [x, y, 50.0, 20.0], "{side:?}");
        let shown = rect(placed[0], placed[1], placed[2], placed[3]).unwrap();
        assert!(shown.intersection(anchor).is_empty(), "{side:?}");
    }
}

#[test]
fn a_side_without_room_gives_way_to_its_opposite_then_the_fixed_order() {
    let top = rect(150.0, 0.0, 60.0, 30.0).unwrap();
    assert_eq!(place(top, size(50.0, 20.0), HelpSide::North)[1], 36.0);
    let corner = rect(0.0, 0.0, 60.0, 30.0).unwrap();
    assert_eq!(
        place(corner, size(50.0, 20.0), HelpSide::NorthWest),
        [66.0, 36.0, 50.0, 20.0]
    );
    let strip = rect(0.0, 0.0, 40.0, 300.0).unwrap();
    assert_eq!(
        place(strip, size(50.0, 20.0), HelpSide::West),
        [46.0, 140.0, 50.0, 20.0]
    );
}

#[test]
fn with_north_and_south_full_the_fixed_order_puts_help_east() {
    let tall = rect(150.0, 10.0, 60.0, 280.0).unwrap();
    let (placed, taken) = place_help(
        tall,
        size(50.0, 20.0),
        size(400.0, 300.0),
        6.0,
        HelpSide::North,
    )
    .unwrap();
    assert_eq!(taken, HelpSide::East);
    assert_eq!(placed.values(), [216.0, 140.0, 50.0, 20.0]);
}

#[test]
fn north_and_south_slide_along_the_edge_but_diagonals_do_not() {
    let right = rect(370.0, 150.0, 30.0, 20.0).unwrap();
    assert_eq!(
        place(right, size(80.0, 20.0), HelpSide::North),
        [320.0, 124.0, 80.0, 20.0]
    );
    assert_eq!(
        place(right, size(80.0, 20.0), HelpSide::NorthEast),
        [284.0, 176.0, 80.0, 20.0]
    );
}

#[test]
fn with_no_side_fitting_whole_help_is_cut_at_the_window_edge() {
    let anchor = rect(0.0, 100.0, 400.0, 150.0).unwrap();
    let placed = place(anchor, size(300.0, 120.0), HelpSide::South);
    assert_eq!(placed, [50.0, 0.0, 300.0, 94.0]);
    let full = rect(0.0, 0.0, 400.0, 300.0).unwrap();
    assert_eq!(place(full, size(50.0, 20.0), HelpSide::North)[3], 0.0);
}
