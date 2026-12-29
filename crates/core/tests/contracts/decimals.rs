//! The decimals that typed numbers, pointer positions and steps are saved with.

use pert_ui_core::{
    NormalizedValue, ParameterError, ParameterMapping, ParameterSpec, PowerExponent,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn fraction(value: f32) -> usize {
    value
        .to_string()
        .split_once('.')
        .map_or(0, |(_, digits)| digits.len())
}

fn specs() -> Result<Vec<ParameterSpec<f32>>, ParameterError> {
    let linear = [
        (0.0, 1.0),
        (-1.0, 1.0),
        (0.0, 120.0),
        (-100.0, 100.0),
        (0.0, 125.0),
        (-60.0, 12.0),
        (20.0, 20_000.0),
        (0.1, 0.7),
        (0.0, 0.001),
        (0.05, 3.33),
        (0.0, 1_000_000.0),
        (1000.0, 1001.0),
        (40_000.0, 40_001.0),
        (0.98, 10.98),
        (16_777_216.0, 16_777_300.0),
    ];
    let mut specs = Vec::new();
    for (minimum, maximum) in linear {
        let spec = ParameterSpec::new("Amount", minimum, maximum, minimum)?;
        if minimum > 0.0 {
            specs.push(spec.clone().with_mapping(ParameterMapping::Logarithmic)?);
        }
        for exponent in [0.5, 2.0, 10.0] {
            let exponent = PowerExponent::new(exponent)?;
            specs.push(
                spec.clone()
                    .with_mapping(ParameterMapping::Power(exponent))?,
            );
        }
        specs.push(spec);
    }
    Ok(specs)
}

#[test]
fn decimals_are_optional_and_limited() -> TestResult {
    let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.0)?;
    assert_eq!(spec.decimals(), None);
    assert_eq!(spec.clone().with_decimals(0)?.decimals(), Some(0));
    let most = ParameterSpec::<f32>::MAX_DECIMALS;
    assert_eq!(spec.clone().with_decimals(most)?.decimals(), Some(most));
    assert_eq!(
        spec.clone().with_decimals(most + 1),
        Err(ParameterError::InvalidDecimals)
    );
    assert_ne!(spec.clone().with_decimals(2)?, spec);
    Ok(())
}

#[test]
fn typed_numbers_round_as_they_are_written() -> TestResult {
    let spec = ParameterSpec::new("Amount", -10.04, 10.04, 0.123)?;
    assert_eq!(spec.round(1.234_567), 1.234_567, "nothing was asked for");
    let two = spec.clone().with_decimals(2)?;
    for (typed, saved) in [
        (1.234_567, 1.23),
        (1.005, 1.01),
        (-1.005, -1.01),
        (0.345, 0.35),
        (0.1, 0.1),
        (-0.001, 0.0),
        (10.04, 10.04),
    ] {
        assert_eq!(two.round(typed), saved, "{typed}");
    }
    assert!(two.round(-0.001).is_sign_positive());
    let one = spec.with_decimals(1)?;
    assert_eq!(one.round(10.04), 10.04, "a bound stays exact");
    assert_eq!(one.round(10.02), 10.0);
    assert_eq!(one.round(-10.03), -10.0);
    assert_eq!(one.round(11.11), 11.11, "a refused value is left alone");
    assert!(one.round(f32::NAN).is_nan());
    assert_eq!(one.default_value(), 0.123, "the default is not rounded");
    // Rounding up past the end stops there.
    let end = ParameterSpec::new("Amount", 0.0, 0.97, 0.0)?.with_decimals(1)?;
    assert_eq!(end.round(0.96), 0.97);
    Ok(())
}

#[test]
fn every_short_decimal_is_kept_exactly() -> TestResult {
    let spec = ParameterSpec::new("Amount", -1000.0, 1000.0, 0.0)?;
    for decimals in 0..=4_u8 {
        let spec = spec.clone().with_decimals(decimals)?;
        let unit = 10_i64.pow(u32::from(decimals));
        for whole in (-1000 * unit..=1000 * unit).step_by(997) {
            let text = format!("{:.*}", usize::from(decimals), whole as f64 / unit as f64);
            let value: f32 = text.parse()?;
            assert_eq!(spec.round(value), value, "{text}");
        }
    }
    Ok(())
}

