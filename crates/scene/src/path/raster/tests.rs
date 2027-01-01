#[test]
fn a_remote_fill_keeps_the_requested_grid() -> Result<(), Box<dyn std::error::Error>> {
    // The left edge is so far away that its own position holds no
    // fraction of a pixel; the grid still has its edges where the phase
    // puts them, 0.501 22 pixels before each whole unit, so the pixel the
    // right edge at 8 crosses is about half covered.
    let far = -(2f64.powi(60));
    let rings = [vec![(far, 0.0), (8.0, 0.0), (8.0, 4.0), (far, 4.0)]];
    let (mask, rect, corner) = rasterize(
        &rings,
        FillRule::NonZero,
        1.0,
        Some(Rect::new(-0.75, 0.0, 64.0, 4.0)?),
        (0.501_22, 0.0),
    )?
    .ok_or("visible fill")?;
    assert!(
        (corner.0 + 0.501_22)
            .rem_euclid(1.0)
            .min(1.0 - (corner.0 + 0.501_22).rem_euclid(1.0))
            < 1e-9
    );
    assert!((f64::from(rect.x()) - corner.0).abs() < 1e-6);
    let last = ((8.0 - corner.0).ceil() as usize) - 1;
    let row = &mask.pixels()[..mask.width() as usize];
    assert_eq!(row[last - 1], 255);
    assert_eq!(row[last], (0.501_22f64 * 255.0).round() as u8);
    assert!(row[last + 1..].iter().all(|value| *value == 0));
    Ok(())
}
#[test]
fn remote_fill_edges_cover_the_entire_local_clip() -> Result<(), Box<dyn std::error::Error>> {
    let rings = [vec![
        (0.0, -1e20),
        (2.0, -1e20),
        (2.0, 100000.0),
        (0.0, 100000.0),
    ]];
    for factor in [1.0, 1.25, 8.0] {
        let (mask, rect, _) = rasterize(
            &rings,
            FillRule::NonZero,
            factor,
            Some(Rect::new(0.0, 0.0, 2.0, 100.0)?),
            (0.0, 0.0),
        )?
        .ok_or("visible fill")?;
        assert_eq!(rect.y(), 0.0);
        assert_eq!(mask.height(), (100.0 * factor) as u32);
        assert!(
            mask.pixels()
                .chunks_exact(mask.width() as usize)
                .all(|row| row[0] == 255)
        );
    }
    Ok(())
}

#[test]
fn subdivision_admission_never_coarsens_or_overallocates() {
    assert_eq!(divisions(15_812.1, MAX_EDGES), Ok(15_813));
    assert_eq!(divisions(10.0, 10), Ok(10));
    for requested in [10.1, f64::INFINITY, f64::NAN] {
        assert_eq!(divisions(requested, 10), Err(PathError::TooLarge));
    }
    assert_eq!(divisions(0.0, 0), Err(PathError::TooLarge));
}

#[test]
fn large_curves_keep_the_physical_chord_tolerance() -> Result<(), Box<dyn std::error::Error>> {
    let p = Point::new;
    let quadratic = crate::PathBuilder::new()
        .move_to(p(-74e6, -27.38e6)?)
        .quad_to(p(26e6, 46.62e6)?, p(126e6, -79.38e6)?)
        .build()?;
    let cubic = crate::PathBuilder::new()
        .move_to(p(-1e5, 0.0)?)
        .cubic_to(p(-2e4, 2e5)?, p(2e4, -2e5)?, p(1e5, 0.0)?)
        .build()?;
    for scale in [1.0, 1.25, 8.0] {
        for (path, is_quad) in [(&quadratic, true), (&cubic, false)] {
            let flattened = flatten(path, CHORD_TOLERANCE / scale)?;
            let points = &flattened[0].points;
            let n = points.len() - 1;
            assert!(n > 1024);
            for (i, chord) in points.windows(2).enumerate() {
                for fraction in [0.25, 0.5, 0.75] {
                    let t = (i as f64 + fraction) / n as f64;
                    let u = 1.0 - t;
                    let exact = if is_quad {
                        add(
                            add(
                                scale_vec((-74e6, -27.38e6), u * u),
                                scale_vec((26e6, 46.62e6), 2.0 * u * t),
                            ),
                            scale_vec((126e6, -79.38e6), t * t),
                        )
                    } else {
                        add(
                            add(
                                scale_vec((-1e5, 0.0), u * u * u),
                                scale_vec((-2e4, 2e5), 3.0 * u * u * t),
                            ),
                            add(
                                scale_vec((2e4, -2e5), 3.0 * u * t * t),
                                scale_vec((1e5, 0.0), t * t * t),
                            ),
                        )
                    };
                    let approximate = add(
                        scale_vec(chord[0], 1.0 - fraction),
                        scale_vec(chord[1], fraction),
                    );
                    assert!(len(sub(exact, approximate)) * scale <= CHORD_TOLERANCE + 1e-6);
                }
            }
        }
    }
    Ok(())
}
fn scale_vec(p: Vec2, factor: f64) -> Vec2 {
    super::scale(p, factor)
}

#[test]
fn an_impossible_curve_count_returns_a_typed_budget_error() -> Result<(), Box<dyn std::error::Error>>
{
    let path = crate::PathBuilder::new()
        .move_to(Point::ZERO)
        .quad_to(Point::new(0.0, f32::MAX)?, Point::new(1.0, 0.0)?)
        .build()?;
    assert_eq!(
        flatten(&path, CHORD_TOLERANCE).err(),
        Some(PathError::TooLarge)
    );
    Ok(())
}

use super::*;
// The work counts exactly the sub-scanlines whose sample an edge covers.
#[test]
fn fill_work_counts_the_sampled_sub_scanlines() {
    let edge = |top: f64, bottom: f64| Edge {
        top,
        bottom,
        x: 0.0,
        slope: 0.0,
        anchor_y: top,
        winding: 1,
    };
    // A whole row holds four samples, at an eighth, three eighths and so on.
    assert_eq!(fill_work(&[edge(0.0, 1.0)], 4), 4.0);
    // A sample on the top edge counts; one on the bottom edge does not.
    assert_eq!(fill_work(&[edge(0.125, 0.375)], 4), 1.0);
    assert_eq!(fill_work(&[edge(0.13, 0.375)], 4), 0.0);
    // Rows outside the mask cost nothing.
    assert_eq!(fill_work(&[edge(-10.0, 10.0)], 2), 8.0);
    // 65 536 edges across 64 rows are exactly the budget.
    let edges: Vec<_> = (0..65_536).map(|_| edge(0.0, 64.0)).collect();
    assert_eq!(
        fill_work(&edges, 64),
        crate::VectorRasterizer::MAX_COVERAGE_WORK as f64
    );
}

// A permitted path alternating across a tall mask would take about a
// billion sub-scanline steps; it is rejected before any coverage work.
#[test]
fn coverage_over_the_work_budget_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let count = 60_000;
    let zigzag = |i: usize| {
        Point::new(
            i as f32 * 2048.0 / count as f32,
            if i.is_multiple_of(2) { 0.0 } else { 4000.0 },
        )
    };
    let points = (0..count).map(zigzag).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        rasterize_fill(
            &Path::polyline(points)?,
            FillRule::NonZero,
            1.0,
            None,
            (0.0, 0.0)
        )
        .err(),
        Some(SceneError::TooComplex)
    );
    Ok(())
}
