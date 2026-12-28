use crate::{CpuRenderError, CpuRenderer, blend::blended, frame::Frame};
use pert_ui_scene::{Color, DisplayList, ShapePrepareError};

#[test]
fn a_filled_run_is_the_per_pixel_blend() -> Result<(), Box<dyn std::error::Error>> {
    // Stored pixels that repeat and vary: opaque, translucent and clear.
    let stored: Vec<[u8; 4]> = (0..64u8)
        .map(|index| match index % 4 {
            0 | 1 => [40, 90, 200, 255],
            2 => [index, 255 - index, index * 3, 255],
            _ => [index / 2, index / 3, index / 4, index],
        })
        .collect();
    let width = stored.len();
    let sources = [
        // Nothing, opaque, translucent, and coverage-scaled paints.
        [0.0, 0.0, 0.0, 0.0],
        [0.2, 0.4, 0.6, 1.0],
        [0.1, 0.2, 0.3, 0.5],
        [0.25, 0.0, 0.0, 0.25],
        [0.999, 0.999, 0.999, 0.999],
    ];
    for source in sources {
        let mut frame = Frame {
            pixels: stored.iter().flatten().copied().collect(),
            origin: [0, 0],
            width,
            height: 1,
            frame_width: width,
            frame_height: 1,
            scale_x: 1.0,
            scale_y: 1.0,
            logical: (width as f64, 1.0),
        };
        // The run leaves the first and last pixel alone.
        frame.fill_run(0, 1..width - 1, source, &mut None);
        let expected: Vec<u8> = stored
            .iter()
            .enumerate()
            .flat_map(|(index, pixel)| {
                if index == 0 || index == width - 1 {
                    *pixel
                } else {
                    blended(*pixel, source)
                }
            })
            .collect();
        assert_eq!(frame.pixels, expected, "{source:?}");
    }
    Ok(())
}

#[test]
fn cpu_shadow_renders_and_refuses_out_of_range_cleanly() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_runtime::{
        Component, DrawError, Element, Length, Painter, Point, Rect, Runtime, RuntimeError, Shadow,
        Shape, UpdateContext, Viewport,
    };
    struct ShadowCard {
        blur: f32,
        as_shape: bool,
    }
    impl Component for ShadowCard {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            p.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0)?, Color::WHITE);
            let r = Rect::new(25.0, 25.0, 50.0, 50.0)?;
            let sh = Shape::rounded(Length::new(8.0)?);
            let color = Color::from_linear(0.0, 0.0, 0.0, 0.5)?;
            if self.as_shape {
                p.fill_shape(r, sh, color)?;
            } else {
                p.shadow_shape(r, sh, Shadow::new(Length::new(self.blur)?), color);
            }
            Ok(())
        }
    }
    let render = |blur: f32, as_shape: bool, cpu: &mut CpuRenderer| {
        let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.0).unwrap())
            .unwrap();
        ui.mount_tree(Element::new("c", ShadowCard { blur, as_shape }))
            .unwrap();
        ui.flush(std::time::Duration::ZERO).unwrap();
        cpu.render(&ui.paint().unwrap())
    };
    let mut cpu = CpuRenderer::new();
    // Zero-blur shadow matches fill_shape byte-for-byte.
    let zero_shadow = render(0.0, false, &mut cpu)?;
    let filled = render(0.0, true, &mut cpu)?;
    assert_eq!(zero_shadow.pixels(), filled.pixels());

    // Blurred shadow darkens outside the casting box and stays symmetric.
    let blurred = render(12.0, false, &mut cpu)?;
    let px = |x: u32, y: u32| blurred.pixels()[((y * 100 + x) * 4) as usize];
    // Just outside top edge vs just outside bottom edge: symmetric!
    assert_eq!(px(50, 20), px(50, 79));
    assert!(px(50, 20) < 255, "shadow must darken outside box");
    assert!(
        px(50, 50) < px(50, 20),
        "interior darker than outer falloff"
    );
    assert_eq!(px(0, 0), 255, "far corner stays white");

    // OutOfRange shadow refuses the frame and leaves the renderer usable.
    let err = render(200_000.0, false, &mut cpu).unwrap_err();
    assert!(matches!(
        err,
        CpuRenderError::Shape(ShapePrepareError::OutOfRange)
    ));
    let after = render(8.0, false, &mut cpu)?;
    assert_eq!(after.width(), 100);
    // Offset shadow shifts peak downward.
    let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    struct Offset;
    impl Component for Offset {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            p.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0)?, Color::WHITE);
            p.shadow_shape(
                Rect::new(30.0, 30.0, 40.0, 40.0)?,
                Shape::rounded(Length::new(6.0)?),
                Shadow::new(Length::new(10.0)?).with_offset(Point::new(0.0, 6.0)?),
                Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
            );
            Ok(())
        }
    }
    ui.mount_tree(Element::new("o", Offset))?;
    ui.flush(std::time::Duration::ZERO)?;
    let off = cpu.render(&ui.paint()?)?;
    assert!(
        off.pixels()[((74 * 100 + 50) * 4) as usize] < off.pixels()[((25 * 100 + 50) * 4) as usize]
    );
    Ok(())
}

