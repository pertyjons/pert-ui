use super::super::{layers, retained::RetainedGeometry, shadows, shapes};
use super::*;
use pert_ui_runtime::{
    Color, Component, DrawError, Element, Gradient, ImageSampling, Length, MaskImage, Opacity,
    Painter, Path, Point, RasterImage, Rect, RuntimeError, Shadow, Shape, ShapeStyle, StrokeStyle,
    UpdateContext, Viewport,
};
use pert_ui_scene::PhysicalExtent;
use std::time::Duration;

fn approx_eq(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1e-5,
        "expected {expected}, got {actual}"
    );
}

fn read_f32_le(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_f32_ne(bytes: &[u8], offset: usize) -> f32 {
    f32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn scene_of(
    width: f32,
    height: f32,
    paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
) -> Result<DisplayList, Box<dyn std::error::Error>> {
    type PaintFn = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;
    struct F(PaintFn);
    impl Component for F {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            (self.0)(painter)
        }
    }
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(width, height, 1.0)?)?;
    ui.mount_tree(Element::new("f", F(Box::new(paint))))?;
    ui.flush(Duration::ZERO)?;
    Ok(ui.paint()?)
}

#[test]
fn target_spec_visible_rect_handles_clipping_offscreen_and_extreme_origins() {
    let att = PhysicalExtent::new(400, 300);
    let frame = PhysicalExtent::new(100, 80);

    // Full attachment.
    let full = TargetSpec::full(att);
    assert_eq!(full.attachment_size(), att);
    assert_eq!(full.frame_extent(), att);
    assert_eq!(full.origin(), [0, 0]);
    assert!(full.is_full_attachment());
    assert_eq!(full.visible_rect(), Some([0, 0, 400, 300]));

    // Sub-viewport fully inside.
    let inside = TargetSpec::sub_viewport(att, frame, [50, 40]);
    assert!(!inside.is_full_attachment());
    assert_eq!(inside.origin(), [50, 40]);
    assert_eq!(inside.visible_rect(), Some([50, 40, 100, 80]));

    // Partially clipped on right/bottom.
    let clip_rb = TargetSpec::sub_viewport(att, frame, [350, 260]);
    assert_eq!(clip_rb.visible_rect(), Some([350, 260, 50, 40]));

    // Negative origin partially clipped on left/top.
    let clip_lt = TargetSpec::sub_viewport(att, frame, [-20, -15]);
    assert_eq!(clip_lt.visible_rect(), Some([0, 0, 80, 65]));

    // Negative origin larger than attachment covers whole attachment.
    let cover = TargetSpec::sub_viewport(att, PhysicalExtent::new(500, 400), [-50, -50]);
    assert_eq!(cover.visible_rect(), Some([0, 0, 400, 300]));

    // Completely offscreen on every side, including exact boundary touches.
    for origin in [
        [400, 0],
        [0, 300],
        [500, 500],
        [-100, 0],
        [0, -80],
        [-200, -200],
    ] {
        assert_eq!(
            TargetSpec::sub_viewport(att, frame, origin).visible_rect(),
            None,
            "origin {origin:?} must be offscreen"
        );
    }

    // Empty attachment or empty frame extent.
    assert_eq!(
        TargetSpec::full(PhysicalExtent::new(0, 100)).visible_rect(),
        None
    );
    assert_eq!(
        TargetSpec::sub_viewport(PhysicalExtent::new(100, 0), frame, [0, 0]).visible_rect(),
        None
    );
    assert_eq!(
        TargetSpec::sub_viewport(att, PhysicalExtent::new(100, 0), [10, 10]).visible_rect(),
        None
    );

    // Extreme i32::MIN / i32::MAX origins never overflow.
    assert_eq!(
        TargetSpec::sub_viewport(att, frame, [i32::MIN, i32::MIN]).visible_rect(),
        None
    );
    assert_eq!(
        TargetSpec::sub_viewport(att, frame, [i32::MAX, i32::MAX]).visible_rect(),
        None
    );
    assert_eq!(
        TargetSpec::sub_viewport(
            att,
            PhysicalExtent::new(u32::MAX, u32::MAX),
            [i32::MAX, i32::MAX]
        )
        .visible_rect(),
        None
    );
    // i32::MIN (-2^31) + u32::MAX (2^32 - 1) = 2^31 - 1 > 400 -> covers full attachment.
    assert_eq!(
        TargetSpec::sub_viewport(
            att,
            PhysicalExtent::new(u32::MAX, u32::MAX),
            [i32::MIN, i32::MIN]
        )
        .visible_rect(),
        Some([0, 0, 400, 300])
    );
}

#[test]
fn target_spec_extent_validation_checks_attachment_and_visible_frame() {
    let max_dim = 4096;
    assert_eq!(
        validate_target_spec(TargetSpec::full(PhysicalExtent::new(4096, 4096)), max_dim),
        Ok(())
    );
    assert_eq!(
        validate_target_spec(TargetSpec::full(PhysicalExtent::new(0, 9999)), max_dim),
        Ok(())
    );
    assert!(matches!(
        validate_target_spec(TargetSpec::full(PhysicalExtent::new(4097, 100)), max_dim),
        Err(LimitError::SurfaceExtent {
            width: 4097,
            height: 100,
            max: 4096
        })
    ));
    // Oversized attachment is rejected even when the sub-viewport is offscreen.
    assert!(matches!(
        validate_target_spec(
            TargetSpec::sub_viewport(
                PhysicalExtent::new(5000, 100),
                PhysicalExtent::new(100, 100),
                [6000, 0]
            ),
            max_dim
        ),
        Err(LimitError::SurfaceExtent {
            width: 5000,
            height: 100,
            max: 4096
        })
    ));
    // Oversized frame_extent is rejected when visible.
    assert!(matches!(
        validate_target_spec(
            TargetSpec::sub_viewport(
                PhysicalExtent::new(100, 100),
                PhysicalExtent::new(5000, 100),
                [0, 0]
            ),
            max_dim
        ),
        Err(LimitError::SurfaceExtent {
            width: 5000,
            height: 100,
            max: 4096
        })
    ));
    // Oversized frame_extent that is completely offscreen emits no passes and is allowed.
    assert_eq!(
        validate_target_spec(
            TargetSpec::sub_viewport(
                PhysicalExtent::new(100, 100),
                PhysicalExtent::new(5000, 100),
                [200, 0]
            ),
            max_dim
        ),
        Ok(())
    );
}