#[test]
fn steps_give_the_numbers_a_person_expects() -> TestResult {
    let reached = |spec: &ParameterSpec<f32>, start: f32, travel: f32, count: usize| {
        let mut value = start;
        (0..count)
            .map(|_| {
                value = spec.offset(value, travel)?;
                Ok(value)
            })
            .collect::<Result<Vec<_>, ParameterError>>()
    };
    let signed = ParameterSpec::new("Amount", -100.0, 100.0, 0.0)?;
    assert_eq!(
        reached(&signed, 0.0, 0.01, 6)?,
        [2.0, 4.0, 6.0, 8.0, 10.0, 12.0]
    );
    assert_eq!(reached(&signed, 2.0, -0.01, 2)?, [0.0, -2.0]);
    assert_eq!(reached(&signed, 0.0, 0.001, 3)?, [0.2, 0.4, 0.6]);
    let long = ParameterSpec::new("Amount", 0.0, 120.0, 0.0)?;
    assert_eq!(reached(&long, 0.0, 0.01, 4)?, [1.2, 2.4, 3.6, 4.8]);
    let odd = ParameterSpec::new("Amount", 0.0, 125.0, 0.0)?;
    assert_eq!(reached(&odd, 0.0, 0.01, 4)?, [1.25, 2.5, 3.75, 5.0]);
    let unit = ParameterSpec::new("Amount", 0.0, 1.0, 0.0)?;
    assert_eq!(reached(&unit, 0.35, 0.01, 3)?, [0.36, 0.37, 0.38]);
    assert_eq!(
        reached(&unit, 0.354, 0.01, 1)?,
        [0.364],
        "a fine part stays"
    );
    let cutoff = ParameterSpec::new("Cutoff", 20.0, 20_000.0, 1000.0)?
        .with_mapping(ParameterMapping::Logarithmic)?;
    assert_eq!(reached(&cutoff, 1000.0, 0.01, 1)?, [1072.0]);
    assert_eq!(reached(&cutoff, 1000.0, 0.001, 1)?, [1006.9]);
    // A step smaller than one decimal goes to the next one, either way.
    let whole = unit.with_decimals(1)?;
    assert_eq!(reached(&whole, 0.0, 0.001, 3)?, [0.1, 0.2, 0.3]);
    assert_eq!(reached(&whole, 0.3, -0.001, 3)?, [0.2, 0.1, 0.0]);
    assert_eq!(whole.offset(0.254_34, 0.001)?, 0.3);
    assert_eq!(whole.offset(0.254_34, -0.001)?, 0.2);
    assert_eq!(whole.offset(0.5, 0.0)?, 0.5);
    assert_eq!(whole.offset(0.5, f32::NAN)?, 0.5);
    assert_eq!(whole.offset(0.5, f32::INFINITY)?, 1.0);
    assert_eq!(whole.offset(1.5, 0.1), Err(ParameterError::OutOfRange));
    Ok(())
}

