use super::Rect;
use crate::{GeometryError, Length, Point};

type TestResult = Result<(), GeometryError>;

#[test]
fn center_and_inset_stay_finite_and_inside_at_the_limits() -> TestResult {
    let far = Rect::new(f32::MAX, -f32::MAX, f32::MAX, f32::MAX)?;
    assert_eq!(far.center().x(), f32::MAX);
    assert_eq!(far.center().y(), -f32::MAX / 2.0);
    for by in [0.0, 1.0, 1e30, f32::MAX] {
        let inner = far.inset(Length::new(by)?);
        assert!(inner.values().iter().all(|value| value.is_finite()));
        assert!(inner.width() >= 0.0 && inner.height() >= 0.0);
    }
    let rect = Rect::new(-10.0, 4.0, 30.0, 8.0)?;
    assert_eq!(rect.inset(Length::new(0.0)?), rect);
    let least = Rect::new(0.0, 0.0, f32::from_bits(1), 1.0)?;
    assert_eq!(least.inset(Length::new(0.25)?).width(), 0.0);
    let gone = rect.inset(Length::new(100.0)?);
    assert_eq!(gone.values(), [5.0, 8.0, 0.0, 0.0]);
    assert_eq!(gone.center(), rect.center());
    Ok(())
}

#[test]
fn offsets_refuse_what_is_not_finite() -> TestResult {
    let rect = Rect::new(1.0, 2.0, 3.0, 4.0)?;
    let point = Point::new(1.0, 2.0)?;
    for by in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(rect.offset(by, 0.0), Err(GeometryError::NonFinite));
        assert_eq!(rect.offset(0.0, by), Err(GeometryError::NonFinite));
        assert_eq!(point.offset(by, 0.0), Err(GeometryError::NonFinite));
        assert_eq!(point.offset(0.0, by), Err(GeometryError::NonFinite));
    }
    let far = Point::new(f32::MAX, 0.0)?;
    assert_eq!(far.offset(f32::MAX, 0.0), Err(GeometryError::NonFinite));
    assert_eq!(far.distance(Point::new(-f32::MAX, 0.0)?), f32::MAX);
    assert_eq!(point.distance(point), 0.0);
    Ok(())
}

#[test]
fn corners_and_unions_cover_every_order_and_empty_rectangles() -> TestResult {
    let expected = [-5.0, 2.0, 15.0, 6.0];
    for (a, b) in [
        ((-5.0, 2.0), (10.0, 8.0)),
        ((10.0, 8.0), (-5.0, 2.0)),
        ((-5.0, 8.0), (10.0, 2.0)),
        ((10.0, 2.0), (-5.0, 8.0)),
    ] {
        let rect = Rect::from_corners(Point::new(a.0, a.1)?, Point::new(b.0, b.1)?)?;
        assert_eq!(rect.values(), expected);
    }
    let rect = Rect::new(10.0, 10.0, 5.0, 5.0)?;
    assert_eq!(rect.union(rect)?, rect);
    let point = Rect::new(0.0, 20.0, 0.0, 0.0)?;
    assert!(point.is_empty());
    assert_eq!(rect.union(point)?.values(), [0.0, 10.0, 15.0, 10.0]);
    assert_eq!(point.union(rect)?, rect.union(point)?);
    let (low, high) = (Point::new(-f32::MAX, 0.0)?, Point::new(f32::MAX, 0.0)?);
    assert_eq!(Rect::from_corners(low, high), Err(GeometryError::NonFinite));
    let ends = (
        Rect::from_corners(low, low)?,
        Rect::from_corners(high, high)?,
    );
    assert_eq!(ends.0.union(ends.1), Err(GeometryError::NonFinite));
    // The exact extent, 16777217, is no `f32`; the union still holds both.
    let far = Rect::new(-16_777_216.0, 0.0, 1.0, 1.0)?;
    let near = Rect::new(0.0, 0.0, 1.0, 1.0)?;
    assert!(far.union(near)?.contains(Point::new(0.0, 0.0)?));
    Ok(())
}
