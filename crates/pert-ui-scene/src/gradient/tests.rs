use super::*;
#[test]
fn quantization_matches_both_sides_of_every_dithered_byte_boundary() {
    for phase in 0..64 {
        let cuts = thresholds(phase);
        for (i, &first) in cuts[..255].iter().enumerate() {
            let target = crate::color::srgb_decode((i as f64 + 0.5) / 255.);
            assert!(dithered(first.next_down(), dither(phase)) < target);
            assert!(dithered(first, dither(phase)) >= target);
            assert_eq!(quantize(first.next_down(), cuts), i as u8);
            assert_eq!(quantize(first, cuts), (i + 1) as u8);
        }
        // Also cover the independent bin index boundaries and gamut clipping.
        for bin in 0..=4096 {
            let v = bin as f32 / 4096.;
            for value in [v.next_down(), v] {
                assert_eq!(
                    quantize(value, cuts),
                    cuts.partition_point(|&t| t <= value) as u8
                );
            }
        }
        assert_eq!(quantize(-0.2, cuts), 0);
        assert_eq!(quantize(1.2, cuts), 255);
    }
}

#[test]
fn opaque_bytes_require_full_alpha_at_the_sample() {
    let frame = FrameMapping::new(8, 8, crate::Viewport::new(8., 8., 1.).unwrap()).unwrap();
    let ramp = Gradient::linear(
        Point::new(0.5, 0.).unwrap(),
        Point::new(7.5, 0.).unwrap(),
        [(0., Color::WHITE), (1., Color::from_srgb8(1, 2, 3, 0))],
    )
    .unwrap();
    let params = ramp.prepare(&frame).unwrap();
    assert_eq!(ramp.sample_opaque_srgba8(params, 0, 0), Some([255; 4]));
    assert_eq!(ramp.sample_opaque_srgba8(params, 1, 0), None);
    assert_eq!(ramp.sample_opaque_srgba8(params, 7, 0), None);
}

#[test]
fn repeat_seam_and_hard_stop_take_the_right_hand_color() {
    let frame = FrameMapping::new(320, 24, crate::Viewport::new(320., 24., 1.).unwrap()).unwrap();
    let black = Color::from_srgb8(0, 0, 0, 255);
    let start = Point::new(0.5, 0.5).unwrap();
    let repeat = Gradient::linear(
        start,
        Point::new(41.5, 0.5).unwrap(),
        [(0., black), (1., Color::WHITE)],
    )
    .unwrap()
    .with_extend(GradientExtend::Repeat);
    assert!(repeat.sample(repeat.prepare(&frame).unwrap(), 41, 0)[0] < 0.001);
    let hard = Gradient::linear(
        start,
        Point::new(82.5, 0.5).unwrap(),
        [(0., black), (0.5, black), (0.5, Color::WHITE)],
    )
    .unwrap();
    let prepared = hard.prepare(&frame).unwrap();
    assert!(hard.sample(prepared, 40, 0)[0] < 0.001);
    assert!(hard.sample(prepared, 41, 0)[0] > 0.99);
    let stops = [(0., black), (0.5, black), (0.5, Color::WHITE)];
    let diagonal = Gradient::linear(start, Point::new(2.5, 12.5).unwrap(), stops).unwrap();
    assert!(diagonal.sample(diagonal.prepare(&frame).unwrap(), 1, 6)[0] > 0.99);
    let radial = Gradient::radial(start, Size::from([74, 74]), 0., stops).unwrap();
    assert!(radial.sample(radial.prepare(&frame).unwrap(), 12, 35)[0] > 0.99);
    // A hard stop that is the first stop, away from zero, through pixel
    // centers in every cycle: the terms of the side cancel there.
    let white = Color::WHITE;
    let first = [(0.375, black), (0.375, white), (1., black)];
    for extend in [
        GradientExtend::Pad,
        GradientExtend::Repeat,
        GradientExtend::Reflect,
    ] {
        let gradient = Gradient::linear(start, Point::new(16.5, 8.5).unwrap(), first)
            .unwrap()
            .with_extend(extend);
        let prepared = gradient.prepare(&frame).unwrap();
        // 2x + y = 15 is the stop in the first cycle, and the cycle is
        // 40 along that sum.
        // An odd cycle of Reflect runs backwards and is left out.
        let cycles: &[u32] = match extend {
            GradientExtend::Pad => &[0],
            GradientExtend::Repeat => &[0, 1, 2],
            _ => &[0, 2],
        };
        for &cycle in cycles {
            for y in (1..24u32).step_by(2) {
                let sum = 15 + 40 * cycle;
                if y + 2 > sum {
                    continue;
                }
                let x = (sum - y) / 2;
                let on = gradient.sample(prepared, x, y)[0];
                let before = gradient.sample(prepared, x - 1, y)[0];
                assert!(on > 0.99, "{extend:?} cycle {cycle} at ({x}, {y}): {on}");
                assert!(before < 0.01, "{extend:?} before ({x}, {y}): {before}");
            }
        }
    }
    let tiny = Gradient::linear(
        Point::default(),
        Point::new(3. / 65536., 0.).unwrap(),
        [(0., black), (1., Color::WHITE)],
    )
    .unwrap()
    .with_extend(GradientExtend::Repeat);
    assert!(matches!(
        tiny.prepare(&frame),
        Err(GradientError::OutOfRange)
    ));
}

