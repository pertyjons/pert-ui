//! Median CPU frame time for a fixed rounded panel under a moving trace.
//! Run with `cargo run --release -p pert-ui-cpu --example gradient_cost`.
use pert_ui_cpu::CpuRenderer;
use pert_ui_runtime::{
    Color, Component, DrawError, Element, FontSource, Gradient, Length, Painter, Point, Rect,
    Runtime, RuntimeError, Shape, StrokeStyle, UpdateContext, Viewport,
};
use std::time::{Duration, Instant};

struct Panel {
    diagonal: bool,
    phase: f32,
}

impl Component for Panel {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let end = Point::new(800., if self.diagonal { 400. } else { 0. })?;
        let gradient = Gradient::linear(
            Point::default(),
            end,
            [
                (0., Color::from_srgb8(12, 24, 48, 255)),
                (1., Color::from_srgb8(65, 98, 120, 255)),
            ],
        )?;
        p.fill_shape(
            Rect::new(0., 0., 800., 400.)?,
            Shape::rounded(Length::from(12)),
            gradient,
        )?;
        let points = (0..800)
            .map(|x| {
                let x = x as f32;
                Point::new(x, 200. + 120. * (x * 0.05 + self.phase).sin())
            })
            .collect::<Result<Vec<_>, _>>()?;
        p.stroke_polyline(&points, StrokeStyle::new(Length::from(2)), Color::ACCENT)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for scale in [1.25, 1.5] {
        for diagonal in [false, true] {
            let mut renderer = CpuRenderer::new();
            let mut times = Vec::new();
            for frame in 0..16 {
                let mut ui = Runtime::with_fonts(FontSource::none());
                ui.set_viewport(Viewport::new(800., 400., scale)?)?;
                ui.mount_tree(Element::new(
                    "panel",
                    Panel {
                        diagonal,
                        phase: frame as f32 * 0.1,
                    },
                ))?;
                ui.flush(Duration::ZERO)?;
                let scene = ui.paint()?;
                let start = Instant::now();
                let image = renderer.render(&scene)?;
                let elapsed = start.elapsed();
                std::hint::black_box(image);
                if frame > 0 {
                    times.push(elapsed);
                }
            }
            times.sort_unstable();
            let axis = if diagonal { "diagonal" } else { "horizontal" };
            println!("{scale} {axis}: {:?}", times[times.len() / 2]);
        }
    }
    Ok(())
}
