use super::*;

#[test]
fn replacing_the_scale_preserves_the_host_extent() -> Result<(), GeometryError> {
    let size = PhysicalExtent::new(101, 0);
    let native = Viewport::from_physical(size, 1.5)?;
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(native.with_scale(invalid), Err(GeometryError::NonFinite));
    }
    for invalid in [0.0, -0.0, -1.0] {
        assert_eq!(
            native.with_scale(invalid),
            Err(GeometryError::NonPositiveScale)
        );
    }
    let changed = native.with_scale(2.0)?;
    assert_eq!(changed.frame_extent(), size);
    assert_eq!(changed.width(), native.width());
    assert_eq!(changed.with_physical(None)?.physical(), None);
    Ok(())
}

#[test]
fn physical_and_logical_axes_must_agree_on_zero() -> Result<(), GeometryError> {
    for w in [0, 1] {
        for h in [0, 1] {
            let viewport = Viewport::new(w as f32, h as f32, 1.0)?;
            for width in [0, 2] {
                for height in [0, 2] {
                    let extent = PhysicalExtent::new(width, height);
                    let result = viewport.with_physical(Some(extent));
                    if (w == 0) == (width == 0) && (h == 0) == (height == 0) {
                        assert_eq!(result?.frame_extent(), extent);
                    } else {
                        assert_eq!(result, Err(GeometryError::Empty));
                    }
                }
            }
        }
    }
    Ok(())
}
