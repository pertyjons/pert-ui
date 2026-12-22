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
