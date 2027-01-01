//! The gauge as a half circle with needles.
use super::{Gauge, Hand, colors, mark_width};
use pert_ui::*;

/// Degrees clockwise from the right to the lowest value, and over the scale.
const START: f32 = 180.;
const SWEEP: f32 = 180.;
/// Degrees a color ramp continues past each end of the scale.
const LEAD: f32 = 10.;

fn at(center: Point, radius: f32, place: f32) -> Result<Point, GeometryError> {
    let (sin, cos) = (START + SWEEP * place).to_radians().sin_cos();
    center.offset(radius * cos, radius * sin)
}

impl Gauge {
    pub(super) fn paint_dial(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = self.face(p)?;
        let thickness = p
            .metric(MetricRole::MeterThickness)
            .min(size.width() / 8.)
            .min(size.height() / 4.);
        let hub = thickness * 0.6;
        let radius = (size.width() / 2.).min(size.height() - hub) - thickness / 2.;
        if thickness <= 0. || radius <= 0. {
            return Ok(());
        }
        let center = Point::new(size.width() / 2., size.height() - hub)?;
        let ring = StrokeStyle::new(Length::new(thickness)?);
        p.with_part(PaintPart::Track, |p| -> Result<(), DrawError> {
            if let Some(gradient) = &self.gradient {
                // The ramp begins a little before the arc. Its last color would
                // otherwise show along the arc's first edge, which borders on it.
                let stops: Vec<_> = colors(gradient, p)
                    .into_iter()
                    .map(|(place, color)| ((LEAD + SWEEP * place) / (SWEEP + 2. * LEAD), color))
                    .collect();
                let ramp = Gradient::sweep(center, START - LEAD, SWEEP + 2. * LEAD, stops)?;
                let arc = PathBuilder::new()
                    .arc(center, Length::new(radius)?, START, SWEEP)
                    .build()?;
                p.stroke_path(&arc, ring, ramp)?;
            } else {
                // A narrow opening separates neighboring bands.
                let opening = 1.5 / (std::f32::consts::PI * radius);
                for (from, to, role) in self.zones() {
                    let end = if to < 1. { to - opening } else { to };
                    if end > from {
                        let arc = PathBuilder::new()
                            .arc(
                                center,
                                Length::new(radius)?,
                                START + SWEEP * from,
                                SWEEP * (end - from),
                            )
                            .build()?;
                        p.stroke_path(&arc, ring, p.color(role))?;
                    }
                }
            }
            Ok(())
        })?;
        let ink = p.color(ColorRole::OnSurface);
        let tick = StrokeStyle::new(Length::new(mark_width(p))?);
        for mark in &self.marks {
            let ends = [-0.8, 0.5].map(|out| at(center, radius + out * thickness, mark.get()));
            let [inner, outer] = ends;
            p.stroke_path(&Path::polyline([inner?, outer?])?, tick, ink)?;
        }
        let inside = (radius - thickness).max(0.);
        for (hand, reach) in [(Hand::Secondary, 0.6), (Hand::Main, 0.95)] {
            let Some((place, role)) = self.pointer(hand) else {
                continue;
            };
            let needle = Path::polyline([center, at(center, inside * reach, place)?])?;
            let style = StrokeStyle::new(Length::new(thickness * 0.3)?).with_cap(LineCap::Round);
            p.stroke_path(&needle, style, p.color(role))?;
        }
        let corner = center.offset(-hub, -hub)?;
        p.fill_ellipse(Rect::new(corner.x(), corner.y(), 2. * hub, 2. * hub)?, ink)?;
        self.paint_readout(p, size.height(), [center.x() - radius, center.x() + radius])
    }
}
