use super::*;

#[test]
fn threshold_is_radial_inclusive_and_latched() {
    let start = Point::from_i16(-1, 12);
    let mut drag = DragTracker::new(start);
    let half = DRAG_THRESHOLD / 2.0;
    for dx in [-half, half, -half] {
        assert_eq!(
            drag.advance(start.offset(dx, half).unwrap()),
            DragStep::Pending
        );
    }
    assert!(!drag.is_dragging());
    let edge = start.offset(0.0, DRAG_THRESHOLD).unwrap();
    assert_eq!(drag.advance(edge), DragStep::Started);
    assert_eq!(drag.advance(edge), DragStep::Dragging);
    assert_eq!(drag.advance(start), DragStep::Dragging);
    assert_eq!(drag.origin(), start);
    assert!(drag.is_dragging());
    assert_eq!(
        DragTracker::new(start).advance(start.offset(half * 1.5, half * 1.5).unwrap()),
        DragStep::Started
    );
}
