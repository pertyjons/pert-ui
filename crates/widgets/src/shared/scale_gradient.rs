//! Theme colors spread along a control's scale.
use crate::{
    Color, ColorRole, DrawError, FrameMapping, Gradient, GradientError, NormalizedValue, Painter,
    Point, Viewport,
};
use std::collections::BTreeMap;

/// Theme colors that follow a scale: each stop gives a place on it a role, and
/// the colors between two stops blend. Before the first and after the last stop
/// the nearest one continues.
///
/// [`LevelMeter`](crate::LevelMeter) and [`Trace`](crate::Trace) take one
/// through their `gradient` setters, so that a color means the same value in
/// both. The roles resolve on each paint and follow the theme.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{ColorRole, NormalizedValue, ParameterSpec, ScaleGradient};
/// let load = ParameterSpec::new("Load", 0.0_f32, 100.0, 0.0)?;
/// let heat = ScaleGradient::new([
///     (NormalizedValue::MIN, ColorRole::Success),
///     (load.normalize(&70.0)?, ColorRole::Warning),
///     (NormalizedValue::MAX, ColorRole::Error),
/// ])?;
/// assert_eq!(heat.stops().len(), 3);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use]
pub struct ScaleGradient {
    stops: Vec<(NormalizedValue, ColorRole)>,
}
impl ScaleGradient {
    /// The most stops one scale takes.
    pub const MAX_STOPS: usize = 12;

    /// Sorts the stops by place. The last of two at the same place wins.
    ///
    /// # Errors
    /// Returns [`GradientError::Stops`] unless two to [`Self::MAX_STOPS`]
    /// different places remain.
    pub fn new(
        stops: impl IntoIterator<Item = (NormalizedValue, ColorRole)>,
    ) -> Result<Self, GradientError> {
        let sorted: BTreeMap<_, _> = stops.into_iter().collect();
        if !(2..=Self::MAX_STOPS).contains(&sorted.len()) {
            return Err(GradientError::Stops);
        }
        Ok(Self {
            stops: sorted.into_iter().collect(),
        })
    }
    /// The stops in rising order.
    #[must_use]
    pub fn stops(&self) -> &[(NormalizedValue, ColorRole)] {
        &self.stops
    }
    /// The stops as `painter`'s colors.
    pub(crate) fn colors(&self, painter: &Painter) -> Vec<(f32, Color)> {
        let resolve = |&(place, role): &(NormalizedValue, _)| (place.get(), painter.color(role));
        self.stops.iter().map(resolve).collect()
    }
}

const _: () = assert!(ScaleGradient::MAX_STOPS + 3 <= Gradient::MAX_STOPS);

/// The color at `place` among rising `stops`, as a gradient over them has it
/// there, or `None` without stops.
pub(crate) fn color_at(stops: &[(f32, Color)], place: f32) -> Result<Option<Color>, DrawError> {
    let above = stops.iter().position(|&(stop, _)| stop >= place);
    let next = match above {
        None => return Ok(stops.last().map(|&(_, color)| color)),
        Some(0) => return Ok(stops.first().map(|&(_, color)| color)),
        Some(next) => next,
    };
    let ((from, low), (to, high)) = (stops[next - 1], stops[next]);
    // Sampled from a gradient between these two, laid so that `place` is at the
    // center of the only pixel, since blending has no other public form that is
    // sure to agree. Stops however close make a gradient of ordinary length.
    let length = 1024.;
    let start = 0.5 - (place - from) / (to - from) * length;
    let ends = [Point::new(start, 0.)?, Point::new(start + length, 0.)?];
    let gradient = Gradient::linear(ends[0], ends[1], [(0., low), (1., high)])?;
    let pixel = FrameMapping::new(1, 1, Viewport::new(1., 1., 1.)?)?;
    let [r, g, b, alpha] = gradient.sample(gradient.prepare(&pixel)?, 0, 0);
    if alpha <= 0. {
        return Ok(Some(Color::from_linear(0., 0., 0., 0.)?));
    }
    let [r, g, b] = [r, g, b].map(|channel| (channel / alpha).clamp(0., 1.));
    Ok(Some(Color::from_linear(r, g, b, alpha.min(1.))?))
}

#[cfg(test)]
mod tests;
