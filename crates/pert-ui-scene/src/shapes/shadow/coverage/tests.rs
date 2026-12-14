use super::*;

/// Area coverage of `[i, i + 1]` by the half line `x > edge`.
fn step_coverage(len: usize, edge: f64) -> Vec<f32> {
    (0..len)
        .map(|i| ((i + 1) as f64 - edge).clamp(0.0, 1.0) as f32)
        .collect()
}

fn erf(x: f64) -> f64 {
    // Abramowitz–Stegun 7.1.26 is too coarse for 1/255 checks; integrate
    // the Gaussian numerically instead.
    let n = 4000;
    let h = x / f64::from(n);
    let mut sum = 0.0;
    for k in 0..n {
        let t = (f64::from(k) + 0.5) * h;
        sum += (-t * t).exp();
    }
    sum * h * 2.0 / std::f64::consts::PI.sqrt()
}

/// The half line `x > edge`, blurred with `sigma` and area-sampled over
/// `[i, i + 1]`.
fn reference(i: usize, edge: f64, sigma: f64) -> f64 {
    let samples = 32;
    (0..samples)
        .map(|k| {
            let x = i as f64 + (f64::from(k) + 0.5) / f64::from(samples);
            0.5 * (1.0 + erf((x - edge) / (sigma * std::f64::consts::SQRT_2)))
        })
        .sum::<f64>()
        / f64::from(samples)
}

fn worst_edge_error(sigma: f64) -> f64 {
    let mut worst = 0.0f64;
    for fraction in [0.0, 0.3, 0.5, 0.77] {
        let pad = (4.0 * sigma).ceil() as usize + 4;
        let len = 2 * pad + 40 + (10.0 * sigma) as usize;
        let edge = (pad + 20) as f64 + fraction;
        let input = step_coverage(len, edge);
        let mut out = Vec::new();
        blur(&input, &mut out, sigma);
        let from = (edge - 4.0 * sigma) as usize;
        let to = (edge + 4.0 * sigma) as usize;
        for (i, value) in out.iter().enumerate().take(to).skip(from) {
            worst = worst.max((f64::from(*value) - reference(i, edge, sigma)).abs());
        }
    }
    worst * 255.0
}

#[test]
fn blur_follows_the_error_function_profile_across_the_switch() {
    for sigma in [2.0, 3.0, 3.9, 4.1, 5.0, 6.2, 8.0, 24.0, 40.0] {
        let error = worst_edge_error(sigma);
        assert!(error <= 1.5, "sigma {sigma}: {error}/255");
    }
    let error = worst_edge_error(1.0);
    assert!(error <= 5.0, "sigma 1: {error}/255");
}

#[test]
fn blur_keeps_its_total() {
    let mut input = vec![0.0f32; 400];
    input[200] = 1.0;
    let mut out = Vec::new();
    for sigma in [0.5, 3.0, 6.0, 7.0, 20.0] {
        blur(&input, &mut out, sigma);
        let total: f32 = out.iter().sum();
        assert!((total - 1.0).abs() < 1e-4, "sigma {sigma}: {total}");
    }
}

fn mask(width: u32, height: u32, cover: impl Fn(f64, f64) -> f64) -> MaskImage {
    // Area coverage, supersampled 8×8 per pixel.
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0;
            for sy in 0..8 {
                for sx in 0..8 {
                    sum += cover(
                        f64::from(x) + (f64::from(sx) + 0.5) / 8.0,
                        f64::from(y) + (f64::from(sy) + 0.5) / 8.0,
                    );
                }
            }
            pixels.push((sum / 64.0 * 255.0).round() as u8);
        }
    }
    MaskImage::new(width, height, pixels).unwrap()
}

fn disc(size: u32, radius: f64) -> MaskImage {
    let c = f64::from(size) / 2.0;
    mask(size, size, |x, y| {
        f64::from(u8::from((x - c).hypot(y - c) < radius))
    })
}

fn area(mask: &MaskImage) -> f64 {
    mask.pixels().iter().map(|a| f64::from(*a) / 255.0).sum()
}

