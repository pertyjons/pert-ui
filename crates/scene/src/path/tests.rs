use super::*;

#[test]
fn an_extent_beyond_f32_is_an_invalid_parameter() {
    let far = |x| Point::new(x, 0.0).unwrap();
    let points = [far(-3.0e38), far(3.0e38)];
    assert_eq!(Path::polyline(points), Err(PathError::InvalidParameter));
    assert_eq!(Path::polygon(points), Err(PathError::InvalidParameter));
    assert_eq!(
        PathBuilder::new()
            .move_to(points[0])
            .line_to(points[1])
            .build(),
        Err(PathError::InvalidParameter)
    );
}