#[test]
fn sub_viewport_encodes_all_pipeline_stages_for_positive_and_negative_origins()
-> Result<(), Box<dyn std::error::Error>> {
    let mask = MaskImage::new(2, 2, vec![255; 4])?;
    let image = RasterImage::from_srgba8(2, 2, vec![255; 16])?;
    let gradient = Gradient::linear(
        Point::new(0.0, 0.0)?,
        Point::new(100.0, 0.0)?,
        [(0.0, Color::ACCENT), (1.0, Color::WHITE)],
    )?;
    let path = Path::polyline([Point::new(10.0, 10.0)?, Point::new(50.0, 10.0)?])?;
    let stroke_style = StrokeStyle::new(Length::from(4));

    // 1. Plain scene (no layers) exercising FillRect, DrawMask, DrawImage,
    // DrawShape, DrawShadow, DrawVector (stroke), and Gradient.
    let plain = scene_of(100.0, 80.0, {
        let mask = mask.clone();
        let image = image.clone();
        let gradient = gradient.clone();
        let path = path.clone();
        move |p| {
            p.fill_rect(Rect::new(10.0, 20.0, 30.0, 20.0)?, Color::ACCENT);
            p.draw_mask(&mask, Rect::new(5.0, 5.0, 20.0, 10.0)?, gradient.clone());
            p.draw_image(
                &image,
                Rect::new(60.0, 10.0, 20.0, 20.0)?,
                ImageSampling::Nearest,
            );
            p.draw_shape(
                Rect::new(12.0, 14.0, 10.0, 10.0)?,
                Shape::rounded(Length::from(2)),
                ShapeStyle::fill(Color::WHITE),
            )?;
            p.shadow_shape(
                Rect::new(20.0, 25.0, 12.0, 12.0)?,
                Shape::rounded(Length::from(2)),
                Shadow::new(Length::from(0)),
                Color::from_linear(0.0, 0.0, 0.0, 1.0)?,
            );
            p.stroke_path(&path, stroke_style, Color::WHITE)?;
            Ok(())
        }
    })?;
    let plain_lowered = pert_ui_scene::VectorRasterizer::default().prepare_fills(&plain)?;

    // 2. Layered scene with depth-1 LayerClip containing a nested depth-2 layer.
    let layered = scene_of(100.0, 80.0, {
        let gradient = gradient.clone();
        move |p| {
            p.with_shape_clip(
                Rect::new(10.0, 10.0, 60.0, 50.0)?,
                Shape::rounded(Length::from(6)),
                |p| {
                    p.draw_shape(
                        Rect::new(12.0, 12.0, 20.0, 20.0)?,
                        Shape::rounded(Length::from(2)),
                        ShapeStyle::fill(gradient.clone()),
                    )?;
                    p.with_opacity(Opacity::new(0.5)?, |p| {
                        p.fill_rect(Rect::new(20.0, 20.0, 20.0, 20.0)?, Color::WHITE);
                        Ok(())
                    })
                },
            )
        }
    })?;
    let layered_lowered = pert_ui_scene::VectorRasterizer::default().prepare_fills(&layered)?;

    let att_w = 400u32;
    let att_h = 300u32;
    let att = PhysicalExtent::new(att_w, att_h);
    let frame = PhysicalExtent::new(100, 80);

    for origin in [[50, 40], [-20, -15]] {
        let target = TargetSpec::sub_viewport(att, frame, origin);
        let ox = f64::from(origin[0]);
        let oy = f64::from(origin[1]);
        let expected_ndc = |x0: f64, y0: f64, x1: f64, y1: f64| {
            [
                (2.0 * (x0 + ox) / f64::from(att_w) - 1.0) as f32,
                (1.0 - 2.0 * (y0 + oy) / f64::from(att_h)) as f32,
                (2.0 * (x1 + ox) / f64::from(att_w) - 1.0) as f32,
                (1.0 - 2.0 * (y1 + oy) / f64::from(att_h)) as f32,
            ]
        };

        // --- Plain scene verification ---
        let (encoded, plan) =
            RetainedGeometry::default().prepare_for_target(&plain_lowered, target, u64::MAX)?;

        // Gradient shift slot 0 MUST equal +origin because gradients.wgsl
        // computes `pixel = raw_pixel - layer_offset.xy`.
        assert_eq!(
            plan.gradient_shifts,
            vec![[origin[0] as f32, origin[1] as f32]]
        );

        // First quad (FillRect at [10, 20, 40, 40]) in `encoded.bytes`:
        // vertices are (l,t), (l,b), (r,t), (r,t), (l,b), (r,b).
        let [el, et, er, eb] = expected_ndc(10.0, 20.0, 40.0, 40.0);
        approx_eq(read_f32_ne(&encoded.bytes, 0), el);
        approx_eq(read_f32_ne(&encoded.bytes, 4), et);
        approx_eq(read_f32_ne(&encoded.bytes, 5 * 32), er);
        approx_eq(read_f32_ne(&encoded.bytes, 5 * 32 + 4), eb);

        // DrawImage quad (3rd quad = vertex index 12..18, rect [60, 10, 80, 30]):
        let [il, it, ir, ib] = expected_ndc(60.0, 10.0, 80.0, 30.0);
        approx_eq(read_f32_ne(&encoded.bytes, 12 * 32), il);
        approx_eq(read_f32_ne(&encoded.bytes, 12 * 32 + 4), it);
        approx_eq(read_f32_ne(&encoded.bytes, 17 * 32), ir);
        approx_eq(read_f32_ne(&encoded.bytes, 17 * 32 + 4), ib);
        // UVs preserved at 0..1.
        approx_eq(read_f32_ne(&encoded.bytes, 12 * 32 + 24), 0.0);
        approx_eq(read_f32_ne(&encoded.bytes, 12 * 32 + 28), 0.0);
        approx_eq(read_f32_ne(&encoded.bytes, 17 * 32 + 24), 1.0);
        approx_eq(read_f32_ne(&encoded.bytes, 17 * 32 + 28), 1.0);

        // Baseline at origin=[0, 0] covering just the UI frame.
        let (baseline, _) = RetainedGeometry::default().prepare_for_target(
            &plain_lowered,
            TargetSpec::full(frame),
            u64::MAX,
        )?;

        // Analytic shape record: compare against baseline span origin.
        assert_eq!(encoded.records.len(), shapes::RECORD_BYTES);
        let base_shape_x0 = read_f32_le(&baseline.records, 16);
        let base_shape_y0 = read_f32_le(&baseline.records, 20);
        let base_shape_x1 =
            (f64::from(read_f32_le(&baseline.records, 8)) + 1.0) * 0.5 * f64::from(frame.width());
        let base_shape_y1 =
            (1.0 - f64::from(read_f32_le(&baseline.records, 12))) * 0.5 * f64::from(frame.height());
        let [sl, st, sr, sb] = expected_ndc(
            f64::from(base_shape_x0),
            f64::from(base_shape_y0),
            base_shape_x1,
            base_shape_y1,
        );
        approx_eq(read_f32_le(&encoded.records, 0), sl);
        approx_eq(read_f32_le(&encoded.records, 4), st);
        approx_eq(read_f32_le(&encoded.records, 8), sr);
        approx_eq(read_f32_le(&encoded.records, 12), sb);
        // Shape origin = span.xy + origin (shapes.wgsl evaluates `input.position.xy - shape.origin.xy`).
        approx_eq(
            read_f32_le(&encoded.records, 16),
            base_shape_x0 + origin[0] as f32,
        );
        approx_eq(
            read_f32_le(&encoded.records, 20),
            base_shape_y0 + origin[1] as f32,
        );

        // Analytic shadow record: compare against baseline span origin.
        assert_eq!(encoded.shadow_records.len(), shadows::RECORD_BYTES);
        let base_shadow_x0 = read_f32_le(&baseline.shadow_records, 16);
        let base_shadow_y0 = read_f32_le(&baseline.shadow_records, 20);
        let base_shadow_x1 = (f64::from(read_f32_le(&baseline.shadow_records, 8)) + 1.0)
            * 0.5
            * f64::from(frame.width());
        let base_shadow_y1 = (1.0 - f64::from(read_f32_le(&baseline.shadow_records, 12)))
            * 0.5
            * f64::from(frame.height());
        let [shl, sht, shr, shb] = expected_ndc(
            f64::from(base_shadow_x0),
            f64::from(base_shadow_y0),
            base_shadow_x1,
            base_shadow_y1,
        );
        approx_eq(read_f32_le(&encoded.shadow_records, 0), shl);
        approx_eq(read_f32_le(&encoded.shadow_records, 4), sht);
        approx_eq(read_f32_le(&encoded.shadow_records, 8), shr);
        approx_eq(read_f32_le(&encoded.shadow_records, 12), shb);
        approx_eq(
            read_f32_le(&encoded.shadow_records, 16),
            base_shadow_x0 + origin[0] as f32,
        );
        approx_eq(
            read_f32_le(&encoded.shadow_records, 20),
            base_shadow_y0 + origin[1] as f32,
        );

        // Stroke composite quad: batch with Source::Stroke(0).
        let stroke_batch = encoded
            .batches
            .iter()
            .find(|b| matches!(b.source, Source::Stroke(0)))
            .expect("stroke batch must exist");
        let first_v = stroke_batch.range.start as usize * 32;
        let base_batch = baseline
            .batches
            .iter()
            .find(|b| matches!(b.source, Source::Stroke(0)))
            .expect("baseline stroke batch");
        let base_v = base_batch.range.start as usize * 32;
        let base_off_x = read_f32_ne(&baseline.bytes, base_v + 24);
        let base_off_y = read_f32_ne(&baseline.bytes, base_v + 28);
        // `stroke_composite.wgsl` loads `vec2<i32>(input.position.xy) + vec2<i32>(input.offset)`.
        // Since `input.position.xy` shifted by `+origin`, `offset` MUST shift by `-origin`!
        approx_eq(
            read_f32_ne(&encoded.bytes, first_v + 24),
            base_off_x - origin[0] as f32,
        );
        approx_eq(
            read_f32_ne(&encoded.bytes, first_v + 28),
            base_off_y - origin[1] as f32,
        );
        // And verify stroke quad left NDC shifted into attachment coordinates.
        let base_ndc_l = read_f32_ne(&baseline.bytes, base_v);
        let frame_x0 = (f64::from(base_ndc_l) + 1.0) * 0.5 * f64::from(frame.width());
        let expected_stroke_l = (2.0 * (frame_x0 + ox) / f64::from(att_w) - 1.0) as f32;
        approx_eq(read_f32_ne(&encoded.bytes, first_v), expected_stroke_l);

        // --- Layered scene verification ---
        let (l_encoded, l_plan) =
            RetainedGeometry::default().prepare_for_target(&layered_lowered, target, u64::MAX)?;
        let (l_base, l_base_plan) = RetainedGeometry::default().prepare_for_target(
            &layered_lowered,
            TargetSpec::full(frame),
            u64::MAX,
        )?;
        assert_eq!(l_plan.layers.len(), 2);
        // Root gradient shift is +origin; child layers' shifts stay in atlas coordinates.
        assert_eq!(
            l_plan.gradient_shifts[0],
            [origin[0] as f32, origin[1] as f32]
        );
        assert_eq!(l_plan.gradient_shifts[1], l_base_plan.gradient_shifts[1]);
        assert_eq!(l_plan.gradient_shifts[2], l_base_plan.gradient_shifts[2]);

        // Depth-1 layer (parent_pass_id == 0): compare against baseline span and clip origin.
        let d1 = &l_plan.layers[0];
        let base_d1 = &l_base_plan.layers[0];
        assert_eq!(d1.parent_pass_id, 0);
        let base_l_x0 =
            (f64::from(read_f32_le(&base_d1.record, 0)) + 1.0) * 0.5 * f64::from(frame.width());
        let base_l_y0 =
            (1.0 - f64::from(read_f32_le(&base_d1.record, 4))) * 0.5 * f64::from(frame.height());
        let base_l_x1 =
            (f64::from(read_f32_le(&base_d1.record, 8)) + 1.0) * 0.5 * f64::from(frame.width());
        let base_l_y1 =
            (1.0 - f64::from(read_f32_le(&base_d1.record, 12))) * 0.5 * f64::from(frame.height());
        let [ll, lt, lr, lb] = expected_ndc(base_l_x0, base_l_y0, base_l_x1, base_l_y1);
        approx_eq(read_f32_le(&d1.record, 0), ll);
        approx_eq(read_f32_le(&d1.record, 4), lt);
        approx_eq(read_f32_le(&d1.record, 8), lr);
        approx_eq(read_f32_le(&d1.record, 12), lb);
        // origin_opacity.xy = clip span origin + root origin.
        let base_clip_x0 = read_f32_le(&base_d1.record, 16);
        let base_clip_y0 = read_f32_le(&base_d1.record, 20);
        approx_eq(read_f32_le(&d1.record, 16), base_clip_x0 + origin[0] as f32);
        approx_eq(read_f32_le(&d1.record, 20), base_clip_y0 + origin[1] as f32);
        // atlas_shift = child_shift - parent_shift = base_atlas_shift - root_origin.
        let base_d1_shift_x = read_f32_le(&base_d1.record, 32);
        let base_d1_shift_y = read_f32_le(&base_d1.record, 36);
        approx_eq(
            read_f32_le(&d1.record, 32),
            base_d1_shift_x - origin[0] as f32,
        );
        approx_eq(
            read_f32_le(&d1.record, 36),
            base_d1_shift_y - origin[1] as f32,
        );

        // Depth-2 layer (parent_pass_id == 1): composites into depth-1 atlas page,
        // so its LayerRecord must be byte-for-byte identical regardless of root origin!
        assert_eq!(l_plan.layers[1].parent_pass_id, 1);
        assert_eq!(l_plan.layers[1].record, l_base_plan.layers[1].record);
        assert_eq!(l_encoded.layer_records.len(), 2 * layers::RECORD_BYTES);
        assert_eq!(l_base.layer_records.len(), 2 * layers::RECORD_BYTES);
    }

    Ok(())
}