#[test]
fn every_step_changes_the_value_until_the_bound() -> TestResult {
    for plain in specs()? {
        for spec in [
            plain.clone(),
            plain.clone().with_decimals(0)?,
            plain.clone().with_decimals(1)?,
            plain.clone().with_decimals(6)?,
        ] {
            for travel in [0.1_f32, 0.01, 0.001] {
                let mut value = spec.minimum();
                let mut count = 0;
                while value < spec.maximum() {
                    let next = spec.offset(value, travel)?;
                    assert!(next > value, "{spec:?} {value} by {travel}");
                    assert!(spec.validate(&next).is_ok());
                    value = next;
                    count += 1;
                    assert!(count < 3000, "{spec:?} creeps by {travel}");
                }
                assert_eq!(value, spec.maximum());
                while value > spec.minimum() {
                    let next = spec.offset(value, -travel)?;
                    assert!(next < value, "{spec:?} {value} by -{travel}");
                    value = next;
                    count += 1;
                    assert!(count < 6000, "{spec:?} creeps by -{travel}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_linear_step_and_its_reverse_meet() -> TestResult {
    for (minimum, maximum) in [(0.0, 1.0), (-100.0, 100.0), (0.0, 125.0), (-60.0, 12.0)] {
        let spec = ParameterSpec::new("Amount", minimum, maximum, minimum)?;
        for travel in [0.01_f32, 0.001] {
            let mut value = minimum;
            while value < maximum {
                let next = spec.offset(value, travel)?;
                if next < maximum {
                    assert_eq!(spec.offset(next, -travel)?, value, "{minimum}..{maximum}");
                }
                value = next;
            }
        }
    }
    Ok(())
}

#[test]
fn a_pointer_keeps_the_decimals_it_can_tell_apart() -> TestResult {
    let at = |spec: &ParameterSpec<f32>, position: f32, pixels: f32| {
        Ok::<_, ParameterError>(spec.value_at(
            NormalizedValue::try_from(position).map_err(|_| ParameterError::NonFinite)?,
            1.0 / pixels,
        ))
    };
    let signed = ParameterSpec::new("Amount", -100.0, 100.0, 0.0)?;
    assert_eq!(at(&signed, 0.554_999_8, 150.0)?, 11.0);
    assert_eq!(at(&signed, 0.554_999_8, 1500.0)?, 11.0);
    assert_eq!(at(&signed, 0.500_000_1, 150.0)?, 0.0);
    let drive = ParameterSpec::new("Drive", 0.0, 10.0, 2.0)?
        .with_mapping(ParameterMapping::Power(PowerExponent::new(2.0)?))?;
    assert_eq!(at(&drive, 0.354_166_67, 160.0)?, 1.25);
    assert_eq!(
        at(&drive.clone().with_decimals(1)?, 0.354_166_67, 160.0)?,
        1.3
    );
    // Unlimited keeps the mapping's own value.
    let position = NormalizedValue::try_from(0.354_166_67)?;
    assert_eq!(drive.value_at(position, 1.0), 1.0, "a track one pixel long");
    for resolution in [0.0, -1.0, f32::NAN] {
        assert_eq!(
            drive.value_at(position, resolution),
            drive.denormalize(position)
        );
    }
    Ok(())
}

#[test]
fn neighboring_pixels_stay_apart_and_bounds_stay_exact() -> TestResult {
    for spec in specs()? {
        for pixels in [40_u16, 160, 333, 2000] {
            let resolution = 1.0 / f32::from(pixels);
            let mut previous = None;
            for pixel in 0..=pixels {
                let position = NormalizedValue::try_from(f32::from(pixel) / f32::from(pixels))?;
                let value = spec.value_at(position, resolution);
                let exact = spec.denormalize(position);
                assert!(spec.validate(&value).is_ok());
                let near = |pixel: u16| {
                    NormalizedValue::try_from(f32::from(pixel.min(pixels)) / f32::from(pixels))
                        .map(|position| spec.denormalize(position))
                };
                let (low, high) = (near(pixel.saturating_sub(1))?, near(pixel + 1)?);
                // At most half the way to a neighbor, which is where the next
                // pixel's value begins, plus what an `f32` cannot tell.
                let error = (value - exact).abs();
                assert!(
                    error <= (high - low) / 2.0 + 1.2e-6 * exact.abs(),
                    "{spec:?} pixel {pixel} of {pixels}: {value} for {exact}"
                );
                if let Some(previous) = previous {
                    assert!(value >= previous, "{spec:?} goes back at {pixel}");
                }
                previous = Some(value);
            }
            assert_eq!(
                spec.value_at(NormalizedValue::MIN, resolution),
                spec.minimum()
            );
            assert_eq!(
                spec.value_at(NormalizedValue::MAX, resolution),
                spec.maximum()
            );
        }
    }
    Ok(())
}

#[test]
fn a_linear_pointer_saves_few_and_the_same_decimals_everywhere() -> TestResult {
    for (range, pixels, most) in [
        (1.0, 200_u16, 3),
        (10.0, 160, 2),
        (200.0, 150, 0),
        (1000.0, 200, 0),
    ] {
        let spec = ParameterSpec::new("Amount", 0.0, range, 0.0)?;
        let mut values = Vec::new();
        for pixel in 0..=pixels {
            let position = NormalizedValue::try_from(f32::from(pixel) / f32::from(pixels))?;
            let value = spec.value_at(position, 1.0 / f32::from(pixels));
            assert!(fraction(value) <= most, "{range} over {pixels}: {value}");
            values.push(value);
        }
        values.dedup();
        assert_eq!(
            values.len(),
            usize::from(pixels) + 1,
            "every pixel has its own"
        );
    }
    Ok(())
}

#[test]
fn a_step_passes_every_number_an_f32_has() -> TestResult {
    // Two apart, so the whole number between them does not exist.
    let spec = ParameterSpec::new("Amount", 16_777_216.0, 16_777_220.0, 16_777_216.0)?;
    let spec = spec.with_decimals(0)?;
    assert_eq!(spec.offset(16_777_216.0, 0.01)?, 16_777_218.0);
    assert_eq!(spec.offset(16_777_218.0, -0.01)?, 16_777_216.0);
    let tiny = ParameterSpec::new("Amount", 0.0, 1.0, 0.0)?
        .with_mapping(ParameterMapping::Power(PowerExponent::MAX))?;
    assert!(tiny.offset(0.0, 1e-5)? > 0.0);
    Ok(())
}

#[test]
fn a_pointer_never_goes_back_between_pixels_either() -> TestResult {
    for plain in specs()? {
        for spec in [plain.clone(), plain.clone().with_decimals(1)?] {
            for resolution in [1.0 / 40.0, 0.01, 0.005, 0.0005] {
                let mut previous = spec.minimum();
                for part in 0..=20_000_u16 {
                    let position = NormalizedValue::try_from(f32::from(part) / 20_000.0)?;
                    let value = spec.value_at(position, resolution);
                    assert!(
                        value >= previous,
                        "{spec:?} {resolution} at {part}: {previous} to {value}"
                    );
                    previous = value;
                }
            }
        }
    }
    Ok(())
}

#[test]
fn zero_has_no_sign() -> TestResult {
    let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.0)?.with_decimals(2)?;
    assert!(spec.round(-0.0).is_sign_positive());
    Ok(())
}

#[test]
fn a_step_too_small_for_the_decimals_leaves_either_bound() -> TestResult {
    let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.0)?.with_decimals(1)?;
    assert_eq!(spec.offset(1.0, -f32::MIN_POSITIVE)?, 0.9);
    assert_eq!(spec.offset(0.0, f32::MIN_POSITIVE)?, 0.1);
    Ok(())
}
