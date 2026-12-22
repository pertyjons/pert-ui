use super::*;
use crate::{Corner, PreparedShape, ShapeGeometry};

fn unit_mapping(w: u32, h: u32) -> FrameMapping {
    FrameMapping::new(w, h, Viewport::new(w as f32, h as f32, 1.0).unwrap()).unwrap()
}

#[test]
fn wide_hole_uses_only_the_receiver_span() {
    let map = unit_mapping(100_000, 40);
    let rim = PreparedShadow::inner(
        Rect::new(50_000., 10., 20., 20.).unwrap(),
        Shape::RECTANGLE,
        Shadow::new(Length::from(2)).with_spread(-50_000.).unwrap(),
        None,
        &map,
    )
    .unwrap()
    .unwrap();
    assert_eq!(rim.span(), [49_999, 9, 50_021, 31]);
    assert!(rim.coverage(50_010, 20) < 1e-5);
}

#[test]
fn inner_rim_follows_the_stationary_shape_and_scanlines_match() {
    let map = unit_mapping(160, 160);
    let rect = Rect::new(10., 10., 140., 140.).unwrap();
    let shape = Shape::rounded(Length::from(30));
    let inner = |shadow, clip| {
        PreparedShadow::inner(rect, shape, shadow, clip, &map)
            .unwrap()
            .unwrap()
    };
    let sharp = Shadow::new(Length::ZERO);
    assert!(
        PreparedShadow::inner(rect, shape, sharp, None, &map)
            .unwrap()
            .is_none()
    );
    let rim = inner(Shadow::new(Length::from(8)), None);
    assert_eq!(rim.coverage(10, 10), 0.);
    for (x, y) in [(10, 80), (149, 80), (80, 10), (80, 149)] {
        assert!(rim.coverage(x, y) > 0.35);
    }
    assert!(rim.coverage(80, 80) < 1e-5);
    assert!(rim.coverage(10, 80) > rim.coverage(14, 80));
    rim.for_each_row(|y, start, row| {
        for (i, &coverage) in row.iter().enumerate() {
            let x = start + i as u32;
            assert_eq!(coverage, rim.coverage(x, y));
        }
    });
    let clip = Some(Rect::new(11., 40., 10., 50.).unwrap());
    for shadow in [
        sharp.with_spread(80.).unwrap(),
        sharp.with_offset(Point::new(300., 0.).unwrap()),
        sharp.with_offset(Point::new(30., 0.).unwrap()),
    ] {
        let full = inner(shadow, clip);
        assert_eq!(full.coverage(12, 60), 1.);
        assert_eq!(full.coverage(24, 60), 0.);
    }
}

#[test]
fn large_inner_corners_leave_no_haze_at_the_band_boundary() {
    let map = unit_mapping(300, 300);
    let rim = PreparedShadow::inner(
        Rect::new(0., 0., 300., 300.).unwrap(),
        Shape::rounded(Length::from(60)),
        Shadow::new(Length::from(10)),
        None,
        &map,
    )
    .unwrap()
    .unwrap();
    for x in 70..90 {
        let c = rim.coverage(x, 30);
        assert!(c < 0.0001, "unexpected coverage at {x}: {c}");
    }
    rim.for_each_row(|y, start, row| {
        if y == 30 {
            for x in 70..90 {
                assert_eq!(row[(x - start) as usize], rim.coverage(x, y));
            }
        }
    });
}

#[test]
fn box_shadow_validates_spread() {
    let s = Shadow::new(Length::new(8.0).unwrap());
    assert_eq!(s.blur_radius().get(), 8.0);
    assert_eq!(s.offset(), Point::ZERO);
    assert_eq!(s.spread(), 0.0);
    assert_eq!(s.with_spread(f32::NAN), Err(GeometryError::NonFinite));
    assert_eq!(s.with_spread(f32::INFINITY), Err(GeometryError::NonFinite));
    assert_eq!(
        s.with_spread(f32::NEG_INFINITY),
        Err(GeometryError::NonFinite)
    );
    let s = s
        .with_offset(Point::new(-3.0, 6.0).unwrap())
        .with_spread(-2.0)
        .unwrap();
    assert_eq!(s.offset(), Point::new(-3.0, 6.0).unwrap());
    assert_eq!(s.spread(), -2.0);
}

#[test]
fn collapsed_spread_returns_none() {
    let mapping = unit_mapping(100, 100);
    let rect = Rect::new(20.0, 20.0, 10.0, 10.0).unwrap();
    let shadow = Shadow::new(Length::new(8.0).unwrap())
        .with_spread(-5.0)
        .unwrap();
    assert_eq!(
        PreparedShadow::new(rect, Shape::RECTANGLE, shadow, None, &mapping).unwrap(),
        None
    );
}