#[test]
fn invalid_geometry_or_stops_are_rejected_before_recording() {
    let a = Point::default();
    let b = Point::new(1., 0.).unwrap();
    let c = Color::WHITE;
    let stops = [(0., c), (1., c)];
    assert_eq!(Gradient::linear(a, a, stops), Err(GradientError::Geometry));
    for offsets in [[-0.1, 1.], [0., 1.1], [0.7, 0.6], [f32::NAN, 1.]] {
        assert_eq!(
            Gradient::linear(a, b, offsets.map(|t| (t, c))),
            Err(GradientError::Stops)
        );
    }
    assert_eq!(
        Gradient::linear(a, b, [(0., c); 17]),
        Err(GradientError::Stops)
    );
    assert_eq!(
        Gradient::linear(a, b, [(0., c); 1]),
        Err(GradientError::Stops)
    );
    assert_eq!(
        Gradient::radial(a, Size::from([0, 1]), 0., stops),
        Err(GradientError::Geometry)
    );
    assert_eq!(
        Gradient::radial(a, Size::from([1, 1]), 1., stops),
        Err(GradientError::Geometry)
    );
    for bad_start in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            Gradient::sweep(a, bad_start, 360., stops),
            Err(GradientError::Geometry)
        );
    }
    for bad_sweep in [0.0, -0.0, -1.0, 360.01, f32::NAN, f32::INFINITY] {
        assert_eq!(
            Gradient::sweep(a, 0., bad_sweep, stops),
            Err(GradientError::Geometry)
        );
    }
}

