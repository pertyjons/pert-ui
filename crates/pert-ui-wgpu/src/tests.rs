mod cpu_parity;
mod native_smoke;
mod pass_timing_probe;
mod realtime_probe;
mod text_mask_tests;

use crate::{
    RenderError, Renderer,
    geometry::{Source, geometry, vertices},
    renderer::{Destination, readback_row_bytes, surface_alpha, unpack_readback},
};
use pert_ui_runtime::Element;
use pert_ui_scene::{Color, MaskImage};

#[test]
fn coverage_shadows_are_refused_until_lowered() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_runtime::{
        Color, Component, DrawError, Length, MaskImage, Painter, Rect, RuntimeError, Shadow,
        UpdateContext, Viewport,
    };
    struct Glow;
    impl Component for Glow {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let mask = MaskImage::new(2, 2, vec![255; 4])?;
            let glow = Shadow::new(Length::new(4.0)?);
            painter.shadow_mask(&mask, Rect::new(10.0, 10.0, 8.0, 8.0)?, glow, Color::WHITE);
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.mount_tree(Element::new("glow", Glow))?;
    ui.set_viewport(Viewport::new(40.0, 40.0, 1.0)?)?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene = ui.paint()?;
    assert!(matches!(
        geometry(&scene),
        Err(RenderError::UnsupportedGraphics(_))
    ));
    let lowered = pert_ui_runtime::VectorRasterizer::default().prepare_fills(&scene)?;
    assert!(geometry(&lowered).is_ok());
    Ok(())
}

#[test]
fn a_shape_that_cannot_be_prepared_keeps_its_typed_cause() {
    use pert_ui_runtime::ShapePrepareError;
    for cause in [
        ShapePrepareError::OutOfRange,
        ShapePrepareError::BorderNotAllowed,
    ] {
        let error = RenderError::from(cause);
        assert!(matches!(error, RenderError::Shape(kept) if kept == cause));
        assert_eq!(error.to_string(), cause.to_string());
    }
}

#[test]
fn capture_rows_are_padded_only_without_unrestricted_copies() {
    // 37 pixels are 148 bytes: the pixels alone, or one 256-byte row.
    assert_eq!(readback_row_bytes(37, true), 148);
    assert_eq!(readback_row_bytes(37, false), 256);
    // A row that already fills the alignment is never padded.
    assert_eq!(readback_row_bytes(64, false), 256);
    assert_eq!(readback_row_bytes(65, false), 512);
    assert_eq!(readback_row_bytes(65, true), 260);
}

#[test]
fn capture_read_back_unpacks_padded_and_swapped_rows() {
    let (width, height) = (37_u32, 3_u32);
    // Pixel (x, y) is RGBA [x, y, x + y, 255 - x] in the expected frame.
    let pixel = |x: u32, y: u32| [x as u8, y as u8, (x + y) as u8, 255 - x as u8];
    let expected: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| pixel(x, y)))
        .collect();
    for unrestricted in [true, false] {
        for swap in [false, true] {
            let row_bytes = readback_row_bytes(width, unrestricted);
            // The device's buffer, with its padding filled with a marker.
            let mut mapped = vec![0xAB; row_bytes * height as usize];
            for y in 0..height {
                for x in 0..width {
                    let [r, g, b, a] = pixel(x, y);
                    let at = y as usize * row_bytes + x as usize * 4;
                    let stored = if swap { [b, g, r, a] } else { [r, g, b, a] };
                    mapped[at..at + 4].copy_from_slice(&stored);
                }
            }
            assert_eq!(
                unpack_readback(&mapped, width, height, row_bytes, swap),
                expected,
                "unrestricted {unrestricted}, swap {swap}"
            );
        }
    }
}

#[test]
fn renderer_implements_debug() {
    fn debug<T: std::fmt::Debug>() {}
    debug::<Renderer>();
}

#[test]
fn surface_alpha_prefers_opaque_and_rejects_undefined_policies() {
    use wgpu::CompositeAlphaMode::{Auto, Inherit, Opaque, PostMultiplied, PreMultiplied};
    assert_eq!(surface_alpha(&[PreMultiplied, Opaque]), Ok(Opaque));
    assert_eq!(surface_alpha(&[Auto, PreMultiplied]), Ok(PreMultiplied));
    for modes in [&[][..], &[Auto][..], &[Inherit][..], &[PostMultiplied][..]] {
        assert!(matches!(
            surface_alpha(modes),
            Err(RenderError::UnsupportedGraphics(_))
        ));
    }
}

#[test]
fn destination_clear_respects_compositor_alpha_and_capture_color() {
    let color = Color::from_linear(0.25, 0.5, 1.0, 0.5).expect("valid color");
    assert_eq!(
        Destination::Opaque.clear(color),
        wgpu::Color {
            r: 0.25,
            g: 0.5,
            b: 1.0,
            a: 1.0
        }
    );
    assert_eq!(
        Destination::Premultiplied.clear(color),
        wgpu::Color {
            r: 0.125,
            g: 0.25,
            b: 0.5,
            a: 0.5
        }
    );
    assert_eq!(
        Destination::Premultiplied
            .clear(Color::from_linear(1.0, 1.0, 1.0, 0.0).expect("valid color")),
        wgpu::Color::TRANSPARENT
    );
}
use pert_ui_runtime::{Component, DrawError, Painter, Rect, RuntimeError, UpdateContext, Viewport};

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_gpu_pixel_readback() -> Result<(), Box<dyn std::error::Error>> {
    native_smoke::pixel_readback()
}

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_damage_area_probe() -> Result<(), Box<dyn std::error::Error>> {
    native_smoke::damage_area_probe()
}

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_pass_timing_probe() -> Result<(), Box<dyn std::error::Error>> {
    pass_timing_probe::pass_timing_probe()
}

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_realtime_workload_probe() -> Result<(), Box<dyn std::error::Error>> {
    realtime_probe::realtime_workload_probe()
}

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_cpu_gpu_parity() -> Result<(), Box<dyn std::error::Error>> {
    cpu_parity::cpu_gpu_parity()
}

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_text_rendering_probe() -> Result<(), Box<dyn std::error::Error>> {
    cpu_parity::text_rendering_probe()
}