#[test]
fn retained_geometry_reencodes_when_origin_or_attachment_size_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let scene = scene_of(100.0, 80.0, |p| {
        p.fill_rect(Rect::new(10.0, 10.0, 20.0, 20.0)?, Color::ACCENT);
        Ok(())
    })?;
    let t1 = TargetSpec::sub_viewport(
        PhysicalExtent::new(200, 200),
        PhysicalExtent::new(100, 80),
        [0, 0],
    );
    let (g1, _) = RetainedGeometry::default().prepare_for_target(&scene, t1, u64::MAX)?;
    assert_eq!(g1.encoded_commands(), 1);

    // Repeating the same TargetSpec reuses all chunks.
    let (g1_repeat, _) = g1.prepare_for_target(&scene, t1, u64::MAX)?;
    assert_eq!(g1_repeat.encoded_commands(), 0);
    assert_eq!(g1_repeat.bytes, g1.bytes);

    // Changing only origin forces re-encoding even with identical scene and frame_extent.
    let t2 = TargetSpec::sub_viewport(
        PhysicalExtent::new(200, 200),
        PhysicalExtent::new(100, 80),
        [20, 10],
    );
    let (g2, _) = g1_repeat.prepare_for_target(&scene, t2, u64::MAX)?;
    assert_eq!(g2.encoded_commands(), 1);
    assert_ne!(g2.bytes, g1.bytes);

    // Changing only attachment_size also forces re-encoding.
    let t3 = TargetSpec::sub_viewport(
        PhysicalExtent::new(400, 200),
        PhysicalExtent::new(100, 80),
        [20, 10],
    );
    let (g3, _) = g2.prepare_for_target(&scene, t3, u64::MAX)?;
    assert_eq!(g3.encoded_commands(), 1);
    assert_ne!(g3.bytes, g2.bytes);
    Ok(())
}

