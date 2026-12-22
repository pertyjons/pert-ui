//! First CPU frame and median of 15 subsequent frames under a moving trace.
//! Animated panels change one stop every frame, invalidating retained pixels.
//! Run with `cargo run --release -p pert-ui-cpu --example gradient_cost`.
use pert_ui_cpu::CpuRenderer;
use pert_ui_runtime::{
    Color, Component, DrawError, Element, FontSource, Gradient, Length, Painter, Point, Rect,
    Runtime, RuntimeError, Shape, ShapeStyle, StrokeStyle, UpdateContext, Viewport,
};
use std::time::{Duration, Instant};

struct Panel {
    end: Point,
    border: u16,
    red: u8,
    phase: f32,
}

impl Component for Panel {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let gradient = Gradient::linear(
            Point::default(),
            self.end,
            [
                (0., Color::from_srgb8(self.red, 24, 48, 255)),
                (1., Color::from_srgb8(65, 98, 120, 255)),
            ],
        )?;
        p.draw_shape(
            Rect::new(0., 0., 800., 400.)?,
            Shape::rounded(Length::from(12)),
            ShapeStyle::fill(gradient).with_border(Length::from(self.border), Color::WHITE),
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
        for (name, end, border, animate) in [
            ("horizontal", [800., 0.], 0, false),
            ("horizontal thin", [800., 0.], 4, false),
            ("horizontal thick", [800., 0.], 40, false),
            ("horizontal animated", [800., 0.], 0, true),
            ("vertical animated", [0., 400.], 0, true),
            ("diagonal", [800., 400.], 0, false),
            ("diagonal animated", [800., 400.], 0, true),
        ] {
            let mut renderer = CpuRenderer::new();
            let mut times = Vec::new();
            for frame in 0..16 {
                let mut ui = Runtime::with_fonts(FontSource::none());
                ui.set_viewport(Viewport::new(800., 400., scale)?)?;
                ui.mount_tree(Element::new(
                    "panel",
                    Panel {
                        end: Point::new(end[0], end[1])?,
                        border,
                        red: if animate { 12 + frame } else { 12 },
                        phase: frame as f32 * 0.1,
                    },
                ))?;
                ui.flush(Duration::ZERO)?;
                let scene = ui.paint()?;
                let start = Instant::now();
                let image = renderer.render(&scene)?;
                let elapsed = start.elapsed();
                std::hint::black_box(image);
                times.push(elapsed);
            }
            let first = times.remove(0);
            times.sort_unstable();
            println!(
                "{scale} {name}: first {first:?}, median {:?}",
                times[times.len() / 2]
            );
        }
    }
    Ok(())
}
