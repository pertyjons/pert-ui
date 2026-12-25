use super::*;
use crate::CpuRenderer;
use pert_ui_scene::DrawCommand;
use pert_ui_scene::{Border, Length, Point, Rect, Shape, ShapeGeometry, Viewport};

#[test]
fn retained_fill_prefers_saved_samples_over_outer_area() -> Result<(), Box<dyn std::error::Error>> {
    let viewport = Viewport::new(320., 256., 1.)?;
    let mut scene = DisplayList::new(viewport, Color::WHITE);
    let gradient = Gradient::linear(
        Point::default(),
        Point::new(144., 128.)?,
        [(0., Color::WHITE), (1., Color::from_srgb8(12, 34, 56, 255))],
    )?;
    let fill = Some(Paint::Gradient(scene.intern_gradient(&gradient)));
    let panel = |size| -> Result<_, Box<dyn std::error::Error>> {
        Ok(ShapeGeometry::Rect {
            rect: Rect::new(0., 0., size, size)?,
            shape: Shape::RECTANGLE,
        })
    };
    scene.push(DrawCommand::draw_shape(
        panel(256.)?,
        fill,
        Some(Border::new(Length::from(128), Paint::Solid(Color::WHITE))),
        None,
    ));
    let horizontal = Gradient::linear(Point::default(), Point::new(220., 0.)?, gradient.stops())?;
    let stripe = Paint::Gradient(scene.intern_gradient(&horizontal));
    scene.push(DrawCommand::draw_shape(
        panel(220.)?,
        Some(stripe),
        None,
        None,
    ));
    scene.push(DrawCommand::draw_shape(panel(160.)?, fill, None, None));
    let mut renderer = CpuRenderer::new();
    let first = renderer.render(&scene)?;
    assert_eq!(
        renderer.gradient.key.as_ref().unwrap().0.solid_box(),
        Some([0, 0, 160, 160])
    );
    // A sentinel in a fully covered run proves that the next render
    // reads the retained bytes rather than recomputing the same color.
    renderer.gradient.pixels[0] ^= 1;
    let second = renderer.render(&scene)?;
    assert_eq!(first.pixels()[0] ^ 1, second.pixels()[0]);
    scene.commands_mut().truncate(2);
    renderer.render(&scene)?;
    assert_eq!(renderer.gradient.key.as_ref().unwrap().1, horizontal);
    assert!(renderer.gradient.pixels.capacity() < 64 * 1024);
    scene.commands_mut().truncate(1);
    renderer.render(&scene)?;
    assert_eq!(renderer.gradient.pixels.capacity(), 0);
    assert!(renderer.gradient.key.is_none());
    Ok(())
}

#[test]
fn opaque_bytes_match_linear_sampling_at_seams_and_hard_stops()
-> Result<(), Box<dyn std::error::Error>> {
    use pert_ui_scene::{GradientExtend, GradientSpace};
    let frame = FrameMapping::new(256, 32, Viewport::new(256., 32., 1.)?)?;
    let dark = Color::from_srgb8(4, 17, 47, 255);
    let light = Color::from_srgb8(245, 220, 193, 255);
    let ramp = Gradient::linear(
        Point::new(0.5, 0.5)?,
        Point::new(32.5, 16.5)?,
        [(0., dark), (0.5, light), (0.5, dark), (1., Color::WHITE)],
    )?;
    for space in [
        GradientSpace::Oklab,
        GradientSpace::Linear,
        GradientSpace::Srgb,
    ] {
        for extend in [
            GradientExtend::Pad,
            GradientExtend::Repeat,
            GradientExtend::Reflect,
        ] {
            let ramp = ramp.clone().with_space(space).with_extend(extend);
            let params = ramp.prepare(&frame)?;
            for y in 0..32 {
                for x in 0..256 {
                    assert_eq!(
                        ramp.sample_opaque_srgba8(params, x, y),
                        Some(encoded(ramp.sample(params, x, y)))
                    );
                }
            }
        }
    }
    Ok(())
}