#[test]
#[ignore = "timing probe: run in release mode with --ignored --nocapture"]
fn cpu_shadow_timing_probe() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_runtime::{
        ColorRole, Component, DrawError, Element, Length, Painter, Point, Rect, Runtime,
        RuntimeError, Shadow, Shape, ThemeMode, UpdateContext, Viewport,
    };
    use std::time::{Duration, Instant};

    struct Panel {
        rect: Rect,
        blur: f32,
        offset_y: f32,
        with_shadow: bool,
    }
    impl Component for Panel {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            p.fill_rect(Rect::from_size(p.size()), p.color(ColorRole::Background));
            let shape = Shape::rounded(Length::new(8.0)?);
            if self.with_shadow {
                let shadow = Shadow::new(Length::new(self.blur)?)
                    .with_offset(Point::new(0.0, self.offset_y)?);
                p.shadow_shape(self.rect, shape, shadow, p.color(ColorRole::Shadow));
            }
            p.fill_shape(self.rect, shape, p.color(ColorRole::Surface))
        }
    }

    let mut cpu = CpuRenderer::new();
    for (label, rect, blur, offset_y) in [
        (
            "2x dialog (440x260, blur 24, 1280x800@2x)",
            Rect::new(420.0, 270.0, 440.0, 260.0)?,
            24.0,
            8.0,
        ),
        (
            "2x popover (240x180, blur 12, 1280x800@2x)",
            Rect::new(520.0, 310.0, 240.0, 180.0)?,
            12.0,
            4.0,
        ),
    ] {
        let build = |with_shadow: bool| -> Result<DisplayList, Box<dyn std::error::Error>> {
            let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
            ui.set_viewport(Viewport::new(1280.0, 800.0, 2.0)?)?;
            ui.theme().set_mode(ThemeMode::Light)?;
            ui.mount_tree(Element::new(
                "p",
                Panel {
                    rect,
                    blur,
                    offset_y,
                    with_shadow,
                },
            ))?;
            ui.flush(Duration::ZERO)?;
            Ok(ui.paint()?)
        };
        let base_scene = build(false)?;
        let shadow_scene = build(true)?;
        let _ = cpu.render(&base_scene)?;
        let _ = cpu.render(&shadow_scene)?;
        let mut base_us = Vec::new();
        let mut shadow_us = Vec::new();
        for _ in 0..15 {
            let t0 = Instant::now();
            let _ = std::hint::black_box(cpu.render(&base_scene)?);
            base_us.push(t0.elapsed().as_micros());
            let t1 = Instant::now();
            let _ = std::hint::black_box(cpu.render(&shadow_scene)?);
            shadow_us.push(t1.elapsed().as_micros());
        }
        base_us.sort_unstable();
        shadow_us.sort_unstable();
        let b_med = base_us[base_us.len() / 2];
        let s_med = shadow_us[shadow_us.len() / 2];
        println!(
            "{label}: base median {b_med} us, with shadow median {s_med} us, shadow delta {} us",
            s_med.saturating_sub(b_med)
        );
        if let Some(path) = std::env::var_os("PERT_UI_SHADOW_LIGHT_PNG")
            && blur == 24.0
        {
            let frame = cpu.render(&shadow_scene)?;
            std::fs::write(path, frame.encode_png())?;
        }
    }
    Ok(())
}