#[test]
fn target_load_chooses_load_op_clear_for_full_and_replace_quad_for_sub_viewport() {
    let bg = Color::from_linear(0.25, 0.5, 1.0, 0.5).expect("valid color");
    let full = TargetSpec::full(PhysicalExtent::new(200, 100));
    let sub = TargetSpec::sub_viewport(
        PhysicalExtent::new(200, 100),
        PhysicalExtent::new(80, 60),
        [50, 20],
    );
    let offscreen = TargetSpec::sub_viewport(
        PhysicalExtent::new(200, 100),
        PhysicalExtent::new(80, 60),
        [300, 20],
    );

    // Full-attachment Load.
    assert_eq!(
        root_pass_plan(full, bg, TargetLoad::Load),
        Some(RootPassPlan {
            scissor: [0, 0, 200, 100],
            load_op: wgpu::LoadOp::Load,
            sub_viewport_clear: None,
        })
    );
    // Full-attachment ClearOpaque uses LoadOp::Clear with alpha 1.0.
    assert_eq!(
        root_pass_plan(full, bg, TargetLoad::ClearOpaque),
        Some(RootPassPlan {
            scissor: [0, 0, 200, 100],
            load_op: wgpu::LoadOp::Clear(wgpu::Color {
                r: 0.25,
                g: 0.5,
                b: 1.0,
                a: 1.0,
            }),
            sub_viewport_clear: None,
        })
    );
    // Full-attachment ClearPremultiplied uses LoadOp::Clear with premultiplied color.
    assert_eq!(
        root_pass_plan(full, bg, TargetLoad::ClearPremultiplied),
        Some(RootPassPlan {
            scissor: [0, 0, 200, 100],
            load_op: wgpu::LoadOp::Clear(wgpu::Color {
                r: 0.125,
                g: 0.25,
                b: 0.5,
                a: 0.5,
            }),
            sub_viewport_clear: None,
        })
    );
    assert!(build_clear_quad(full, bg).is_empty());

    // Sub-viewport Load preserves pixels without any clear quad.
    assert_eq!(
        root_pass_plan(sub, bg, TargetLoad::Load),
        Some(RootPassPlan {
            scissor: [50, 20, 80, 60],
            load_op: wgpu::LoadOp::Load,
            sub_viewport_clear: None,
        })
    );
    // Sub-viewport clears MUST use LoadOp::Load + replace-blend quad so outside pixels survive.
    assert_eq!(
        root_pass_plan(sub, bg, TargetLoad::ClearOpaque),
        Some(RootPassPlan {
            scissor: [50, 20, 80, 60],
            load_op: wgpu::LoadOp::Load,
            sub_viewport_clear: Some(ClearKind::Opaque),
        })
    );
    assert_eq!(
        root_pass_plan(sub, bg, TargetLoad::ClearPremultiplied),
        Some(RootPassPlan {
            scissor: [50, 20, 80, 60],
            load_op: wgpu::LoadOp::Load,
            sub_viewport_clear: Some(ClearKind::Premultiplied),
        })
    );

    let quad = build_clear_quad(sub, bg);
    assert_eq!(quad.len(), 12 * 32);
    // Visible rect [50, 20, 80, 60] inside [200, 100]:
    // l = 2*50/200 - 1 = -0.5, t = 1 - 2*20/100 = 0.6
    // r = 2*130/200 - 1 = 0.3, b = 1 - 2*80/100 = -0.6
    assert_eq!(clear_quad_range(ClearKind::Opaque), 0..6);
    assert_eq!(clear_quad_range(ClearKind::Premultiplied), 6..12);
    // Opaque quad vertices (0..6):
    approx_eq(read_f32_ne(&quad, 0), -0.5);
    approx_eq(read_f32_ne(&quad, 4), 0.6);
    approx_eq(read_f32_ne(&quad, 5 * 32), 0.3);
    approx_eq(read_f32_ne(&quad, 5 * 32 + 4), -0.6);
    approx_eq(read_f32_ne(&quad, 8), 0.25);
    approx_eq(read_f32_ne(&quad, 12), 0.5);
    approx_eq(read_f32_ne(&quad, 16), 1.0);
    approx_eq(read_f32_ne(&quad, 20), 1.0);
    // Premultiplied quad vertices (6..12):
    let p0 = 6 * 32;
    approx_eq(read_f32_ne(&quad, p0), -0.5);
    approx_eq(read_f32_ne(&quad, p0 + 4), 0.6);
    approx_eq(read_f32_ne(&quad, p0 + 8), 0.125);
    approx_eq(read_f32_ne(&quad, p0 + 12), 0.25);
    approx_eq(read_f32_ne(&quad, p0 + 16), 0.5);
    approx_eq(read_f32_ne(&quad, p0 + 20), 0.5);

    // Offscreen or empty targets produce no root pass and no clear quad.
    for load in [
        TargetLoad::Load,
        TargetLoad::ClearOpaque,
        TargetLoad::ClearPremultiplied,
    ] {
        assert_eq!(root_pass_plan(offscreen, bg, load), None);
        assert_eq!(
            root_pass_plan(TargetSpec::full(PhysicalExtent::new(0, 0)), bg, load),
            None
        );
    }
    assert!(build_clear_quad(offscreen, bg).is_empty());
}

