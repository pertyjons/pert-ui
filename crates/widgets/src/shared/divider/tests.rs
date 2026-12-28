use super::*;

#[test]
fn a_line_runs_across_the_axis_at_its_place() {
    let divider = Rect::new(10.0, 20.0, 8.0, 100.0).unwrap();
    let line = |axis, place| divider_line(axis, divider, 2.0, place).unwrap().values();
    assert_eq!(line(Axis::Horizontal, 0.5), [13.0, 20.0, 2.0, 100.0]);
    assert_eq!(line(Axis::Horizontal, 1.0), [16.0, 20.0, 2.0, 100.0]);
    assert_eq!(line(Axis::Vertical, 0.0), [10.0, 20.0, 8.0, 2.0]);
}