#[test]
fn external_texture_snapshot_validates_and_avoids_double_premultiplication() {
    use crate::ExternalTextureSnapshot;
    use pert_ui_scene::{RasterImage, SceneError};

    assert!(matches!(
        ExternalTextureSnapshot::from_premultiplied_srgba8(0, 1, &[]),
        Err(SceneError::InvalidImage {
            width: 0,
            height: 1,
            bytes: 0
        })
    ));
    assert!(matches!(
        ExternalTextureSnapshot::from_premultiplied_srgba8(1, 1, &[0, 0, 0]),
        Err(SceneError::InvalidImage {
            width: 1,
            height: 1,
            bytes: 3
        })
    ));
    assert!(matches!(
        ExternalTextureSnapshot::from_premultiplied_srgba8(4097, 4096, &[]),
        Err(SceneError::InvalidImage { .. })
    ));

    // Half-transparent white premultiplied once by RasterImage must stay intact.
    let raster = RasterImage::from_srgba8(1, 1, vec![255, 255, 255, 128]).unwrap();
    let from_raster = ExternalTextureSnapshot::from_raster_image(&raster);
    let from_raw =
        ExternalTextureSnapshot::from_premultiplied_srgba8(1, 1, raster.pixels()).unwrap();
    assert_eq!(from_raster.pixels(), raster.pixels());
    assert_eq!(from_raw.pixels(), raster.pixels());
    assert_eq!((from_raw.width(), from_raw.height()), (1, 1));
}

