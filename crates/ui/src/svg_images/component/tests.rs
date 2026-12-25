use super::Svg;
use pert_ui_runtime::{Component, Invalidation};

const SQUARE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#;
const WIDE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"><rect width="16" height="8"/></svg>"#;

#[test]
fn a_different_source_with_a_colliding_key_replaces_the_drawing() -> Result<(), super::SvgError> {
    let mut current = Svg::new(SQUARE)?;
    let mut next = Svg::new(WIDE)?;
    // Simulate a 64-bit hash collision between two different sources.
    next.key = current.key;
    assert_eq!(current.reconcile(next), Some(Invalidation::Layout));
    assert_eq!(&*current.source, WIDE);
    assert_eq!(current.intrinsic_size().width(), 16.0);
    Ok(())
}

#[test]
fn the_same_source_keeps_the_drawing_without_invalidation() -> Result<(), super::SvgError> {
    let mut current = Svg::new(SQUARE)?;
    assert_eq!(current.reconcile(Svg::new(SQUARE)?), None);
    Ok(())
}
