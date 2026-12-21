//! Still illustrations. Only the links below them take input.
use crate::pages::{gradients, wave};
use pert_ui::{Gradient, component::*};

#[derive(Clone, Copy)]
pub(super) enum Illustration {
    Settings,
    Window,
    Table,
    Messages,
    Signal,
    Landscape,
    Palette,
    Component,
}

impl Component for Illustration {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(206.), 64.)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(p.size());
        if bounds.width() < 1. || bounds.height() < 1. {
            return Ok(());
        }
        p.with_shape_clip(bounds, Shape::rounded(Length::from(5)), |p| {
            self.draw(p, bounds)
        })
    }
}

impl Illustration {
    fn draw(self, p: &mut Painter, bounds: Rect) -> Result<(), DrawError> {
        let rgb = |r, g, b| Color::from_srgb8(r, g, b, 255);
        let accent = match self {
            Self::Signal => return wave::draw(p, p.size(), 0., 0., 0),
            Self::Landscape => return gradients::welcome_scene(p),
            Self::Settings => rgb(62, 202, 255),
            Self::Window => rgb(166, 133, 255),
            Self::Table => rgb(48, 224, 184),
            Self::Messages => rgb(255, 154, 90),
            Self::Palette => rgb(246, 119, 187),
            Self::Component => rgb(127, 166, 255),
        };
        let center = bounds.center();
        let ink = rgb(15, 21, 48);
        let accent = accent.mix(p.color(ColorRole::Primary), 0.12)?;
        let pale = accent.mix(Color::WHITE, 0.65)?;
        let dark = ink.mix(accent, 0.14)?;
        let wash = Gradient::linear(
            Point::default(),
            Point::new(bounds.width(), bounds.height())?,
            [(0., ink), (0.52, dark), (1., ink)],
        )?;
        p.fill_rect(bounds, wash);
        let pt = |x, y| center.offset(x, y);
        let rect = |x, y, w, h| Rect::new(center.x() + x, center.y() + y, w, h);
        let round = Shape::rounded(Length::from(4));
        let pill = Shape::rounded(Length::from(12));
        let dot = |x: f32, y: f32, r: f32| rect(x - r, y - r, 2. * r, 2. * r);
        let shade = Shadow::new(Length::from(4)).with_offset(Point::new(0., 3.)?);
        let line = StrokeStyle::new(Length::from(2))
            .with_cap(LineCap::Round)
            .with_join(LineJoin::Round);
        let glass = Color::WHITE.with_alpha(0.13)?;
        let ramp = Gradient::linear(pt(-40., -20.)?, pt(40., 22.)?, [(0., pale), (1., accent)])?;
        match self {
            Self::Settings => {
                for (y, x) in [(-14., -16.), (0., 28.), (14., 6.)] {
                    p.fill_shape(rect(-55., y - 2., 110., 4.)?, pill, glass)?;
                    p.fill_shape(rect(-55., y - 2., x + 55., 4.)?, pill, ramp.clone())?;
                    p.fill_ellipse(dot(x, y, 6.)?, ink)?;
                    p.fill_ellipse(dot(x, y, 4.5)?, pale)?;
                }
            }
            Self::Window => {
                p.fill_shape(rect(-54., -23., 79., 37.)?, round, accent.with_alpha(0.46)?)?;
                let panel = rect(-29., -13., 82., 38.)?;
                p.shadow_shape(panel, round, shade, ink);
                p.fill_shape(panel, round, ramp)?;
                for x in [-22., -17., -12.] {
                    p.fill_ellipse(dot(x, -7., 1.4)?, dark)?;
                }
                p.fill_shape(rect(-25., -2., 17., 23.)?, round, dark)?;
                p.fill_shape(rect(-5., -2., 54., 23.)?, round, ink.with_alpha(0.55)?)?;
            }
            Self::Table => {
                for (i, length) in [37., 60., 46., 26.].into_iter().enumerate() {
                    let y = i as f32 * 12. - 23.;
                    p.fill_shape(
                        rect(-60., y, 120., 10.)?,
                        round,
                        if i == 1 { accent } else { glass },
                    )?;
                    let color = if i == 1 { ink } else { pale };
                    p.fill_ellipse(dot(-52., y + 5., 2.)?, color)?;
                    p.fill_shape(rect(-43., y + 3.5, length, 3.)?, pill, color)?;
                    p.fill_shape(rect(38., y + 3.5, 15., 3.)?, pill, color)?;
                }
            }
            Self::Messages => {
                p.fill_shape(rect(-52., -22., 72., 30.)?, pill, accent.with_alpha(0.52)?)?;
                for x in [-37., -28., -19.] {
                    p.fill_ellipse(dot(x, -8., 2.5)?, pale)?;
                }
                let reply = rect(-6., -9., 60., 30.)?;
                p.shadow_shape(reply, pill, shade, ink);
                p.fill_shape(reply, pill, ramp)?;
                p.fill_triangle([pt(31., 18.)?, pt(45., 26.)?, pt(44., 16.)?], accent)?;
                p.stroke_polyline(&[pt(16., 6.)?, pt(22., 11.)?, pt(32., 1.)?], line, ink)?;
            }
            Self::Palette => {
                for (i, color) in [
                    rgb(87, 122, 255),
                    rgb(167, 96, 255),
                    accent,
                    rgb(255, 161, 96),
                    rgb(255, 216, 103),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = i as f32 * 22. - 44.;
                    let y = (x * 0.25).abs() - 6.;
                    let swatch = rect(x - 15., y - 18., 30., 36.)?;
                    p.shadow_shape(swatch, round, shade, ink.with_alpha(0.45)?);
                    p.fill_shape(
                        swatch,
                        round,
                        Gradient::linear(
                            pt(x, y - 18.)?,
                            pt(x, y + 18.)?,
                            [(0., color.mix(Color::WHITE, 0.33)?), (1., color)],
                        )?,
                    )?;
                    p.fill_ellipse(dot(x, y + 11., 2.)?, Color::WHITE)?;
                }
            }
            Self::Component => {
                for side in [-1., 1.] {
                    p.stroke_polyline(
                        &[
                            pt(side * 32., -14.)?,
                            pt(side * 48., 0.)?,
                            pt(side * 32., 14.)?,
                        ],
                        line,
                        pale,
                    )?;
                }
                let star = (0..10)
                    .map(|i| {
                        let angle = std::f32::consts::TAU * i as f32 / 10.;
                        let r = if i % 2 == 0 { 23. } else { 11. };
                        pt(r * angle.sin(), -r * angle.cos())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                p.fill_path(&Path::polygon(star)?, FillRule::NonZero, ramp)?;
            }
            Self::Landscape | Self::Signal => unreachable!(),
        }
        Ok(())
    }
}