fn spread_only(amount: f64, step: [f64; 2]) -> Derivation {
    Derivation {
        sigma: 0.0,
        spread: amount,
        step,
    }
}

#[test]
fn nothing_to_do_returns_the_source() -> Result<(), SceneError> {
    let source = disc(20, 6.0);
    let (derived, pad) = derive(&source, spread_only(0.0, [1.0, 1.0]))?.unwrap();
    assert_eq!(pad, [0, 0]);
    assert_eq!(derived, source);
    Ok(())
}

#[test]
fn spread_grows_a_disc_by_its_amount() -> Result<(), SceneError> {
    let source = disc(40, 10.0);
    for amount in [1.0, 2.5, 4.0] {
        let (derived, _) = derive(&source, spread_only(amount, [1.0, 1.0]))?.unwrap();
        let radius = (area(&derived) / std::f64::consts::PI).sqrt();
        assert!(
            (radius - (10.0 + amount)).abs() <= 0.15,
            "spread {amount}: radius {radius}"
        );
    }
    Ok(())
}

#[test]
fn spread_moves_a_straight_edge_exactly() -> Result<(), SceneError> {
    // Edges on the 1/8-pixel grid the test masks are supersampled on.
    for edge in [10.0, 10.25, 10.5, 10.75] {
        let source = mask(30, 4, |x, _| f64::from(u8::from(x < edge)));
        for amount in [1.0, 2.5, 3.0] {
            let (derived, [_, py]) = derive(&source, spread_only(amount, [1.0, 1.0]))?.unwrap();
            // The covered length of a middle row of the source.
            let width = derived.width() as usize;
            let y = 2 + py as usize;
            let row = &derived.pixels()[y * width..(y + 1) * width];
            let length: f64 = row.iter().map(|a| f64::from(*a) / 255.0).sum();
            let grown = length - edge;
            // A whole row also grows to the left of the source's first pixel.
            assert!(
                (grown - 2.0 * amount).abs() <= 0.02,
                "edge {edge}, spread {amount}: {grown}"
            );
        }
    }
    Ok(())
}

#[test]
fn negative_spread_shrinks_and_can_remove_everything() -> Result<(), SceneError> {
    let source = disc(40, 10.0);
    let (derived, pad) = derive(&source, spread_only(-3.0, [1.0, 1.0]))?.unwrap();
    assert_eq!(pad, [0, 0]);
    let radius = (area(&derived) / std::f64::consts::PI).sqrt();
    assert!((radius - 7.0).abs() <= 0.15, "radius {radius}");
    assert!(derive(&source, spread_only(-11.0, [1.0, 1.0]))?.is_none());
    Ok(())
}

#[test]
fn negative_spread_erodes_from_the_mask_edges() -> Result<(), SceneError> {
    // A mask covered to its edges: outside it there is no coverage, so a
    // shrinking spread moves those edges in as well.
    let source = MaskImage::new(12, 8, vec![255; 96])?;
    let (derived, pad) = derive(&source, spread_only(-2.0, [1.0, 1.0]))?.unwrap();
    assert_eq!(pad, [0, 0]);
    let row = |y: usize| &derived.pixels()[y * 12..(y + 1) * 12];
    assert!(row(0).iter().chain(row(1)).all(|&a| a == 0));
    assert_eq!(row(4)[..3], [0, 0, 255]);
    assert_eq!(row(4)[9..], [255, 0, 0]);
    // Eight source rows two frame pixels tall outlast a shrink by four; at
    // one pixel each they do not.
    assert!(derive(&source, spread_only(-4.0, [1.0, 2.0]))?.is_some());
    assert!(derive(&source, spread_only(-4.0, [2.0, 1.0]))?.is_none());
    assert!(derive(&source, spread_only(-8.0, [2.0, 2.0]))?.is_none());
    Ok(())
}