#[test]
fn external_texture_opaque_premultiplied_tint_turns_sampling_and_clips()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{ExternalTextureResolver, ExternalTextureSnapshot};
    use pert_ui_scene::{
        DrawCommand, ExternalTextureAlpha, ExternalTextureId, ImageSampling, QuarterTurn,
        RasterImage, Rect, Viewport,
    };

    struct MapResolver<'a>(&'a [(ExternalTextureId, ExternalTextureSnapshot<'a>)]);
    impl ExternalTextureResolver for MapResolver<'_> {
        fn resolve(&self, id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>> {
            self.0.iter().find_map(|(k, v)| (*k == id).then_some(*v))
        }
    }

    let id_opaque_zero_a = ExternalTextureId::from_raw(1).unwrap();
    let id_quad = ExternalTextureId::from_raw(2).unwrap();

    // Pure red with alpha 0 (like an uninitialized 3D render target alpha channel).
    let red_zero_alpha = [255u8, 0, 0, 0];
    // 2x2 distinct quadrants: TL=red, TR=green, BL=blue, BR=white (opaque).
    let quad_raster = RasterImage::from_srgba8(
        2,
        2,
        vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )?;
    let resolver = MapResolver(&[
        (
            id_opaque_zero_a,
            ExternalTextureSnapshot::from_premultiplied_srgba8(1, 1, &red_zero_alpha)?,
        ),
        (
            id_quad,
            ExternalTextureSnapshot::from_raster_image(&quad_raster),
        ),
    ]);

    let mut cpu = CpuRenderer::new();
    let bg = Color::from_linear(0.0, 0.0, 1.0, 1.0)?;

    // 1. Opaque ignores source alpha 0 -> full red; Premultiplied keeps alpha 0
    // (additive RGB over blue -> magenta under the premultiplied source-over equation).
    let mut scene = DisplayList::new(Viewport::new(4.0, 2.0, 1.0)?, bg);
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(0.0, 0.0, 2.0, 2.0)?,
        id_opaque_zero_a,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    scene.push(DrawCommand::draw_external_texture(
        Rect::new(2.0, 0.0, 2.0, 2.0)?,
        id_opaque_zero_a,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));
    let frame = cpu.render_with_external_textures(&scene, &resolver)?;
    let px = |x: usize, y: usize| &frame.pixels()[(y * 4 + x) * 4..(y * 4 + x + 1) * 4];
    assert_eq!(px(0, 0), &[255, 0, 0, 255]);
    assert_eq!(px(1, 1), &[255, 0, 0, 255]);
    assert_eq!(px(2, 0), &[255, 0, 255, 255]);

    // 2. Opaque + half-alpha tint blends 50% red over blue.
    let mut tinted = DisplayList::new(Viewport::new(2.0, 2.0, 1.0)?, bg);
    tinted.push(DrawCommand::draw_external_texture(
        Rect::new(0.0, 0.0, 2.0, 2.0)?,
        id_opaque_zero_a,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::from_linear(1.0, 1.0, 1.0, 0.5)?,
        None,
    ));
    let tinted_frame = cpu.render_with_external_textures(&tinted, &resolver)?;
    // Linear 0.5 red + 0.5 blue -> sRGB ~188, 0, 188, 255.
    let p = &tinted_frame.pixels()[..4];
    assert!((i16::from(p[0]) - 188).abs() <= 1, "got {p:?}");
    assert_eq!(p[1], 0);
    assert!((i16::from(p[2]) - 188).abs() <= 1, "got {p:?}");
    assert_eq!(p[3], 255);

    // 3. All 4 quarter turns match DrawImage byte-for-byte (both Nearest and Linear) + clip!
    for sampling in [ImageSampling::Nearest, ImageSampling::Linear] {
        for turn in [
            QuarterTurn::None,
            QuarterTurn::Right,
            QuarterTurn::Half,
            QuarterTurn::Left,
        ] {
            let rect = Rect::new(1.0, 1.0, 6.0, 6.0)?;
            let clip = Some(Rect::new(2.0, 2.0, 4.0, 4.0)?);
            let tint = Color::from_linear(0.9, 0.8, 0.7, 0.75)?;
            let mut img_scene = DisplayList::new(Viewport::new(8.0, 8.0, 1.0)?, bg);
            let img_id = img_scene.intern_image(&quad_raster);
            img_scene.push(DrawCommand::DrawImage {
                rect,
                image: img_id,
                tint,
                sampling,
                turn,
                clip,
            });
            let expected = cpu.render(&img_scene)?;

            let mut ext_scene = DisplayList::new(Viewport::new(8.0, 8.0, 1.0)?, bg);
            ext_scene.push(DrawCommand::draw_external_texture(
                rect,
                id_quad,
                sampling,
                turn,
                ExternalTextureAlpha::Premultiplied,
                tint,
                clip,
            ));
            let actual = cpu.render_with_external_textures(&ext_scene, &resolver)?;
            assert_eq!(
                actual.pixels(),
                expected.pixels(),
                "mismatch for sampling={sampling:?}, turn={turn:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn external_texture_resolves_once_and_matches_across_banded_isolated_layers()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{ExternalTextureResolver, ExternalTextureSnapshot};
    use pert_ui_scene::{
        DrawCommand, ExternalTextureAlpha, ExternalTextureId, ImageSampling, Opacity, QuarterTurn,
        RasterImage, Rect, Viewport,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingResolver {
        id: ExternalTextureId,
        image: RasterImage,
        calls: AtomicUsize,
    }
    impl ExternalTextureResolver for CountingResolver {
        fn resolve(&self, id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            (id == self.id).then(|| ExternalTextureSnapshot::from_raster_image(&self.image))
        }
    }

    let id = ExternalTextureId::from_raw(5).unwrap();
    // 2x2 vertical gradient-like image: top red, bottom green.
    let image = RasterImage::from_srgba8(
        2,
        2,
        vec![
            255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255,
        ],
    )?;
    let resolver = CountingResolver {
        id,
        image: image.clone(),
        calls: AtomicUsize::new(0),
    };

    // Height 150 > CPU_LAYER_BAND_ROWS (64) so isolated layer executes across 3 bands.
    let vp = Viewport::new(20.0, 150.0, 1.0)?;
    let layer_bounds = Rect::new(0.0, 0.0, 20.0, 150.0)?;
    let mut ext_scene = DisplayList::new(vp, Color::from_linear(0.0, 0.0, 0.0, 1.0)?);
    ext_scene.push(DrawCommand::push_layer(
        layer_bounds,
        None,
        Opacity::new(0.5)?,
    ));
    ext_scene.push(DrawCommand::draw_external_texture(
        layer_bounds,
        id,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));
    // Reference same ID a second time inside the layer too.
    ext_scene.push(DrawCommand::draw_external_texture(
        Rect::new(0.0, 70.0, 20.0, 10.0)?,
        id,
        ImageSampling::Nearest,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    ext_scene.push(DrawCommand::PopLayer);

    let mut cpu = CpuRenderer::new();
    let ext_frame = cpu.render_with_external_textures(&ext_scene, &resolver)?;
    // Must have resolved `id` EXACTLY once despite 2 commands and 3 layer bands!
    assert_eq!(resolver.calls.load(Ordering::Relaxed), 1);

    // Compare against equivalent DrawImage scene to confirm band continuity.
    let mut img_scene = DisplayList::new(vp, Color::from_linear(0.0, 0.0, 0.0, 1.0)?);
    let img_id = img_scene.intern_image(&image);
    img_scene.push(DrawCommand::push_layer(
        layer_bounds,
        None,
        Opacity::new(0.5)?,
    ));
    img_scene.push(DrawCommand::DrawImage {
        rect: layer_bounds,
        image: img_id,
        tint: Color::WHITE,
        sampling: ImageSampling::Linear,
        turn: QuarterTurn::None,
        clip: None,
    });
    img_scene.push(DrawCommand::DrawImage {
        rect: Rect::new(0.0, 70.0, 20.0, 10.0)?,
        image: img_id,
        tint: Color::WHITE,
        sampling: ImageSampling::Nearest,
        turn: QuarterTurn::None,
        clip: None,
    });
    img_scene.push(DrawCommand::PopLayer);
    let img_frame = cpu.render(&img_scene)?;
    assert_eq!(ext_frame.pixels(), img_frame.pixels());
    Ok(())
}

#[test]
fn missing_external_texture_fails_in_visible_and_skipped_layers_and_captures()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{ExternalTextureResolver, ExternalTextureSnapshot};
    use pert_ui_runtime::{
        CaptureError, CaptureRequest, CaptureTarget, Component, DrawError, Element,
        ExternalTextureOptions, FontSource, Painter, Runtime, RuntimeError, UpdateContext,
    };
    use pert_ui_scene::{
        DrawCommand, ExternalTextureAlpha, ExternalTextureId, ImageSampling, Opacity, QuarterTurn,
        RasterImage, Rect, SceneError, Viewport,
    };

    let missing = ExternalTextureId::from_raw(99).unwrap();
    let vp = Viewport::new(16.0, 16.0, 1.0)?;
    let mut cpu = CpuRenderer::new();

    // 1. Visible command via default render().
    let mut visible = DisplayList::new(vp, Color::from_linear(0.0, 0.0, 0.0, 1.0)?);
    visible.push(DrawCommand::draw_external_texture(
        Rect::new(0.0, 0.0, 8.0, 8.0)?,
        missing,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Premultiplied,
        Color::WHITE,
        None,
    ));
    assert_eq!(
        cpu.render(&visible),
        Err(CpuRenderError::Drawing(
            SceneError::UnresolvedExternalTexture(missing)
        ))
    );

    // 2. Inside a zero-opacity skipped layer -> still fails with UnresolvedExternalTexture!
    let mut skipped = DisplayList::new(vp, Color::from_linear(0.0, 0.0, 0.0, 1.0)?);
    skipped.push(DrawCommand::push_layer(
        Rect::new(0.0, 0.0, 16.0, 16.0)?,
        None,
        Opacity::TRANSPARENT,
    ));
    skipped.push(DrawCommand::draw_external_texture(
        Rect::new(0.0, 0.0, 8.0, 8.0)?,
        missing,
        ImageSampling::Linear,
        QuarterTurn::None,
        ExternalTextureAlpha::Opaque,
        Color::WHITE,
        None,
    ));
    skipped.push(DrawCommand::PopLayer);
    assert_eq!(
        cpu.render(&skipped),
        Err(CpuRenderError::Drawing(
            SceneError::UnresolvedExternalTexture(missing)
        ))
    );

    // 3. Correlated capture with serve_captures_with_external_textures vs unresolved serve_captures.
    struct TexWidget(ExternalTextureId);
    impl Component for TexWidget {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            p.draw_external_texture(
                self.0,
                Rect::new(0.0, 0.0, 8.0, 8.0)?,
                ExternalTextureOptions::new().with_alpha(ExternalTextureAlpha::Opaque),
            );
            Ok(())
        }
    }
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(vp)?;
    ui.mount_tree(Element::new("tex", TexWidget(missing)))?;
    ui.flush(std::time::Duration::ZERO)?;
    ui.set_capture_support(true);

    // Without resolver -> CaptureError::Drawing(DrawError::Scene(UnresolvedExternalTexture)).
    let win = ui.primary_window().id();
    let req1 = ui.request_capture(CaptureRequest::new(CaptureTarget::Window(win)));
    ui.flush(std::time::Duration::ZERO)?;
    assert_eq!(cpu.serve_captures(&mut ui), 1);
    assert_eq!(
        req1.try_reply()?.value,
        Err(CaptureError::Drawing(DrawError::Scene(
            SceneError::UnresolvedExternalTexture(missing)
        )))
    );

    // With correlated resolver -> real pixels!
    struct Single(ExternalTextureId, RasterImage);
    impl ExternalTextureResolver for Single {
        fn resolve(&self, id: ExternalTextureId) -> Option<ExternalTextureSnapshot<'_>> {
            (id == self.0).then(|| ExternalTextureSnapshot::from_raster_image(&self.1))
        }
    }
    let green = RasterImage::from_srgba8(1, 1, vec![0, 255, 0, 255])?;
    let resolver = Single(missing, green);
    let req2 = ui.request_capture(CaptureRequest::new(CaptureTarget::Window(win)));
    ui.flush(std::time::Duration::ZERO)?;
    assert_eq!(
        cpu.serve_captures_with_external_textures(&mut ui, &resolver),
        1
    );
    let captured = req2.try_reply()?.value?;
    assert_eq!(&captured.image.pixels()[..4], &[0, 255, 0, 255]);
    Ok(())
}

#[test]
fn pixel_centers_obey_fractional_edges_and_the_current_band()
-> Result<(), pert_ui_scene::GeometryError> {
    use pert_ui_scene::Rect;
    let frame = Frame {
        pixels: vec![0; 4 * 3 * 4],
        origin: [2, 3],
        width: 4,
        height: 3,
        frame_width: 12,
        frame_height: 12,
        scale_x: 2.0,
        scale_y: 1.5,
        logical: (6.0, 8.0),
    };
    let rect = Rect::new(0.0, 0.0, 6.0, 8.0)?;
    assert_eq!(frame.pixel_bounds(rect, None), Some((2..6, 3..6)));
    assert_eq!(
        frame.pixel_bounds(Rect::new(2.05, 3.0, 0.1, 2.0)?, None),
        None
    );
    let clip = Rect::new(1.75, 3.0, 1.0, 2.0)?;
    assert_eq!(frame.pixel_bounds(rect, Some(clip)), Some((3..5, 4..6)));
    assert_eq!(
        frame.pixel_bounds(Rect::new(0.0, 0.0, 1.0, 8.0)?, None),
        None
    );
    Ok(())
}

#[test]
fn clipping_a_stroke_visits_exactly_the_covered_pixels_in_the_band()
-> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_scene::{
        FrameMapping, Length, Path, Point, PreparedStroke, StrokeStyle, VectorGeometry,
        VectorStyle, Viewport,
    };
    let mapping = FrameMapping::new(96, 96, Viewport::new(96.0, 96.0, 1.0)?)?;
    let vector = VectorGeometry::new(
        Path::polyline([Point::from_i16(2, 2), Point::from_i16(94, 94)])?,
        VectorStyle::Stroke(StrokeStyle::new(Length::from(3))),
    );
    let stroke = PreparedStroke::new(&vector, Point::ZERO, 1.0, None, &mapping)?.unwrap();
    let collect = |clip| {
        let mut pixels = Vec::new();
        crate::frame::stroke_pixels(&stroke, clip, |x, y, coverage| {
            pixels.push((x, y, coverage));
        });
        pixels
    };
    let mut expected = collect(stroke.span());
    expected.retain(|&(x, y, _)| (13..77).contains(&x) && (14..78).contains(&y));
    assert!(!expected.is_empty());
    assert_eq!(collect([13, 14, 77, 78]), expected);
    Ok(())
}
