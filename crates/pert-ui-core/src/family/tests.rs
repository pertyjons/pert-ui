use super::*;

#[test]
fn family_display_names_are_the_documented_lowercase_names() {
    // `BindingError::KindMismatch` prints these names; they are documented.
    for (family, name) in [
        (ParameterFamily::Continuous, "continuous"),
        (ParameterFamily::Stepped, "stepped"),
        (ParameterFamily::Boolean, "boolean"),
        (ParameterFamily::Choice, "choice"),
    ] {
        assert_eq!(family.to_string(), name);
    }
}

#[test]
fn ratio_rounding_matches_a_wide_reference() {
    for (k, n) in [
        (1, 3),
        (2, 3),
        (1, 7),
        (5, 9),
        (1, u64::MAX),
        (u64::MAX - 1, u64::MAX),
    ] {
        let exact = ratio_to_f32(k, n);
        let reference = (k as f64 / n as f64) as f32;
        // f64 double rounding may differ by one ulp; never more.
        assert!((exact.to_bits() as i64 - reference.to_bits() as i64).abs() <= 1);
        assert!(exact > 0.0 && exact <= 1.0);
    }
    // 1/3 is not a tie; 3/4 is exact.
    assert_eq!(ratio_to_f32(3, 4), 0.75);
    assert_eq!(ratio_to_f32(1, 3), 1.0_f32 / 3.0);
}

#[test]
fn position_rank_rounds_ties_toward_the_larger_rank() -> Result<(), crate::NormalizedValueError> {
    let half = NormalizedValue::try_from(0.5)?;
    assert_eq!(rank_from_position(half, 1), 1);
    assert_eq!(rank_from_position(half, 3), 2);
    assert_eq!(rank_from_position(NormalizedValue::try_from(0.25)?, 2), 1);
    assert_eq!(rank_from_position(NormalizedValue::MIN, 9), 0);
    assert_eq!(rank_from_position(NormalizedValue::MAX, 9), 9);
    assert_eq!(rank_from_position(half, u64::MAX), 1 << 63);
    let tiny = NormalizedValue::try_from(f32::from_bits(1))?;
    assert_eq!(rank_from_position(tiny, u64::MAX), 0);
    Ok(())
}
