//! Shared with the matched recording study under plans/plot-probe.
use pert_ui::component::*;
use pert_ui_extras::plot::PlotMapping as Mapping;

// Only the crossing neighbors can be outside the expanded interval. Clip
// those endpoints in transformed space before narrowing to scene coordinates.
pub(super) fn vertices(
    samples: &[(f64, f64)],
    x: Mapping,
    y: Mapping,
    rect: Rect,
    reach: f64,
) -> Result<Vec<Point>, DrawError> {
    let mut points = Vec::with_capacity(samples.len());
    for (i, &(time, value)) in samples.iter().enumerate() {
        let px = x.pixel(time)?;
        let mut py = y.pixel(value)?;
        let clipped = px.clamp(-reach, x.extent() + reach);
        if px != clipped && samples.len() > 1 {
            let neighbor = if i == 0 { 1 } else { i - 1 };
            let (t, v) = samples[neighbor];
            let other = x.pixel(t)?;
            let height = y.pixel(v)?;
            if other != px {
                py = height + (py - height) * ((clipped - other) / (px - other));
            }
        }
        points.push(Point::new(
            rect.x() + clipped as f32,
            rect.y() + rect.height() - py as f32,
        )?);
    }
    Ok(points)
}