#[test]
fn a_skinny_mask_is_refused_before_its_distances_grow_past_the_limit() -> Result<(), SceneError> {
    // Four million pixels in one row: within the limit itself, but its
    // distances with a border of two would be five rows of it.
    let source = MaskImage::new(4_000_000, 1, vec![255; 4_000_000])?;
    for spread in [-1.0, 1.0] {
        assert_eq!(
            derive(&source, spread_only(spread, [1.0, 1.0])),
            Err(SceneError::CoverageTooLarge)
        );
    }
    // Without a spread there are no distances to hold.
    let blur = Derivation {
        sigma: 0.0,
        spread: 0.0,
        step: [1.0, 1.0],
    };
    assert!(derive(&source, blur)?.is_some());
    Ok(())
}

#[test]
fn spread_distances_stay_within_the_stencil_bound_off_axis() -> Result<(), SceneError> {
    // One covered pixel grown by 20 frame pixels covers the pixel's
    // rectangle widened by a disc of that radius. The chamfer is exact along
    // its stencil's directions and longer between them, by at most 2.75% for
    // square pixels and 8.24% at 2:1, so the grown area stays between that
    // shape shrunk by the bound and the shape itself.
    for (steps, bound) in [([1.0, 1.0], 0.0275), ([2.0, 1.0], 0.0824)] {
        let mut pixels = vec![0u8; 81];
        pixels[40] = 255;
        let source = MaskImage::new(9, 9, pixels)?;
        let (derived, _) = derive(&source, spread_only(20.0, steps))?.unwrap();
        let [wx, wy] = steps;
        let disc = wx * wy + 2.0 * (wx + wy) * 20.0 + std::f64::consts::PI * 400.0;
        let covered = area(&derived) * steps[0] * steps[1];
        let shrunk = disc / ((1.0 + bound) * (1.0 + bound));
        assert!(
            covered >= shrunk * 0.99 && covered <= disc * 1.01,
            "{steps:?}: {covered} of {disc}"
        );
    }
    Ok(())
}

#[test]
fn a_faint_hairline_still_grows() -> Result<(), SceneError> {
    let mut pixels = vec![0u8; 20 * 9];
    pixels[4 * 20..5 * 20].fill(70);
    let source = MaskImage::new(20, 9, pixels)?;
    let (derived, [_, py]) = derive(&source, spread_only(2.0, [1.0, 1.0]))?.unwrap();
    let width = derived.width() as usize;
    let column = |y: usize| derived.pixels()[y * width + width / 2];
    // The line is 70/255 of a pixel thick; grown by two pixels on each
    // side, its neighbors fill and the rows two away keep its fraction.
    let line = 4 + py as usize;
    assert_eq!(column(line), 255);
    assert_eq!(column(line - 1), 255);
    assert_eq!(column(line + 1), 255);
    assert_eq!(column(line - 2), 70);
    assert_eq!(column(line + 2), 70);
    assert_eq!(column(line - 3), 0);
    Ok(())
}

#[test]
fn each_axis_uses_its_own_step() -> Result<(), SceneError> {
    // A source pixel two frame pixels wide: a spread of four frame pixels
    // grows the square by two source pixels across and four down.
    let source = mask(10, 10, |x, y| {
        f64::from(u8::from((3.0..7.0).contains(&x) && (3.0..7.0).contains(&y)))
    });
    let (derived, [px, py]) = derive(&source, spread_only(4.0, [2.0, 1.0]))?.unwrap();
    let (width, height) = (derived.width() as usize, derived.height() as usize);
    let at = |x: usize, y: usize| derived.pixels()[y * width + x];
    let (cx, cy) = (5 + px as usize, 5 + py as usize);
    let across = (0..width).filter(|&x| at(x, cy) > 127).count();
    let down = (0..height).filter(|&y| at(cx, y) > 127).count();
    assert_eq!(across, 4 + 2 * 2);
    assert_eq!(down, 4 + 2 * 4);
    Ok(())
}