#[test]
fn zero_blur_matches_prepared_shape_pixel_for_pixel() {
    let mapping = unit_mapping(120, 120);
    let rect = Rect::new(20.0, 25.0, 60.0, 45.0).unwrap();
    let shape = Shape::rounded(Length::new(10.0).unwrap())
        .with_corner(
            CornerPosition::TopRight,
            Corner::cut(Length::new(14.0).unwrap()),
        )
        .with_corner(CornerPosition::BottomLeft, Corner::SQUARE);
    let shadow = Shadow::new(Length::new(0.0).unwrap());
    let ps = PreparedShadow::new(rect, shape, shadow, None, &mapping)
        .unwrap()
        .unwrap();
    let shape_prep = PreparedShape::new(&ShapeGeometry::Rect { rect, shape }, None, None, &mapping)
        .unwrap()
        .unwrap();
    assert_eq!(ps.span(), shape_prep.span());
    let [x0, y0, x1, y1] = ps.span();
    for y in y0..y1 {
        for x in x0..x1 {
            assert_eq!(
                ps.coverage(x, y),
                shape_prep.coverage(x, y).outer(),
                "mismatch at ({x}, {y})"
            );
        }
    }
}

#[test]
fn spread_adjusts_round_and_cut_corners_and_keeps_square_square() {
    let mapping = unit_mapping(200, 200);
    let rect = Rect::new(50.0, 50.0, 60.0, 60.0).unwrap();
    let shape = Shape::RECTANGLE
        .with_corner(
            CornerPosition::TopLeft,
            Corner::round(Length::new(10.0).unwrap()),
        )
        .with_corner(
            CornerPosition::TopRight,
            Corner::cut(Length::new(10.0).unwrap()),
        );
    let expanded = Shadow::new(Length::new(0.0).unwrap())
        .with_spread(4.0)
        .unwrap();
    let ps = PreparedShadow::new(rect, shape, expanded, None, &mapping)
        .unwrap()
        .unwrap();
    let c = ps.parameters().boundary().corners();
    assert_eq!(c[0].kind(), CornerKind::Round);
    assert!((c[0].size() - 14.0).abs() < 1e-4);
    assert_eq!(c[1].kind(), CornerKind::Cut);
    let expected_cut = 10.0 + (2.0 - std::f32::consts::SQRT_2) * 4.0;
    assert!((c[1].size() - expected_cut).abs() < 1e-4);
    assert_eq!(c[2].kind(), CornerKind::Square);
    assert_eq!(c[2].size(), 0.0);
    assert_eq!(c[3].kind(), CornerKind::Square);
    assert_eq!(c[3].size(), 0.0);
}

#[test]
fn four_sigma_span_has_no_visible_srgb_glow_seam() {
    let mapping = unit_mapping(200, 200);
    let rect = Rect::new(80.0, 80.0, 40.0, 40.0).unwrap();
    let shadow = Shadow::new(Length::new(16.0).unwrap());
    let ps = PreparedShadow::new(rect, Shape::RECTANGLE, shadow, None, &mapping)
        .unwrap()
        .unwrap();
    let [x0, y0, x1, y1] = ps.span();
    // Check perimeter pixels of the span: even encoded as sRGB white-on-black
    // (12.92 * c * 255), coverage at the boundary must stay below 0.5/255.
    for x in x0..x1 {
        for y in [y0, y1 - 1] {
            let c = ps.coverage(x, y);
            let srgb_byte = 12.92 * c * 255.0;
            assert!(
                srgb_byte < 0.5,
                "visible glow seam at ({x}, {y}): linear={c}, srgb={srgb_byte}"
            );
        }
    }
}