#[test]
fn prepared_state_enforces_not_prepared_generation_tokens_and_arc_fast_path()
-> Result<(), Box<dyn std::error::Error>> {
    let target_a = TargetSpec::full(PhysicalExtent::new(64, 64));
    let target_b = TargetSpec::sub_viewport(
        PhysicalExtent::new(128, 128),
        PhysicalExtent::new(64, 64),
        [10, 10],
    );
    let bg_custom = Color::from_linear(0.2, 0.3, 0.4, 1.0)?;
    let scene_a = DisplayList::new(Viewport::new(64.0, 64.0, 1.0)?, bg_custom);
    let scene_b = DisplayList::new(Viewport::new(64.0, 64.0, 1.0)?, Color::WHITE);
    let mapping = frame_mapping(&scene_a, target_a.frame_extent());
    let ids = [9, 2].map(external_id);

    // 1. Fresh state starts unprepared: encode fails with NotPrepared and
    // background falls back to Color::BACKGROUND.
    let mut state = PreparedState::default();
    assert!(!state.is_prepared());
    assert!(state.referenced_external_textures().is_empty());
    assert_eq!(state.background(), Color::BACKGROUND);
    assert_eq!(state.encode_inputs(), Err(RenderError::NotPrepared));
    assert!(!state.matches_ref(&scene_a, target_a));

    // 2. Commit owned scene: encode succeeds with token1 and ref fast path hits.
    state.commit(
        Some(PreparedScene::owned(scene_a.clone())),
        scene_a.clone(),
        mapping,
        target_a,
        ids.to_vec(),
    );
    assert_eq!(state.background(), bg_custom);
    let (token1, got_target, _, preflighted) = state.encode_inputs()?;
    assert_eq!(preflighted, ids);
    assert_eq!(state.referenced_external_textures(), ids);
    assert_eq!(got_target, target_a);
    assert!(state.accepts_submission(token1));
    assert!(state.matches_ref(&scene_a, target_a));
    assert!(!state.matches_ref(&scene_b, target_a));
    assert!(!state.matches_ref(&scene_a, target_b));

    // 3. `try_fast_path_arc` matches equal-value Arc and upgrades stored source
    // to hold a strong reference to it so future clones hit O(1) `Arc::ptr_eq`.
    let arc_a1 = Arc::new(scene_a.clone());
    assert_eq!(Arc::strong_count(&arc_a1), 1);
    assert!(state.try_fast_path_arc(&arc_a1, target_a));
    assert_eq!(
        Arc::strong_count(&arc_a1),
        2,
        "state must retain the caller's Arc after equal-value match"
    );
    // Pointer-identical Arc hits O(1) fast path without creating another clone.
    assert!(state.try_fast_path_arc(&arc_a1, target_a));
    assert_eq!(Arc::strong_count(&arc_a1), 2);
    assert_eq!(state.referenced_external_textures(), ids);
    // Different target or different scene misses fast path.
    assert!(!state.try_fast_path_arc(&arc_a1, target_b));
    let arc_b = Arc::new(scene_b.clone());
    assert!(!state.try_fast_path_arc(&arc_b, target_a));

    // 4. Failed prepare clears prepared state and releases retained Arc:
    // encode returns NotPrepared and background resets to Color::BACKGROUND.
    state.clear();
    assert!(state.referenced_external_textures().is_empty());
    assert_eq!(Arc::strong_count(&arc_a1), 1);
    assert!(!state.is_prepared());
    assert_eq!(state.background(), Color::BACKGROUND);
    assert_eq!(state.encode_inputs(), Err(RenderError::NotPrepared));
    assert!(!state.accepts_submission(token1));
    assert!(!state.matches_ref(&scene_a, target_a));
    assert!(!state.try_fast_path_arc(&arc_a1, target_a));

    // 5. Re-preparing after failure advances generation monotonically so stale
    // token1 is rejected while new token2 is accepted.
    state.commit(
        Some(PreparedScene::Shared(Arc::clone(&arc_a1))),
        scene_a.clone(),
        mapping,
        target_a,
        Vec::new(),
    );
    assert!(state.referenced_external_textures().is_empty());
    let (token2, _, _, _) = state.encode_inputs()?;
    assert_ne!(token2, token1);
    assert!(!state.accepts_submission(token1));
    assert!(state.accepts_submission(token2));

    // 6. Verify stroke atlas `mark_drawn` is gated by `accepts_submission`.
    let stroke_scene = scene_of(64.0, 64.0, |p| {
        let path = Path::polyline([Point::new(4.0, 4.0)?, Point::new(40.0, 40.0)?])?;
        p.stroke_path(&path, StrokeStyle::new(Length::from(2)), Color::WHITE)?;
        Ok(())
    })?;
    let (encoded, _) =
        RetainedGeometry::default().prepare_for_target(&stroke_scene, target_a, u64::MAX)?;
    assert_eq!(encoded.strokes.pages(), 1);
    let mut atlas = strokes::Atlas::default();
    assert!(!atlas.is_drawn());
    if state.accepts_submission(token1) {
        atlas.mark_drawn(&encoded.strokes);
    }
    assert!(
        !atlas.is_drawn(),
        "stale token1 must not mark stroke coverage drawn"
    );
    if state.accepts_submission(token2) {
        atlas.mark_drawn(&encoded.strokes);
    }
    assert!(
        atlas.is_drawn(),
        "current token2 must mark stroke coverage drawn"
    );

    // A second independent renderer at the same generation must reject token2.
    let mut other_state = PreparedState::default();
    other_state.commit(
        None,
        stroke_scene.clone(),
        frame_mapping(&stroke_scene, target_a.frame_extent()),
        target_a,
        Vec::new(),
    );
    other_state.commit(
        None,
        stroke_scene.clone(),
        frame_mapping(&stroke_scene, target_b.frame_extent()),
        target_b,
        Vec::new(),
    );
    assert!(
        !other_state.accepts_submission(token2),
        "token from another SceneRenderer must never be accepted"
    );
    let other_token = other_state.encode_inputs()?.0;
    assert_ne!(other_token, token2);
    assert!(other_state.accepts_submission(other_token));
    assert!(!state.accepts_submission(other_token));
    Ok(())
}

#[test]
fn view_metadata_preflight_checks_dimension_samples_format_and_extent() {
    use super::validate_view_metadata;
    let target = TargetSpec::full(PhysicalExtent::new(128, 64));
    let size = wgpu::Extent3d {
        width: 128,
        height: 64,
        depth_or_array_layers: 1,
    };

    // Exact 2D sRGB match and WebGPU linear-base-to-sRGB-view match pass.
    assert_eq!(
        validate_view_metadata(
            wgpu::TextureFormat::Bgra8UnormSrgb,
            target,
            wgpu::TextureDimension::D2,
            1,
            wgpu::TextureFormat::Bgra8UnormSrgb,
            size,
            1,
        ),
        Ok(())
    );
    assert_eq!(
        validate_view_metadata(
            wgpu::TextureFormat::Bgra8UnormSrgb,
            target,
            wgpu::TextureDimension::D2,
            1,
            wgpu::TextureFormat::Bgra8Unorm,
            size,
            1,
        ),
        Ok(())
    );

    // Wrong dimension, multisampled, or incompatible format family rejected.
    assert!(matches!(
        validate_view_metadata(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            target,
            wgpu::TextureDimension::D3,
            1,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            size,
            1,
        ),
        Err(RenderError::UnsupportedGraphics(_))
    ));
    assert!(matches!(
        validate_view_metadata(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            target,
            wgpu::TextureDimension::D2,
            4,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            size,
            1,
        ),
        Err(RenderError::UnsupportedGraphics(_))
    ));
    assert!(matches!(
        validate_view_metadata(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            target,
            wgpu::TextureDimension::D2,
            1,
            wgpu::TextureFormat::Bgra8UnormSrgb,
            size,
            1,
        ),
        Err(RenderError::UnsupportedGraphics(_))
    ));

    // Single-mip mismatch (larger or smaller) rejected; multi-mip allows smaller mip target.
    let larger = wgpu::Extent3d {
        width: 256,
        height: 128,
        depth_or_array_layers: 1,
    };
    assert!(matches!(
        validate_view_metadata(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            target,
            wgpu::TextureDimension::D2,
            1,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            larger,
            1,
        ),
        Err(RenderError::Graphics(_))
    ));
    assert_eq!(
        validate_view_metadata(
            wgpu::TextureFormat::Rgba8UnormSrgb,
            target,
            wgpu::TextureDimension::D2,
            1,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            larger,
            2,
        ),
        Ok(())
    );
}

#[test]
fn external_texture_batches_separate_by_id_sampling_and_alpha_and_collect_skipped_layers()
-> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_scene::{DrawCommand, ExternalTextureAlpha, ExternalTextureId, QuarterTurn};

    let id1 = ExternalTextureId::from_raw(1).unwrap();
    let id2 = ExternalTextureId::from_raw(2).unwrap();
    let id_skipped = ExternalTextureId::from_raw(3).unwrap();

    let vp = Viewport::new(64.0, 64.0, 1.0)?;
    let mut scene = DisplayList::new(vp, Color::BACKGROUND);
    let rect = Rect::new(0.0, 0.0, 16.0, 16.0)?;
    // Two identical (id1, Linear, Premultiplied) merge into one 12-vertex batch.
    for _ in 0..2 {
        scene.push(DrawCommand::draw_external_texture(
            rect,
            id1,
            ImageSampling::Linear,
            QuarterTurn::None,
            ExternalTextureAlpha::Premultiplied,
            Color::WHITE,
            None,
        ));
    }
    // Same id1 + Linear, different alpha (Opaque) -> separate batch.
    scene.push(DrawCommand::draw_external_texture(
        rect,
        id1,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    // Same id1 + Opaque, different sampling (Nearest) -> separate batch.
    scene.push(DrawCommand::draw_external_texture(
        rect,
        id1,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    // Different id2 -> separate batch.
    scene.push(DrawCommand::draw_external_texture(
        rect,
        id2,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    // Inside a zero-opacity skipped layer -> no batch emitted, STILL collected for preflight!
    scene.push(DrawCommand::push_layer(rect, None, Opacity::TRANSPARENT));
    scene.push(DrawCommand::draw_external_texture(
        rect,
        id_skipped,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));
    scene.push(DrawCommand::PopLayer);

    let collected = collect_external_textures(&scene)?;
    assert_eq!(collected, vec![id1, id2, id_skipped]);

    let target = TargetSpec::full(PhysicalExtent::new(64, 64));
    let (encoded, _) = RetainedGeometry::default().prepare_for_target(&scene, target, u64::MAX)?;
    assert_eq!(encoded.batches.len(), 4);
    assert_eq!(
        encoded.batches[0],
        Batch {
            range: 0..12,
            source: Source::ExternalTexture {
                id: id1,
                filter: 0,
                alpha: ExternalTextureAlpha::Premultiplied,
            },
        }
    );
    assert_eq!(
        encoded.batches[1],
        Batch {
            range: 12..18,
            source: Source::ExternalTexture {
                id: id1,
                filter: 0,
                alpha: ExternalTextureAlpha::Opaque,
            },
        }
    );
    assert_eq!(
        encoded.batches[2],
        Batch {
            range: 18..24,
            source: Source::ExternalTexture {
                id: id1,
                filter: 1,
                alpha: ExternalTextureAlpha::Opaque,
            },
        }
    );
    assert_eq!(
        encoded.batches[3],
        Batch {
            range: 24..30,
            source: Source::ExternalTexture {
                id: id2,
                filter: 1,
                alpha: ExternalTextureAlpha::Opaque,
            },
        }
    );
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn test_device(
    label: &'static str,
) -> Result<(wgpu::Device, wgpu::Queue), Box<dyn std::error::Error>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    }))?;
    Ok(pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some(label),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        },
    ))?)
}

