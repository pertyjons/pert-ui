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
