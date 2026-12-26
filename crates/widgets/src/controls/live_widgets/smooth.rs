//! The trace's antialiased line and the light between it and a level.
use super::{Trace, position, share};
use crate::shared::scale_gradient::color_at;
use crate::{
    Color, DrawError, FillRule, Gradient, Length, LineCap, Paint, Painter, Path, Point, Rect,
    StrokeStyle,
};

impl Trace {
    /// The drawn points in unbroken runs, from the top left. `inset` keeps a
    /// thick line inside at the ends of the scale.
    fn runs(&self, painter: &Painter, inset: f32) -> Result<Vec<Vec<Point>>, DrawError> {
        let size = painter.size();
        let count = self.points.len();
        let last = count.saturating_sub(1).max(1) as f32;
        let height = (size.height() - 2. * inset).max(0.);
        let columns = (f64::from(size.width()) * painter.pixel_scale()).ceil() as usize;
        // Two samples for each column of pixels show all a line can. A denser
        // window keeps the lowest and the highest of each column.
        let dense = count > columns.saturating_mul(2).max(2);
        let groups = if dense { columns.max(1) } else { count };
        // Adds the lowest and the highest reading of a group to the latest run.
        let flush = |runs: &mut Vec<Vec<Point>>, extremes: &mut Option<[(usize, f32); 2]>| {
            let Some([low, high]) = extremes.take() else {
                return Ok(());
            };
            let (first, second) = if low.0 <= high.0 {
                (low, high)
            } else {
                (high, low)
            };
            let one = first.0 == second.0;
            for (index, place) in [first, second].into_iter().take(if one { 1 } else { 2 }) {
                let x = index as f32 / last * size.width();
                let point = Point::new(x, inset + (1. - place) * height)?;
                if let Some(run) = runs.last_mut() {
                    run.push(point);
                }
            }
            Ok::<_, DrawError>(())
        };
        let mut runs = vec![Vec::new()];
        for group in 0..groups {
            let mut extremes = None;
            let mut parted = false;
            for index in share(group, count, groups)..share(group + 1, count, groups) {
                let (value, gap) = self.points[index];
                let place = position(&self.scale, value);
                // A break parts what is before it from what is after. Any
                // further ones in the same column are narrower than a pixel
                // and are not drawn.
                if (gap || place.is_none()) && !parted {
                    flush(&mut runs, &mut extremes)?;
                    if runs.last().is_some_and(|run| !run.is_empty()) {
                        runs.push(Vec::new());
                        parted = true;
                    }
                }
                if let Some(place) = place {
                    let [low, high] = extremes.get_or_insert([(index, place); 2]);
                    if place < low.1 {
                        *low = (index, place);
                    }
                    if place > high.1 {
                        *high = (index, place);
                    }
                }
            }
            flush(&mut runs, &mut extremes)?;
        }
        runs.retain(|run| !run.is_empty());
        Ok(runs)
    }

    pub(super) fn paint_smooth(
        &self,
        painter: &mut Painter,
        color: Color,
        colors: &[(f32, Color)],
    ) -> Result<(), DrawError> {
        let size = painter.size();
        let width = self.line.map_or(0., Length::get);
        let inset = (width / 2.).min(size.height() / 2.);
        let runs = self.runs(painter, inset)?;
        if let Some(base) = self.fill {
            let down = 1. - base.get();
            let level = inset + down * (size.height() - 2. * inset);
            let light = shade(color, colors, down, size.height())?;
            for run in runs.iter().filter(|run| run.len() > 1) {
                let ends = [run.last(), run.first()].into_iter().flatten();
                let ends = ends
                    .map(|point| Point::new(point.x(), level))
                    .collect::<Result<Vec<_>, _>>()?;
                let area = Path::polygon(run.iter().copied().chain(ends))?;
                painter.fill_path(&area, FillRule::NonZero, light.clone())?;
            }
        }
        if width <= 0. {
            return Ok(());
        }
        let ink = if colors.is_empty() {
            Paint::from(color)
        } else {
            rising(colors, size.height())?.into()
        };
        let stroke = StrokeStyle::new(Length::new(width)?).with_cap(LineCap::Round);
        for run in &runs {
            if let [point] = run.as_slice() {
                let corner = point.offset(-width / 2., -width / 2.)?;
                let dot = Rect::new(corner.x(), corner.y(), width, width)?;
                painter.fill_ellipse(dot, ink.clone())?;
            } else {
                painter.stroke_path(&Path::polyline(run.iter().copied())?, stroke, ink.clone())?;
            }
        }
        Ok(())
    }
}

/// The scale's colors from the bottom of the trace to the top.
pub(super) fn rising(colors: &[(f32, Color)], height: f32) -> Result<Gradient, DrawError> {
    let bottom = Point::new(0., height)?;
    Ok(Gradient::linear(bottom, Point::default(), colors)?)
}

/// Faint at the level `down` from the top, stronger away from it.
fn shade(
    color: Color,
    colors: &[(f32, Color)],
    down: f32,
    height: f32,
) -> Result<Gradient, DrawError> {
    let mut places: Vec<f32> = colors.iter().map(|(place, _)| 1. - place).collect();
    places.extend([0., down, 1.]);
    places.sort_by(f32::total_cmp);
    places.dedup();
    let stops = places
        .into_iter()
        .map(|place| {
            let side = if place < down { down } else { 1. - down };
            let away = if side > 0. {
                (place - down).abs() / side
            } else {
                0.
            };
            let color = color_at(colors, 1. - place)?.unwrap_or(color);
            let color = color.with_alpha(color.alpha() * (0.06 + 0.44 * away))?;
            Ok((place, color))
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    Ok(Gradient::linear(
        Point::default(),
        Point::new(0., height)?,
        stops,
    )?)
}