fn filled_triangle_scene() -> Result<DisplayList, Box<dyn std::error::Error>> {
    scene_of(32.0, 32.0, |p| {
        let path = Path::polyline([
            Point::new(2.0, 2.0)?,
            Point::new(20.0, 4.0)?,
            Point::new(8.0, 20.0)?,
        ])?;
        p.fill_path(&path, Default::default(), Color::WHITE)?;
        Ok(())
    })
}

fn external_scene(ids: &[u64]) -> Result<DisplayList, Box<dyn std::error::Error>> {
    let mut scene = DisplayList::new(Viewport::new(32.0, 32.0, 1.0)?, Color::BACKGROUND);
    for (index, &raw) in ids.iter().enumerate() {
        // Repeated IDs differ in sampling and alpha, which must not split them.
        let (sampling, alpha) = if index % 2 == 0 {
            (ImageSampling::Linear, ExternalTextureAlpha::Premultiplied)
        } else {
            (ImageSampling::Nearest, ExternalTextureAlpha::Opaque)
        };
        scene.push(pert_ui_scene::DrawCommand::draw_external_texture(
            Rect::new(0.0, 0.0, 16.0, 16.0)?,
            external_id(raw),
            sampling,
            pert_ui_scene::QuarterTurn::None,
            alpha,
            Color::WHITE,
            None,
        ));
    }
    Ok(scene)
}

fn external_id(raw: u64) -> ExternalTextureId {
    ExternalTextureId::from_raw(raw).expect("test IDs are non-zero")
}

#[test]
fn invisible_external_textures_are_referenced_before_and_after_fill_lowering()
-> Result<(), Box<dyn std::error::Error>> {
    let mut scene = filled_triangle_scene()?;
    let rect = Rect::new(0.0, 0.0, 16.0, 16.0)?;
    let mut draw = |raw, rect, tint, clip| {
        scene.push(pert_ui_scene::DrawCommand::draw_external_texture(
            rect,
            external_id(raw),
            ImageSampling::Linear,
            pert_ui_scene::QuarterTurn::None,
            ExternalTextureAlpha::Premultiplied,
            tint,
            clip,
        ));
    };
    let outside = Rect::new(24.0, 24.0, 4.0, 4.0)?;
    draw(4, rect, Color::WHITE, Some(outside));
    draw(3, rect, Color::from_linear(1.0, 1.0, 1.0, 0.0)?, None);
    draw(2, Rect::new(100.0, 100.0, 8.0, 8.0)?, Color::WHITE, None);
    draw(1, Rect::new(4.0, 4.0, 0.0, 0.0)?, Color::WHITE, None);

    scene.push(pert_ui_scene::DrawCommand::push_layer(
        Rect::new(100.0, 100.0, 8.0, 8.0)?,
        None,
        Opacity::OPAQUE,
    ));
    for command in external_scene(&[6])?.commands() {
        scene.push(*command);
    }
    scene.push(pert_ui_scene::DrawCommand::PopLayer);

    let expected = [4, 3, 2, 1, 6].map(external_id);
    assert_eq!(collect_external_textures(&scene)?, expected);
    let lowered = pert_ui_scene::VectorRasterizer::default().prepare_fills(&scene)?;
    assert_ne!(lowered, scene, "the fill must have been lowered");
    assert_eq!(collect_external_textures(&lowered)?, expected);
    let target = TargetSpec::full(PhysicalExtent::new(32, 32));
    let (encoded, _) =
        RetainedGeometry::default().prepare_for_target(&lowered, target, u64::MAX)?;
    assert!(
        encoded
            .batches
            .iter()
            .chain(encoded.layer_passes.iter().flat_map(|layer| &layer.batches))
            .all(|batch| !matches!(batch.source, Source::ExternalTexture { .. })),
        "every external texture draw must be invisible"
    );
    Ok(())
}