#[test]
#[ignore = "requires a native desktop session and hardware GPU adapter"]
fn native_zero_size_surface_is_unconfigured() -> Result<(), Box<dyn std::error::Error>> {
    native_smoke::zero_size()
}

#[test]
fn a_quarter_turn_permutes_the_source_and_a_clip_crops_it_consistently()
-> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_runtime::QuarterTurn;
    struct Turned;
    impl Component for Turned {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let mask = MaskImage::new(2, 1, vec![255, 0])?;
            let tall = Rect::new(0.0, 0.0, 50.0, 100.0)?;
            painter.draw_mask_turned(&mask, tall, Color::WHITE, QuarterTurn::Right);
            // The lower half of the same turned picture.
            painter.with_clip(Rect::new(50.0, 50.0, 50.0, 50.0)?, |painter| {
                let beside = Rect::new(50.0, 0.0, 50.0, 100.0).expect("valid");
                painter.draw_mask_turned(&mask, beside, Color::WHITE, QuarterTurn::Right);
            });
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.mount_tree(Element::new("turned", Turned))?;
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.flush(std::time::Duration::ZERO)?;
    let (bytes, _) = geometry(&ui.paint()?)?;
    let vertices = bytes.as_chunks::<32>().0;
    let uv = |vertex: &[u8; 32]| -> Result<[f32; 2], std::array::TryFromSliceError> {
        Ok([
            f32::from_ne_bytes(vertex[24..28].try_into()?),
            f32::from_ne_bytes(vertex[28..32].try_into()?),
        ])
    };
    // Vertex order is top-left, bottom-left, top-right, ... Turned clockwise,
    // the destination's top-left shows the source's bottom-left, and going
    // down the destination walks the source from left to right.
    assert_eq!(uv(&vertices[0])?, [0.0, 1.0]);
    assert_eq!(uv(&vertices[1])?, [1.0, 1.0]);
    assert_eq!(uv(&vertices[2])?, [0.0, 0.0]);
    // Cropped to its lower half, the quad starts halfway along the source.
    assert_eq!(uv(&vertices[6])?, [0.5, 1.0]);
    assert_eq!(uv(&vertices[7])?, [1.0, 1.0]);
    Ok(())
}

#[test]
fn images_batch_by_resource_and_filter_and_crop_their_source()
-> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_runtime::{ImageSampling, RasterImage};
    struct Images(RasterImage, RasterImage);
    impl Component for Images {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            let full = Rect::new(0.0, 0.0, 100.0, 100.0)?;
            painter.draw_image(&self.0, full, ImageSampling::Linear);
            painter.draw_image(&self.0, full, ImageSampling::Linear);
            painter.draw_image(&self.0, full, ImageSampling::Nearest);
            painter.with_clip(Rect::new(50.0, 0.0, 50.0, 100.0)?, |painter| {
                painter.draw_image(&self.1, full, ImageSampling::Nearest);
            });
            Ok(())
        }
    }
    let image = |byte| RasterImage::from_srgba8(1, 1, vec![byte, byte, byte, 255]);
    let mut ui = crate::noto_runtime();
    ui.mount_tree(Element::new("images", Images(image(10)?, image(20)?)))?;
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    ui.flush(std::time::Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(scene.images().len(), 2);
    let (bytes, batches) = geometry(&scene)?;
    let sources: Vec<_> = batches.iter().map(|batch| batch.source).collect();
    assert_eq!(
        sources,
        [
            Source::Image {
                index: 0,
                filter: 0
            },
            Source::Image {
                index: 0,
                filter: 1
            },
            Source::Image {
                index: 1,
                filter: 1
            },
        ]
    );
    assert_eq!(batches[0].range, 0..12, "equal draws share one batch");
    // The clipped image keeps the right half of its source.
    let last = bytes.as_chunks::<32>().0.last().ok_or("no vertices")?;
    let u = f32::from_ne_bytes(last[24..28].try_into()?);
    let x = f32::from_ne_bytes(last[0..4].try_into()?);
    assert_eq!((x, u), (1.0, 1.0));
    let first_clipped = &bytes.as_chunks::<32>().0[18];
    assert_eq!(f32::from_ne_bytes(first_clipped[24..28].try_into()?), 0.5);
    Ok(())
}

#[test]
fn clipped_vertices_are_finite_and_follow_viewport_coordinates()
-> Result<(), Box<dyn std::error::Error>> {
    struct Huge;
    impl Component for Huge {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.fill_rect(Rect::new(0.0, 0.0, f32::MAX, f32::MAX)?, Color::ACCENT);
            Ok(())
        }
    }
    let mut ui = crate::noto_runtime();
    ui.mount_tree(Element::new("huge", Huge))?;
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.25)?)?;
    ui.flush(std::time::Duration::ZERO)?;
    let bytes = vertices(&ui.paint()?)?;
    assert_eq!(bytes.len(), 6 * 32);
    for vertex in bytes.as_chunks::<32>().0 {
        for component in vertex[..8].as_chunks::<4>().0 {
            let value = f32::from_ne_bytes(*component);
            assert!(value == -1.0 || value == 1.0);
        }
    }
    Ok(())
}
