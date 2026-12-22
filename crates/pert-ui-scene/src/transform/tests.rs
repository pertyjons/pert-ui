use super::*;

#[test]
fn rejects_invalid_transforms() {
    assert_eq!(
        Transform2D::scale(0.0, 1.0),
        Err(GeometryError::Singular),
        "a collapsed axis has no inverse"
    );
    assert_eq!(
        Transform2D::translation(f32::NAN, 0.0),
        Err(GeometryError::NonFinite)
    );
    assert_eq!(
        Transform2D::rotation_degrees(f32::INFINITY),
        Err(GeometryError::NonFinite)
    );
    assert_eq!(ViewScale::new(0.0), Err(GeometryError::ViewScaleOutOfRange));
    assert_eq!(
        ViewScale::new(64.0),
        Err(GeometryError::ViewScaleOutOfRange)
    );
    assert_eq!(ViewScale::new(f32::NAN), Err(GeometryError::NonFinite));
}

#[test]
fn composition_applies_left_to_right() {
    let moved = Transform2D::translation(10.0, 0.0).unwrap();
    let doubled = Transform2D::scale(2.0, 2.0).unwrap();
    let p = Point::new(1.0, 1.0).unwrap();
    let a = moved.then(doubled).unwrap().apply(p).unwrap();
    assert_eq!((a.x(), a.y()), (22.0, 2.0));
    let b = doubled.then(moved).unwrap().apply(p).unwrap();
    assert_eq!((b.x(), b.y()), (12.0, 2.0));
}

#[test]
fn quarter_turn_corners_agree_with_source() {
    for turn in [
        QuarterTurn::None,
        QuarterTurn::Right,
        QuarterTurn::Half,
        QuarterTurn::Left,
    ] {
        let corners = turn.corners();
        for (corner, (u, v)) in corners
            .iter()
            .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        {
            assert_eq!(*corner, turn.source(u, v), "{turn:?}");
        }
    }
}

#[test]
fn zooming_keeps_the_anchor_fixed() {
    let view = ViewTransform::new(ViewScale::new(1.5).unwrap(), Point::new(7.0, -3.0).unwrap());
    let anchor = Point::new(40.0, 25.0).unwrap();
    let before = view.invert(anchor).unwrap();
    let zoomed = view
        .zoomed_at(ViewScale::new(4.0).unwrap(), anchor)
        .unwrap();
    let after = zoomed.invert(anchor).unwrap();
    assert!((before.x() - after.x()).abs() < 1e-4);
    assert!((before.y() - after.y()).abs() < 1e-4);
}