/// Native GPU verification that `referenced_external_textures` follows every
/// preparation, including failed ones, and never the registered bindings.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a hardware GPU; run with --ignored"]
fn native_referenced_external_textures_follow_preparation() -> Result<(), Box<dyn std::error::Error>>
{
    use pert_ui_scene::{DrawCommand, SceneError};

    let (device, queue) = test_device("pert-ui referenced external textures test")?;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = SceneRenderer::new(&SceneShared::new(device.clone(), [format])?, format)?;
    let view = |usage| {
        super::super::compat::create_texture_2d(&device, "referenced-test", 32, 32, format, usage)
            .create_view(&Default::default())
    };
    let output = view(wgpu::TextureUsages::RENDER_ATTACHMENT);
    let source = view(wgpu::TextureUsages::TEXTURE_BINDING);
    let replacement = view(wgpu::TextureUsages::TEXTURE_BINDING);
    let encode = |renderer: &SceneRenderer| {
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer
            .encode(&mut encoder, &output, TargetLoad::Load)
            .map(|_| ())
    };
    let unresolved = |raw| {
        Err(RenderError::Drawing(SceneError::UnresolvedExternalTexture(
            external_id(raw),
        )))
    };

    let target = TargetSpec::full(PhysicalExtent::new(32, 32));
    let [a, b, unreferenced] = [7, 3, 5].map(external_id);
    let both = external_scene(&[7, 3, 7])?;

    // 1. Unprepared, then replaced by each preparation through both entry points.
    assert!(renderer.referenced_external_textures().is_empty());
    assert_eq!(encode(&renderer), Err(RenderError::NotPrepared));
    renderer.prepare(&queue, &both, target)?;
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    renderer.prepare(&queue, &both, target)?;
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    let only_b = Arc::new(external_scene(&[3, 3])?);
    renderer.prepare_arc(&queue, Arc::clone(&only_b), target)?;
    assert_eq!(renderer.referenced_external_textures(), [b]);
    renderer.prepare_arc(&queue, only_b, target)?;
    assert_eq!(renderer.referenced_external_textures(), [b]);
    renderer.prepare_arc(&queue, Arc::new(external_scene(&[])?), target)?;
    assert!(renderer.referenced_external_textures().is_empty());
    assert_eq!(encode(&renderer), Ok(()));

    // 2. Bindings never change the references, and a failed encode can be
    // retried after binding without preparing again.
    renderer.prepare(&queue, &both, target)?;
    assert_eq!(encode(&renderer), unresolved(7));
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    renderer.set_external_texture(a, ExternalTextureBinding::new(&source)?)?;
    assert_eq!(encode(&renderer), unresolved(3));
    renderer.set_external_texture(b, ExternalTextureBinding::new(&source)?)?;
    assert_eq!(encode(&renderer), Ok(()));
    renderer.set_external_texture(a, ExternalTextureBinding::new(&replacement)?)?;
    renderer.set_external_texture(unreferenced, ExternalTextureBinding::new(&source)?)?;
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    assert_eq!(encode(&renderer), Ok(()));
    renderer.prepare(&queue, &external_scene(&[3])?, target)?;
    assert_eq!(renderer.referenced_external_textures(), [b]);
    renderer.prepare(&queue, &both, target)?;
    assert!(renderer.remove_external_texture(b));
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    assert_eq!(encode(&renderer), unresolved(3));
    renderer.clear_external_textures();
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    assert_eq!(encode(&renderer), unresolved(7));

    // 3. Invisible references still have to be bound: a zero-opacity layer,
    // an offscreen frame, and an empty target.
    let mut hidden = DisplayList::new(Viewport::new(32.0, 32.0, 1.0)?, Color::BACKGROUND);
    hidden.push(DrawCommand::push_layer(
        Rect::new(0.0, 0.0, 16.0, 16.0)?,
        None,
        Opacity::TRANSPARENT,
    ));
    for command in external_scene(&[3])?.commands() {
        hidden.push(*command);
    }
    hidden.push(DrawCommand::PopLayer);
    let extent = PhysicalExtent::new(32, 32);
    for target in [
        target,
        TargetSpec::sub_viewport(extent, extent, [1000, 1000]),
        TargetSpec::full(PhysicalExtent::new(0, 0)),
    ] {
        renderer.clear_external_textures();
        renderer.prepare(&queue, &hidden, target)?;
        assert_eq!(renderer.referenced_external_textures(), [b], "{target:?}");
        assert_eq!(encode(&renderer), unresolved(3), "{target:?}");
        renderer.set_external_texture(b, ExternalTextureBinding::new(&source)?)?;
        assert_eq!(encode(&renderer), Ok(()), "{target:?}");
    }

    // 4. A preparation that fails before, during, or after fill lowering
    // empties the references through both entry points, and a later one
    // restores them.
    let too_large = PhysicalExtent::new(device.limits().max_texture_dimension_2d + 1, 32);
    let mut missing_vector = external_scene(&[7])?;
    let filled = filled_triangle_scene()?;
    missing_vector.push(filled.commands()[0]);
    let mut unbalanced = external_scene(&[7])?;
    unbalanced.push(DrawCommand::PopLayer);
    type Expected = fn(&RenderError) -> bool;
    let cases: [(_, _, Expected); 3] = [
        (&both, TargetSpec::full(too_large), |error| {
            matches!(error, RenderError::Limit(LimitError::SurfaceExtent { .. }))
        }),
        (&missing_vector, target, |error| {
            matches!(error, RenderError::Drawing(SceneError::MissingVector(_)))
        }),
        (&unbalanced, target, |error| {
            matches!(error, RenderError::Drawing(SceneError::InvalidLayer))
        }),
    ];
    for (scene, target, expected) in cases {
        for shared in [false, true] {
            renderer.prepare(&queue, &both, TargetSpec::full(extent))?;
            assert_eq!(renderer.referenced_external_textures(), [a, b]);
            let failed = if shared {
                renderer.prepare_arc(&queue, Arc::new(scene.clone()), target)
            } else {
                renderer.prepare(&queue, scene, target)
            };
            assert!(failed.as_ref().is_err_and(expected), "{failed:?}");
            assert!(renderer.referenced_external_textures().is_empty());
            assert_eq!(encode(&renderer), Err(RenderError::NotPrepared));
        }
    }
    renderer.prepare(&queue, &both, target)?;
    assert_eq!(renderer.referenced_external_textures(), [a, b]);
    Ok(())
}

