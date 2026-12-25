use super::*;

fn width(value: f32) -> Constraints {
    Constraints::new(Some(value), None).unwrap_or_default()
}
fn size(value: f32) -> Size {
    Size::new(value, 1.0).unwrap_or(Size::ZERO)
}

#[test]
fn the_least_recently_used_measurement_is_replaced() {
    let mut store = Measurements::default();
    for value in [1.0, 2.0, 3.0, 4.0] {
        store.insert(width(value), size(value));
    }
    // A hit refreshes A, so the fifth insertion replaces B.
    assert_eq!(store.get(width(1.0)), Some(size(1.0)));
    store.insert(width(5.0), size(5.0));
    assert_eq!(store.get(width(2.0)), None, "B was the least recently used");
    for value in [1.0, 3.0, 4.0, 5.0] {
        assert_eq!(store.get(width(value)), Some(size(value)), "{value} kept");
    }
    // Equal constraints replace their entry instead of taking another.
    store.insert(width(3.0), size(30.0));
    assert_eq!(store.get(width(3.0)), Some(size(30.0)));
    for value in [1.0, 4.0, 5.0] {
        assert_eq!(store.get(width(value)), Some(size(value)), "{value} kept");
    }
}

#[test]
fn a_lookup_returns_the_matching_entry() {
    let mut store = Measurements::default();
    store.insert(width(1.0), size(10.0));
    store.insert(width(2.0), size(20.0));
    assert_eq!(store.get(width(1.0)), Some(size(10.0)));
    assert_eq!(store.get(width(2.0)), Some(size(20.0)));
    assert_eq!(store.get(width(3.0)), None);
}

#[test]
fn stretched_width_constraints_are_normalized_and_cached_separately() {
    let loose = width(120.0);
    let stretched = loose.with_stretched_width(true);
    assert_eq!(loose.stretched_width(), None);
    assert_eq!(stretched.stretched_width(), Some(120.0));
    assert_eq!(stretched.with_stretched_width(false), loose);

    // An unbounded width cannot be stretched and normalizes to equal default.
    let unbounded = Constraints::default().with_stretched_width(true);
    assert_eq!(unbounded.stretched_width(), None);
    assert_eq!(unbounded, Constraints::default());

    // SizeLimits::available preserves stretching while clamping to limits.
    let limits = crate::SizeLimits::new(
        Size::new(150.0, 0.0).unwrap(),
        Constraints::new(Some(240.0), None).unwrap(),
    )
    .unwrap();
    assert_eq!(limits.available(stretched).stretched_width(), Some(150.0));
    assert_eq!(limits.available(loose).stretched_width(), None);
    assert_eq!(
        limits.available(Constraints::default()).stretched_width(),
        None
    );

    // Measurement cache keeps stretched and loose entries distinct.
    let mut store = Measurements::default();
    store.insert(loose, size(60.0));
    store.insert(stretched, size(20.0));
    assert_eq!(store.get(loose), Some(size(60.0)));
    assert_eq!(store.get(stretched), Some(size(20.0)));
}
