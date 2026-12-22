use super::{NormalizedValue, NormalizedValueError};

#[test]
fn accepts_endpoints_and_nearest_interior_values() {
    for raw in [0.0, f32::from_bits(1), 0.5, 1.0_f32.next_down(), 1.0] {
        assert_eq!(
            NormalizedValue::try_from(raw).map(NormalizedValue::get),
            Ok(raw)
        );
    }
    assert_eq!(NormalizedValue::try_from(0.0), Ok(NormalizedValue::MIN));
    assert_eq!(NormalizedValue::try_from(1.0), Ok(NormalizedValue::MAX));
}

#[test]
fn canonicalizes_negative_zero() {
    let bits = NormalizedValue::try_from(-0.0).map(|value| value.get().to_bits());
    assert_eq!(bits, Ok(0.0_f32.to_bits()));
}

#[test]
fn total_order_and_hash_agree_with_the_f32_values() {
    use std::{
        cmp::Ordering,
        collections::hash_map::DefaultHasher,
        hash::{Hash, Hasher},
    };
    let hash = |value: NormalizedValue| {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    };
    let raws = [
        -0.0,
        0.0,
        f32::from_bits(1),
        f32::MIN_POSITIVE,
        0.25,
        0.5,
        1.0_f32.next_down(),
        1.0,
    ];
    for a in raws {
        for b in raws {
            let (x, y) = (
                NormalizedValue::try_from(a).expect("valid"),
                NormalizedValue::try_from(b).expect("valid"),
            );
            assert_eq!(Some(x.cmp(&y)), a.partial_cmp(&b), "{a} vs {b}");
            assert_eq!(x.partial_cmp(&y), a.partial_cmp(&b), "{a} vs {b}");
            assert_eq!(x == y, a == b, "{a} vs {b}");
            if x.cmp(&y) == Ordering::Equal {
                assert_eq!(hash(x), hash(y), "{a} vs {b}");
            }
        }
    }
}

#[test]
fn rejects_non_finite_input() {
    for raw in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            NormalizedValue::try_from(raw),
            Err(NormalizedValueError::NonFinite)
        );
    }
}

#[test]
fn rejects_values_immediately_outside_range_without_clamping() {
    for raw in [0.0_f32.next_down(), 1.0_f32.next_up(), f32::MIN, f32::MAX] {
        assert_eq!(
            NormalizedValue::try_from(raw),
            Err(NormalizedValueError::OutOfRange)
        );
    }
}