/// Native GPU verification for `DrawExternalTexture`: registration, view swap
/// without re-preparing an unchanged `DisplayList`, preflight missing-ID and
/// target-aliasing rejection before touching the encoder, `Opaque` (with alpha
/// 0) vs `Premultiplied`, tint, quarter turns, clips, isolated layers, and
/// CPU/GPU parity.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a hardware GPU; run with --ignored"]
fn native_external_texture_gpu_lifecycle_and_cpu_parity() -> Result<(), Box<dyn std::error::Error>>
{
    use pert_ui_cpu::{CpuRenderer, ExternalTextureResolver, ExternalTextureSnapshot};
    use pert_ui_scene::{
        DrawCommand, ExternalTextureAlpha, ExternalTextureId, QuarterTurn, SceneError,
    };

    let (device, queue) = test_device("pert-ui external texture test")?;

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let shared = SceneShared::new(device.clone(), [format])?;
    let mut renderer = SceneRenderer::new(&shared, format)?;

    let make_tex = |w: u32, h: u32, pixels: &[u8]| {
        let tex = super::super::compat::create_texture_2d(
            &device,
            "external-test",
            w,
            h,
            format,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&Default::default());
        (tex, view)
    };

    let size = 32u32;
    let target_tex = super::super::compat::create_texture_2d(
        &device,
        "target",
        size,
        size,
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let target_view = target_tex.create_view(&Default::default());

    let readback_pixels =
        |renderer: &mut SceneRenderer| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let mut encoder = device.create_command_encoder(&Default::default());
            let token =
                renderer.encode(&mut encoder, &target_view, TargetLoad::ClearPremultiplied)?;
            let row_bytes = (size * 4).div_ceil(256) * 256;
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: u64::from(row_bytes * size),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row_bytes),
                        rows_per_image: Some(size),
                    },
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
            let _ = queue.submit([encoder.finish()]);
            renderer.mark_submitted(token);
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            buf.slice(..).map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(5)),
            });
            rx.recv_timeout(Duration::from_secs(5))??;
            let mapped = buf.slice(..).get_mapped_range()?;
            let mut out = Vec::with_capacity((size * size * 4) as usize);
            for row in 0..size as usize {
                let start = row * row_bytes as usize;
                out.extend_from_slice(&mapped[start..start + (size as usize) * 4]);
            }
            drop(mapped);
            buf.unmap();
            Ok(out)
        };

    let id = ExternalTextureId::from_raw(7).unwrap();
    let id_premul = ExternalTextureId::from_raw(8).unwrap();
    let id_mip = ExternalTextureId::from_raw(9).unwrap();
    // 2x2 texture with zero alpha on red pixel to prove Opaque ignores source alpha 0.
    let pixels_a: [u8; 16] = [
        255, 0, 0, 0, // TL: red, alpha 0
        0, 255, 0, 0, // TR: green, alpha 0
        0, 0, 255, 0, // BL: blue, alpha 0
        255, 255, 0, 0, // BR: yellow, alpha 0
    ];
    let pixels_b: [u8; 16] = [0, 255, 255, 0].repeat(4).try_into().unwrap();
    // 2x2 premultiplied translucent texture (sRGB ~188 = linear ~0.5 with alpha 0.5).
    let pixels_premul: [u8; 16] = [
        188, 0, 0, 128, // TL: 50% premul red
        0, 188, 0, 128, // TR: 50% premul green
        0, 0, 188, 128, // BL: 50% premul blue
        188, 188, 0, 128, // BR: 50% premul yellow
    ];
    let (_tex_a, view_a) = make_tex(2, 2, &pixels_a);
    let (_tex_b, view_b) = make_tex(2, 2, &pixels_b);
    let (_tex_premul, view_premul) = make_tex(2, 2, &pixels_premul);

    // Multi-mip texture: mip 0 is solid red (4x4), mip 1 is solid green (2x2).
    // When minified into a 2x2 rect, GPU MUST still sample mip 0 (red), matching CPU.
    let mip0_red: Vec<u8> = [255u8, 0, 0, 255].repeat(16);
    let mip1_green: Vec<u8> = [0u8, 255, 0, 255].repeat(4);
    let mip_tex = super::super::compat::create_texture_2d_with_mips(
        &device,
        "external-multimip",
        4,
        4,
        2,
        format,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    for (mip, (w, data)) in [(0, (4u32, &mip0_red)), (1, (2u32, &mip1_green))] {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &mip_tex,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(w),
            },
            wgpu::Extent3d {
                width: w,
                height: w,
                depth_or_array_layers: 1,
            },
        );
    }
    let view_mip = mip_tex.create_view(&Default::default());

    let vp = Viewport::new(size as f32, size as f32, 1.0)?;
    let mut scene = DisplayList::new(vp, Color::from_linear(0.0, 0.0, 0.25, 1.0)?);
    // Opaque + Right + Nearest + tint + clip
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(2.0, 2.0, 12.0, 12.0)?,
        id,
        ImageSampling::Nearest,
        QuarterTurn::Right,
        ExternalTextureAlpha::Opaque,
        Color::from_linear(1.0, 1.0, 1.0, 0.75)?,
        Some(Rect::new(4.0, 4.0, 8.0, 8.0)?),
    ));
    // Isolated layer with Opaque + None + Linear
    scene.push(DrawCommand::push_layer(
        Rect::new(16.0, 2.0, 14.0, 12.0)?,
        None,
        Opacity::new(0.5)?,
    ));
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(16.0, 2.0, 14.0, 12.0)?,
        id,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    scene.push(DrawCommand::PopLayer);
    // Premultiplied + Half + Nearest, and Premultiplied + Left + Linear
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(2.0, 16.0, 12.0, 12.0)?,
        id_premul,
        ImageSampling::Nearest,
        QuarterTurn::Half,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(16.0, 16.0, 12.0, 12.0)?,
        id_premul,
        ImageSampling::Linear,
        QuarterTurn::Left,
        ExternalTextureAlpha::Premultiplied,
        Color::from_linear(1.0, 1.0, 1.0, 0.8)?,
        None,
    ));
    // Minified 4x4 multi-mip texture into 2x2 rect -> must sample mip 0 (red, not green).
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(28.0, 28.0, 2.0, 2.0)?,
        id_mip,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));

    let spec = TargetSpec::full(PhysicalExtent::new(size, size));
    renderer.prepare(&queue, &scene, spec)?;
    renderer.set_external_texture(id_premul, ExternalTextureBinding::new(&view_premul)?)?;
    renderer.set_external_texture(id_mip, ExternalTextureBinding::new(&view_mip)?)?;

    // 1. Missing ID fails preflight before touching encoder; encoder remains valid and submittable!
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let _sentinel_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pre-error sentinel pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    assert_eq!(
        renderer.encode(&mut encoder, &target_view, TargetLoad::ClearPremultiplied),
        Err(RenderError::Drawing(SceneError::UnresolvedExternalTexture(
            id
        )))
    );

    // 2. Registering the target itself as the external texture fails preflight with aliasing error.
    renderer.set_external_texture(id, ExternalTextureBinding::new(&target_view)?)?;
    assert!(matches!(
        renderer.encode(&mut encoder, &target_view, TargetLoad::ClearPremultiplied),
        Err(RenderError::Graphics(_))
    ));
    // Submit the encoder from steps 1-2 to prove rejected encodes left it valid.
    let _ = queue.submit([encoder.finish()]);

    // 3. Registering view_a succeeds and matches CPU renderer within 1 step per channel.
    renderer.set_external_texture(id, ExternalTextureBinding::new(&view_a)?)?;
    let gpu_a = readback_pixels(&mut renderer)?;

    struct MapResolver<'a>(Vec<(ExternalTextureId, ExternalTextureSnapshot<'a>)>);
    impl ExternalTextureResolver for MapResolver<'_> {
        fn resolve(&self, id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>> {
            self.0
                .iter()
                .find_map(|(k, snap)| (*k == id).then_some(*snap))
        }
    }
    let mut cpu = CpuRenderer::new();
    let cpu_a = cpu.render_with_external_textures(
        &scene,
        &MapResolver(vec![
            (
                id,
                ExternalTextureSnapshot::from_premultiplied_srgba8(2, 2, &pixels_a)?,
            ),
            (
                id_premul,
                ExternalTextureSnapshot::from_premultiplied_srgba8(2, 2, &pixels_premul)?,
            ),
            (
                id_mip,
                ExternalTextureSnapshot::from_premultiplied_srgba8(4, 4, &mip0_red)?,
            ),
        ]),
    )?;
    for (i, (g, c)) in gpu_a.iter().zip(cpu_a.pixels()).enumerate() {
        assert!(
            (*g as i16 - *c as i16).abs() <= 1,
            "view_a pixel byte {i} diverged: gpu={g}, cpu={c}"
        );
    }

    // 4. Swapping view_a -> view_b under the same ID takes effect WITHOUT calling prepare again!
    renderer.set_external_texture(id, ExternalTextureBinding::new(&view_b)?)?;
    let gpu_b = readback_pixels(&mut renderer)?;
    let cpu_b = cpu.render_with_external_textures(
        &scene,
        &MapResolver(vec![
            (
                id,
                ExternalTextureSnapshot::from_premultiplied_srgba8(2, 2, &pixels_b)?,
            ),
            (
                id_premul,
                ExternalTextureSnapshot::from_premultiplied_srgba8(2, 2, &pixels_premul)?,
            ),
            (
                id_mip,
                ExternalTextureSnapshot::from_premultiplied_srgba8(4, 4, &mip0_red)?,
            ),
        ]),
    )?;
    assert_ne!(gpu_a, gpu_b);
    for (i, (g, c)) in gpu_b.iter().zip(cpu_b.pixels()).enumerate() {
        assert!(
            (*g as i16 - *c as i16).abs() <= 1,
            "view_b pixel byte {i} diverged: gpu={g}, cpu={c}"
        );
    }

    // 5. Missing ID inside a skipped (zero-opacity) layer AND on an offscreen target still fails preflight.
    let missing_id = ExternalTextureId::from_raw(99).unwrap();
    let mut skipped_scene = DisplayList::new(vp, Color::BACKGROUND);
    skipped_scene.push(DrawCommand::push_layer(
        Rect::new(0.0, 0.0, 8.0, 8.0)?,
        None,
        Opacity::new(0.0)?,
    ));
    skipped_scene.push(DrawCommand::draw_external_texture(
        Rect::new(0.0, 0.0, 8.0, 8.0)?,
        missing_id,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));
    skipped_scene.push(DrawCommand::PopLayer);
    let offscreen = TargetSpec::sub_viewport(
        PhysicalExtent::new(size, size),
        PhysicalExtent::new(size, size),
        [1000, 1000],
    );
    renderer.prepare(&queue, &skipped_scene, offscreen)?;
    let mut offscreen_encoder = device.create_command_encoder(&Default::default());
    assert_eq!(
        renderer.encode(&mut offscreen_encoder, &target_view, TargetLoad::Load),
        Err(RenderError::Drawing(SceneError::UnresolvedExternalTexture(
            missing_id
        )))
    );

    // 6. Removing ID causes preflight UnresolvedExternalTexture again.
    renderer.prepare(&queue, &scene, spec)?;
    assert!(renderer.remove_external_texture(id));
    assert!(!renderer.remove_external_texture(id));
    let mut encoder = device.create_command_encoder(&Default::default());
    assert_eq!(
        renderer.encode(&mut encoder, &target_view, TargetLoad::ClearPremultiplied),
        Err(RenderError::Drawing(SceneError::UnresolvedExternalTexture(
            id
        )))
    );
    Ok(())
}