#[test]
fn solid_box_matches_formula_for_round_and_cut_corners() {
    let mapping = unit_mapping(260, 260);
    let rect = Rect::new(30.0, 30.0, 200.0, 200.0).unwrap();
    for shape in [
        Shape::rounded(Length::new(40.0).unwrap()),
        Shape::RECTANGLE
            .with_corner(
                CornerPosition::TopLeft,
                Corner::cut(Length::new(35.0).unwrap()),
            )
            .with_corner(
                CornerPosition::BottomRight,
                Corner::round(Length::new(30.0).unwrap()),
            ),
    ] {
        for blur in [0.0f32, 2.0, 8.0, 16.0] {
            let shadow = Shadow::new(Length::new(blur).unwrap());
            let ps = PreparedShadow::new(rect, shape, shadow, None, &mapping)
                .unwrap()
                .unwrap();
            let Some([bx0, by0, bx1, by1]) = ps.solid_box() else {
                continue;
            };
            // Verify directly against the non-shortcut evaluation at corners of solid_box.
            let sigma = ps.parameters().sigma();
            for y in [by0, by1 - 1] {
                for x in [bx0, bx1 - 1] {
                    assert_eq!(ps.coverage(x, y), 1.0);
                    let px = (x - ps.span()[0]) as f32 + 0.5;
                    let py = (y - ps.span()[1]) as f32 + 0.5;
                    let direct = if sigma == 0.0 {
                        ramp(ps.parameters().boundary().distance([px, py]).0)
                    } else {
                        let inv_s = 1.0 / sigma;
                        let inv_s2 = inv_s * FRAC_1_SQRT_2;
                        let gx = gauss_interval(
                            px,
                            ps.parameters().boundary().edges()[0],
                            ps.parameters().boundary().edges()[2],
                            inv_s2,
                        );
                        ps.eval_blurred(px, py, gx, inv_s, inv_s2)
                    };
                    assert!(
                        direct >= 0.999,
                        "solid_box leak at ({x}, {y}) blur={blur}: direct={direct}"
                    );
                }
            }
        }
    }
}

#[test]
fn for_each_row_matches_coverage_bit_for_bit() {
    let mapping = unit_mapping(160, 160);
    let rect = Rect::new(30.0, 30.0, 100.0, 100.0).unwrap();
    let shapes = [
        Shape::RECTANGLE,
        Shape::rounded(Length::new(14.0).unwrap()),
        Shape::RECTANGLE
            .with_corner(
                CornerPosition::TopLeft,
                Corner::round(Length::new(70.0).unwrap()),
            )
            .with_corner(
                CornerPosition::BottomRight,
                Corner::round(Length::new(70.0).unwrap()),
            ),
        Shape::RECTANGLE
            .with_corner(
                CornerPosition::TopLeft,
                Corner::cut(Length::new(20.0).unwrap()),
            )
            .with_corner(
                CornerPosition::BottomLeft,
                Corner::round(Length::new(12.0).unwrap()),
            ),
    ];
    for shape in shapes {
        for blur in [0.0f32, 0.25, 4.0, 12.0] {
            let shadow =
                Shadow::new(Length::new(blur).unwrap()).with_offset(Point::new(1.5, 3.25).unwrap());
            let ps = PreparedShadow::new(rect, shape, shadow, None, &mapping)
                .unwrap()
                .unwrap();
            let mut visited = 0usize;
            ps.for_each_row(|y, x_start, slice| {
                for (i, &cov) in slice.iter().enumerate() {
                    let x = x_start + i as u32;
                    assert_eq!(
                        cov.to_bits(),
                        ps.coverage(x, y).to_bits(),
                        "row mismatch at ({x}, {y}) blur={blur}"
                    );
                    visited += 1;
                }
            });
            let [x0, y0, x1, y1] = ps.span();
            let total = ((x1 - x0) * (y1 - y0)) as usize;
            let solid = ps
                .solid_box()
                .map_or(0, |[a, b, c, d]| ((c - a) * (d - b)) as usize);
            assert_eq!(visited + solid, total);
        }
    }
}

#[test]
fn misses_does_not_cull_tiny_positive_blur() {
    let viewport = Viewport::new(100.0, 100.0, 1.0).unwrap();
    let rect = Rect::new(50.0, 20.0, 20.0, 20.0).unwrap();
    // Clip ends 1.0 px left of rect: blur=0.01 has sigma_eff ~ 0.35, 4*sigma ~ 1.4 px.
    let clip = Rect::new(0.0, 0.0, 49.0, 100.0).unwrap();
    let shadow = Shadow::new(Length::new(0.01).unwrap());
    assert!(!shadow.misses(rect, clip, viewport));
    // Far away clip does miss.
    let far = Rect::new(0.0, 0.0, 30.0, 100.0).unwrap();
    assert!(shadow.misses(rect, far, viewport));
}

#[test]
fn out_of_range_blur_rejected() {
    let mapping = unit_mapping(100, 100);
    let rect = Rect::new(10.0, 10.0, 20.0, 20.0).unwrap();
    let shadow = Shadow::new(Length::new(200_000.0).unwrap());
    assert_eq!(
        PreparedShadow::new(rect, Shape::RECTANGLE, shadow, None, &mapping),
        Err(ShapePrepareError::OutOfRange)
    );
}