#[test]
fn padding_holds_the_blur_and_the_spread() -> Result<(), SceneError> {
    let source = disc(20, 6.0);
    let derivation = Derivation {
        sigma: 3.0,
        spread: 2.0,
        step: [1.0, 1.0],
    };
    let (derived, pad) = derive(&source, derivation)?.unwrap();
    // 2 + 1 (ramp) + 12 (4σ) = 15 frame pixels, plus one.
    assert_eq!(pad, [16, 16]);
    assert_eq!(derived.width(), 20 + 32);
    let width = derived.width() as usize;
    let border: u32 = (0..width)
        .map(|x| u32::from(derived.pixels()[x]))
        .chain((0..width).map(|x| u32::from(derived.pixels()[(width - 1) * width + x])))
        .sum();
    assert_eq!(border, 0, "the outermost rows stay empty");
    Ok(())
}

#[test]
fn oversized_results_and_bad_parameters_are_refused() -> Result<(), SceneError> {
    let source = MaskImage::new(4096, 4096, vec![255; 4096 * 4096])?;
    let derivation = Derivation {
        sigma: 1.0,
        spread: 0.0,
        step: [1.0, 1.0],
    };
    assert!(matches!(
        derive(&source, derivation),
        Err(SceneError::CoverageTooLarge)
    ));
    let small = disc(8, 3.0);
    for bad in [
        Derivation {
            sigma: f64::NAN,
            ..derivation
        },
        Derivation {
            sigma: -1.0,
            ..derivation
        },
        Derivation {
            step: [0.0, 1.0],
            ..derivation
        },
        // Beyond what the spread's `f32` distances hold.
        Derivation {
            step: [1.0e-9, 1.0],
            spread: -1.0,
            ..derivation
        },
        Derivation {
            step: [9.0e38, 9.0e38],
            spread: -1.0,
            sigma: 0.0,
        },
        Derivation {
            spread: -3.0e38,
            ..derivation
        },
    ] {
        assert!(derive(&small, bad).is_err(), "{bad:?}");
        assert!(bad.padding().is_err(), "{bad:?}");
    }
    Ok(())
}

#[test]
fn derivation_is_repeatable() -> Result<(), SceneError> {
    let source = disc(30, 9.0);
    let derivation = Derivation {
        sigma: 7.5,
        spread: 1.5,
        step: [1.0, 1.0],
    };
    assert_eq!(derive(&source, derivation)?, derive(&source, derivation)?);
    Ok(())
}

/// Release timing of the slice-1 gate: a 1 000 × 120 physical-pixel mask
/// with `blur_radius = 24` and `spread = 2` at scale 2.
#[test]
#[ignore = "timing probe; run in release"]
fn derivation_timing_probe() -> Result<(), SceneError> {
    let source = mask(1000, 120, |x, y| {
        // Glyph-like strokes: vertical bars and a horizontal band.
        let bar = (x % 23.0) < 4.0 && (20.0..100.0).contains(&y);
        let band = (55.0..63.0).contains(&y) && (x % 200.0) < 150.0;
        f64::from(u8::from(bar || band))
    });
    let derivation = Derivation {
        sigma: (24.0f64).hypot(0.35),
        spread: 4.0,
        step: [1.0, 1.0],
    };
    let mut times = Vec::new();
    for _ in 0..11 {
        let start = std::time::Instant::now();
        let derived = derive(&source, derivation)?;
        times.push(start.elapsed());
        assert!(derived.is_some());
    }
    times.sort();
    println!("derivation median {:?}, min {:?}", times[5], times[0]);
    Ok(())
}

#[test]
fn rows_and_columns_blur_alike() {
    // A point blurred down the columns, as one lane of many, and along a
    // row agree, at both sides of the switch to a reduced line.
    for sigma in [2.5, 9.0] {
        let n = 101;
        let mut column = vec![0f32; n * 3];
        column[50 * 3 + 1] = 1.0;
        blur_lanes(&mut column, 3, sigma);
        let mut row = vec![0f32; n];
        row[50] = 1.0;
        let mut out = Vec::new();
        blur(&row, &mut out, sigma);
        for i in 0..n {
            assert!(
                (column[i * 3 + 1] - out[i]).abs() < 1e-6,
                "sigma {sigma}, {i}"
            );
            assert_eq!(column[i * 3], 0.0);
        }
    }
}
