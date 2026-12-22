use super::*;
use std::collections::HashSet;

#[test]
fn opacity_validates_normalizes_and_orders() {
    assert_eq!(Opacity::default(), Opacity::OPAQUE);
    assert_eq!(Opacity::OPAQUE.get(), 1.0);
    assert!(Opacity::OPAQUE.is_opaque());
    assert!(!Opacity::OPAQUE.is_transparent());
    assert!(Opacity::TRANSPARENT.is_transparent());
    assert!(!Opacity::TRANSPARENT.is_opaque());

    let neg_zero = Opacity::new(-0.0).unwrap();
    assert_eq!(neg_zero, Opacity::TRANSPARENT);
    assert_eq!(neg_zero.get().to_bits(), 0.0f32.to_bits());

    let half = Opacity::try_from(0.5).unwrap();
    assert_eq!(f32::from(half), 0.5);
    assert!(Opacity::TRANSPARENT < half);
    assert!(half < Opacity::OPAQUE);

    let mut set = HashSet::new();
    set.insert(Opacity::TRANSPARENT);
    set.insert(neg_zero);
    set.insert(half);
    assert_eq!(set.len(), 2);

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(Opacity::new(bad), Err(OpacityError::NonFinite));
    }
    for bad in [-0.001, -1.0, 1.001, 2.0] {
        assert_eq!(Opacity::new(bad), Err(OpacityError::OutOfRange));
    }
}

#[test]
fn layer_clip_converts_to_rect_or_inset_rect() {
    let rect = Rect::new(2.0, 4.0, 100.0, 50.0).unwrap();
    let shape = Shape::rounded(Length::from(8));
    let plain = LayerClip::new(rect, shape);
    assert_eq!(plain.as_geometry(), ShapeGeometry::Rect { rect, shape });
    let inset = plain.with_inset(Length::from(2));
    assert_eq!(
        inset.as_geometry(),
        ShapeGeometry::InsetRect {
            rect,
            shape,
            inset: Length::from(2),
        }
    );
    assert!(LayerClip::new(rect, Shape::RECTANGLE).is_trivial());
    assert!(!plain.is_trivial());
    assert!(
        !LayerClip::new(rect, Shape::RECTANGLE)
            .with_inset(Length::from(1))
            .is_trivial()
    );
}