#[test]
fn sweep_normalizes_start_angle_and_samples_seams_and_modes() {
    use crate::resources::SceneResource;
    let black = Color::from_srgb8(0, 0, 0, 255);
    let white = Color::WHITE;
    let red = Color::from_srgb8(255, 0, 0, 255);
    let blue = Color::from_srgb8(0, 0, 255, 255);
    let stops = [(0.0, black), (1.0, white)];

    // Start-angle normalization maps -0.0, 360.0, -360.0, and tiny negative
    // angles that round up to 360.0 in f32 all to canonical +0.0.
    let zero = Gradient::sweep(Point::new(10., 10.).unwrap(), 0.0, 180.0, stops).unwrap();
    for equivalent in [-0.0, 360.0, -360.0, -1e-6_f32] {
        let g = Gradient::sweep(Point::new(10., 10.).unwrap(), equivalent, 180.0, stops).unwrap();
        assert_eq!(g.geometry(), zero.geometry(), "start {equivalent}");
        assert_eq!(g.content_key(), zero.content_key(), "key {equivalent}");
        if let GradientGeometry::Sweep { start_degrees, .. } = g.geometry() {
            assert_eq!(start_degrees.to_bits(), 0.0f32.to_bits());
        } else {
            panic!("expected sweep geometry");
        }
    }
    let neg_90 = Gradient::sweep(Point::new(10., 10.).unwrap(), -90.0, 90.0, stops).unwrap();
    assert_eq!(
        neg_90.geometry(),
        GradientGeometry::Sweep {
            center: [10.0, 10.0],
            start_degrees: 270.0,
            sweep_degrees: 90.0,
        }
    );

    let frame = FrameMapping::new(64, 64, crate::Viewport::new(64., 64., 1.).unwrap()).unwrap();
    let center = Point::new(32.5, 32.5).unwrap();

    // Exact center evaluates at t = 0 even with a stop inside the 0.001 side() window.
    let near_zero_stop =
        Gradient::sweep(center, 0.0, 360.0, [(0.0, black), (0.001, white)]).unwrap();
    let p = near_zero_stop.prepare(&frame).unwrap();
    assert!(near_zero_stop.sample(p, 32, 32)[0] < 0.01);

    // 45-degree diagonal start ray: pixels along (+k, +k) snap to t = 0,
    // while pixels strictly before it stay near t = 1.
    let diag = Gradient::sweep(center, 45.0, 360.0, [(0.0, black), (1.0, white)]).unwrap();
    let p = diag.prepare(&frame).unwrap();
    for k in [5u32, 13, 25] {
        assert!(
            diag.sample(p, 32 + k, 32 + k)[0] < 0.01,
            "on 45-deg start ray at k={k}"
        );
        assert!(
            diag.sample(p, 32 + k, 32 + k - 1)[0] > 0.85,
            "just before 45-deg start ray at k={k}"
        );
    }

    // Partial 90-degree sweep with Pad and a hard stop at 1.0 holds the
    // final stop color all the way around to the start ray (270 and 355 deg).
    let partial_pad =
        Gradient::sweep(center, 0.0, 90.0, [(0.0, red), (1.0, black), (1.0, blue)]).unwrap();
    let p = partial_pad.prepare(&frame).unwrap();
    // (32, 12) is at 270 deg (-y); (52, 31) is just before 360 deg.
    for (x, y) in [(32, 12), (52, 31), (12, 32)] {
        let c = partial_pad.sample(p, x, y);
        assert!(c[2] > 0.95 && c[0] < 0.02, "pad at ({x},{y}): {c:?}");
    }

    // Repeat with 90 deg: cycle 0 is [0,90), cycle 1 is [90,180), etc.
    let repeat_90 = Gradient::sweep(center, 0.0, 90.0, [(0.0, black), (1.0, white)])
        .unwrap()
        .with_extend(GradientExtend::Repeat);
    let p = repeat_90.prepare(&frame).unwrap();
    assert!(repeat_90.sample(p, 52, 32)[0] < 0.01); // 0 deg
    assert!(repeat_90.sample(p, 32, 52)[0] < 0.01); // 90 deg -> start of cycle 1
    assert!(repeat_90.sample(p, 12, 32)[0] < 0.01); // 180 deg -> start of cycle 2
    assert!(repeat_90.sample(p, 32, 12)[0] < 0.01); // 270 deg -> start of cycle 3
    assert!(repeat_90.sample(p, 52, 31)[0] > 0.9); // ~357 deg -> end of cycle 3

    // Reflect with odd divisor 120 deg: 3 cycles -> cycle 0 [0,120) forward,
    // cycle 1 [120,240) backward, cycle 2 [240,360) forward (seam at 360->0).
    let reflect_120 = Gradient::sweep(center, 0.0, 120.0, [(0.0, black), (1.0, white)])
        .unwrap()
        .with_extend(GradientExtend::Reflect);
    let p = reflect_120.prepare(&frame).unwrap();
    assert!(reflect_120.sample(p, 52, 32)[0] < 0.01); // 0 deg -> 0
    let mid = reflect_120.sample(p, 12, 32)[0];
    assert!(mid > 0.08 && mid < 0.20, "180 deg Oklab midpoint: {mid}"); // 180 deg -> mid reverse (L=0.5 -> ~0.125 linear)
    assert!(reflect_120.sample(p, 52, 31)[0] > 0.9); // ~357 deg -> near 1 (odd seam)

    // OutOfRange for narrow spans whose angular uncertainty exceeds gap / 1024,
    // or huge centers; 1.0 deg with 2 stops remains within the precision budget.
    let one_deg = Gradient::sweep(center, 0.0, 1.0, stops).unwrap();
    assert!(one_deg.prepare(&frame).is_ok());
    for narrow in [0.1, 1e-4] {
        let tiny_span = Gradient::sweep(center, 0.0, narrow, stops).unwrap();
        assert_eq!(tiny_span.prepare(&frame), Err(GradientError::OutOfRange));
    }
    let far_center =
        Gradient::sweep(Point::new(5_000_000.0, 0.0).unwrap(), 0.0, 90.0, stops).unwrap();
    assert_eq!(far_center.prepare(&frame), Err(GradientError::OutOfRange));
}

/// Asserts that a row equals its pixels sampled one by one. Returns false for
/// a ramp that the frame cannot represent.
fn assert_row(ramp: &Gradient, frame: &FrameMapping, x: u32, y: u32, width: usize) -> bool {
    let Ok(params) = ramp.prepare(frame) else {
        return false;
    };
    let mut row = vec![[0; 4]; width];
    let opaque = ramp.sample_opaque_srgba8_row(params, x, y, &mut row);
    let pixels: Option<Vec<_>> = (x..)
        .take(width)
        .map(|x| ramp.sample_opaque_srgba8(params, x, y))
        .collect();
    assert_eq!(opaque, pixels.is_some(), "{ramp:?} at {x}, {y}");
    if let Some(pixels) = pixels {
        assert!(row == pixels, "{ramp:?} at {x}, {y}");
    }
    true
}

#[test]
fn opaque_rows_equal_their_pixels() -> Result<(), Box<dyn std::error::Error>> {
    // A fixed xorshift sequence keeps the cases reproducible.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    let mut compared = 0;
    for case in 0..600 {
        let scale = [1_f32, 1.25, 1.5, 2.][random(4) as usize];
        let frame = FrameMapping::new(
            640,
            480,
            crate::Viewport::new(640. / scale, 480. / scale, f64::from(scale))?,
        )?;
        // Offsets on a coarse grid produce hard stops and shared end offsets.
        let mut offsets: Vec<_> = (0..2 + random(5))
            .map(|_| random(17) as f32 / 16.)
            .collect();
        offsets.sort_by(f32::total_cmp);
        let stops: Vec<_> = offsets
            .into_iter()
            .map(|offset| {
                let mut channel = || random(256) as u8;
                let rgb = [channel(), channel(), channel()];
                let alpha = if case % 10 == 0 { 200 } else { 255 };
                (offset, Color::from_srgb8(rgb[0], rgb[1], rgb[2], alpha))
            })
            .collect();
        let mut point = |span: u64| {
            let mut value = || random(span * 8) as f32 / 8. - span as f32 / 4.;
            Point::new(value(), value())
        };
        // Short axes leave most of the row beyond the ramp, long ones inside.
        let span = [8, 100, 900][case % 3];
        let Ok(ramp) = Gradient::linear(point(span)?, point(span)?, stops) else {
            continue;
        };
        for space in [
            GradientSpace::Oklab,
            GradientSpace::Linear,
            GradientSpace::Srgb,
        ] {
            let ramp = ramp.clone().with_space(space);
            let (x, y) = (random(40) as u32, random(480) as u32);
            compared += u32::from(assert_row(&ramp, &frame, x, y, 1 + random(600) as usize));
        }
        for extend in [GradientExtend::Repeat, GradientExtend::Reflect] {
            compared += u32::from(assert_row(
                &ramp.clone().with_extend(extend),
                &frame,
                3,
                7,
                200,
            ));
        }
    }
    assert!(compared > 2000, "only {compared} rows were compared");
    Ok(())
}

#[test]
fn opaque_rows_equal_their_pixels_across_exact_stops_and_other_geometry()
-> Result<(), Box<dyn std::error::Error>> {
    let frame = FrameMapping::new(256, 64, crate::Viewport::new(256., 64., 1.)?)?;
    let [dark, light] = [
        Color::from_srgb8(4, 17, 47, 255),
        Color::from_srgb8(245, 220, 193, 255),
    ];
    let stops = [(0., dark), (0.5, light), (0.5, dark), (1., Color::WHITE)];
    // Pixel centers lie exactly on the stops of the first two ramps.
    for ramp in [
        Gradient::linear(Point::new(0.5, 0.5)?, Point::new(32.5, 16.5)?, stops)?,
        Gradient::linear(Point::new(200.5, 40.5)?, Point::new(8.5, 8.5)?, stops)?,
        Gradient::linear(Point::default(), Point::new(200., 0.)?, stops)?,
        Gradient::linear(Point::default(), Point::new(0., 60.)?, stops)?,
        Gradient::radial(
            Point::new(100., 30.)?,
            crate::Size::new(80., 25.)?,
            0.2,
            stops,
        )?,
        Gradient::sweep(Point::new(100., 30.)?, 30., 300., stops)?,
    ] {
        for y in 0..64 {
            assert!(assert_row(&ramp, &frame, 0, y, 256));
        }
    }
    let ramp = Gradient::linear(Point::default(), Point::new(9., 9.)?, stops)?;
    assert!(ramp.sample_opaque_srgba8_row(ramp.prepare(&frame)?, 0, 0, &mut []));
    Ok(())
}

#[test]
fn opaque_rows_reach_the_last_column_of_the_widest_frame() -> Result<(), Box<dyn std::error::Error>>
{
    let frame = FrameMapping::new(u32::MAX, 1024, crate::Viewport::new(1024., 1024., 1.)?)?;
    let stops = [(0., Color::WHITE), (1., Color::from_srgb8(4, 17, 47, 255))];
    let ramp = Gradient::linear(Point::default(), Point::new(1024., 1024.)?, stops)?;
    for ramp in [ramp.clone(), ramp.with_extend(GradientExtend::Repeat)] {
        let params = ramp.prepare(&frame)?;
        for width in [1, 7, 8, 9] {
            let x = u32::MAX - width;
            let mut row = vec![[0; 4]; width as usize];
            assert!(ramp.sample_opaque_srgba8_row(params, x, 0, &mut row));
            for (i, pixel) in row.iter().enumerate() {
                let single = ramp.sample_opaque_srgba8(params, x + i as u32, 0);
                assert_eq!(Some(*pixel), single, "{width}, {i}");
            }
        }
    }
    Ok(())
}
