//! Immutable gradient descriptions and the reference sampler used by renderers.
use crate::{Color, FrameMapping, Point, Size};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// Space in which premultiplied stop components are interpolated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GradientSpace {
    /// Perceptual Oklab. Converted back to linear sRGB and clipped before blending.
    #[default]
    Oklab,
    /// Linear sRGB light intensities.
    Linear,
    /// Gamma-encoded sRGB components.
    Srgb,
}

/// Mapping of positions outside the gradient interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GradientExtend {
    /// Hold the nearest endpoint.
    #[default]
    Pad,
    /// Tile the ramp; each integer samples its beginning.
    Repeat,
    /// Alternate forward and backward ramps; odd integers sample the end.
    Reflect,
}

/// An invalid gradient description or unrepresentable frame mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GradientError {
    /// Supply 2–16 stops with finite, nondecreasing offsets in 0..=1.
    #[error("invalid gradient stops")]
    Stops,
    /// The linear axis is empty, or the ellipse or its inner fraction is invalid.
    #[error("invalid gradient geometry")]
    Geometry,
    /// The mapped geometry exceeds the sampler's finite evaluation domain.
    #[error("gradient geometry exceeds the frame evaluation range")]
    OutOfRange,
}

/// Index into one owned scene's gradient table. Resolve through
/// [`DisplayList::gradient`](crate::DisplayList::gradient); never persist across frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct GradientId(pub(crate) usize);
impl GradientId {
    /// Index within the scene that issued this ID.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stops {
    original: Vec<(f32, Color)>,
    prepared: Vec<[f32; 4]>,
    space: GradientSpace,
    key: u64,
}
pub(crate) fn lab([r, g, b]: [f64; 3]) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}
pub(crate) fn from_lab([light, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (light + 0.39633778 * a + 0.21580376 * b).powi(3);
    let m = (light - 0.105561346 * a - 0.06385417 * b).powi(3);
    let s = (light - 0.08948418 * a - 1.2914855 * b).powi(3);
    [
        4.0767417 * l - 3.3077116 * m + 0.23096994 * s,
        -1.268438 * l + 2.6097574 * m - 0.3413194 * s,
        -0.0041960864 * l - 0.7034186 * m + 1.7076147 * s,
    ]
    .map(|v| v.clamp(0., 1.))
}
pub(crate) fn validate_stops<T>(stops: &[(f32, T)]) -> Result<(), GradientError> {
    if !(2..=Gradient::MAX_STOPS).contains(&stops.len())
        || stops.iter().any(|(t, _)| !(0. ..=1.).contains(t))
        || stops.windows(2).any(|w| w[0].0 > w[1].0)
    {
        return Err(GradientError::Stops);
    }
    Ok(())
}
impl Stops {
    pub(crate) fn matches(&self, stops: &[(f32, Color)], space: GradientSpace) -> bool {
        self.space == space && self.original == stops
    }
    fn new(stops: &[(f32, Color)], space: GradientSpace) -> Result<Arc<Self>, GradientError> {
        validate_stops(stops)?;
        Ok(Self::prepare(stops, space))
    }
    pub(crate) fn prepare(stops: &[(f32, Color)], space: GradientSpace) -> Arc<Self> {
        let mut hash = DefaultHasher::new();
        space.hash(&mut hash);
        let prepared = stops
            .iter()
            .map(|(t, color)| {
                for v in std::iter::once(*t).chain(color.channels()) {
                    (if v == 0. { 0 } else { v.to_bits() }).hash(&mut hash);
                }
                let [r, g, b, a] = color.channels();
                let components = match space {
                    GradientSpace::Oklab => lab([r, g, b].map(f64::from)).map(|v| v as f32),
                    GradientSpace::Linear => [r, g, b],
                    GradientSpace::Srgb => {
                        let [r, g, b, _] = color.to_srgb();
                        [r, g, b]
                    }
                };
                [components[0] * a, components[1] * a, components[2] * a, a]
            })
            .collect();
        Arc::new(Self {
            original: stops.to_vec(),
            prepared,
            space,
            key: hash.finish(),
        })
    }
}

/// Behavior when a frame cannot represent a gradient accurately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GradientRangePolicy {
    /// Report the range error for directly authored gradients.
    Strict,
    /// Use the final stop as a solid for a theme-generated gradient.
    LastStop,
}
/// Frame-specific source for rendering a recorded gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreparedPaint {
    /// Sample the gradient with these projection coefficients.
    Gradient(GradientMapping),
    /// Draw this straight linear color through ordinary solid compositing.
    Solid(Color),
}

/// Frame-specific projection prepared from a validated gradient. The position
/// and axis are in physical pixels, with coefficients incorporating viewport
/// scaling independently on both axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientMapping {
    coefficients: [f32; 4],
    axis: [f32; 2],
}
impl GradientMapping {
    /// Physical origin followed by the two coefficients applied to displacement.
    #[must_use]
    pub fn coefficients(self) -> [f32; 4] {
        self.coefficients
    }
    /// Start-to-end displacement for a line, or the outer radii of the ellipse.
    #[must_use]
    pub fn axis(self) -> [f32; 2] {
        self.axis
    }
}

/// Immutable linear or concentric elliptical paint in component-local logical pixels.
/// Clones share their stops. New gradients use Oklab interpolation and pad extension.
/// Adjacent equal offsets create a jump; exactly at a jump the last stop wins.
/// Stop colors extend to the interval endpoints if those have no explicit stop.
///
/// ```
/// use pert_ui_runtime::{Color, Gradient, Point};
/// let title = Gradient::linear(Point::default(), Point::new(40., 0.)?,
///     [(0., Color::ACCENT), (1., Color::SURFACE)])?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    policy: GradientRangePolicy,
    geometry: [f64; 4],
    inner: Option<f32>,
    extend: GradientExtend,
    stops: Arc<Stops>,
}
impl Gradient {
    /// Maximum number of stops admitted at construction.
    pub const MAX_STOPS: usize = 16;
    /// Linear ramp along the segment from `start` to `end`; clipping never rescales it.
    ///
    /// # Errors
    /// Returns [`GradientError::Geometry`] for coincident endpoints or
    /// [`GradientError::Stops`] for invalid offsets or count.
    pub fn linear(
        start: Point,
        end: Point,
        stops: impl AsRef<[(f32, Color)]>,
    ) -> Result<Self, GradientError> {
        let [x, y] = [start.x(), start.y()].map(f64::from);
        let dx = f64::from(end.x()) - x;
        let dy = f64::from(end.y()) - y;
        if dx == 0. && dy == 0. {
            return Err(GradientError::Geometry);
        }
        Ok(Self {
            geometry: [x, y, dx, dy],
            policy: GradientRangePolicy::Strict,
            inner: None,
            extend: GradientExtend::Pad,
            stops: Stops::new(stops.as_ref(), GradientSpace::Oklab)?,
        })
    }
    /// Elliptical ramp centered at `center`. Both outer radii are positive logical
    /// lengths. The inner ellipse has the same center and radii multiplied by
    /// `inner`; its boundary is position zero and the outer ellipse is position one.
    ///
    /// # Errors
    /// Returns [`GradientError::Geometry`] for a zero radius or an inner fraction
    /// outside `0..1`, and [`GradientError::Stops`] for invalid stops.
    pub fn radial(
        center: Point,
        radii: Size,
        inner: f32,
        stops: impl AsRef<[(f32, Color)]>,
    ) -> Result<Self, GradientError> {
        if radii.width() <= 0. || radii.height() <= 0. || !(0. ..1.).contains(&inner) {
            return Err(GradientError::Geometry);
        }
        Ok(Self {
            geometry: [center.x(), center.y(), radii.width(), radii.height()].map(f64::from),
            policy: GradientRangePolicy::Strict,
            inner: Some(inner),
            extend: GradientExtend::Pad,
            stops: Stops::new(stops.as_ref(), GradientSpace::Oklab)?,
        })
    }
    /// Replaces the interpolation space, preparing the bounded stop list once.
    #[must_use]
    pub fn with_space(mut self, space: GradientSpace) -> Self {
        if self.space() != space {
            self.stops = Stops::prepare(&self.stops.original, space);
        }
        self
    }
    /// Replaces the extension used outside the unit interval.
    #[must_use]
    pub fn with_extend(mut self, extend: GradientExtend) -> Self {
        self.extend = extend;
        self
    }
    /// The chosen interpolation space.
    #[must_use]
    pub fn space(&self) -> GradientSpace {
        self.stops.space
    }
    /// The chosen extension.
    #[must_use]
    pub fn extend(&self) -> GradientExtend {
        self.extend
    }
    /// Original offsets and straight linear colors, in caller order.
    pub fn stops(&self) -> &[(f32, Color)] {
        &self.stops.original
    }
    /// Components premultiplied in the chosen interpolation space, parallel to [`Self::stops`].
    pub fn components(&self) -> &[[f32; 4]] {
        &self.stops.prepared
    }
    /// Inner radius fraction for an ellipse, absent for linear geometry.
    #[must_use]
    pub fn inner(&self) -> Option<f32> {
        self.inner
    }
    /// Content key for indexing ramps independently of placement. Equal
    /// stops in the same space have the same key; confirm equality after a hit.
    #[must_use]
    pub fn ramp_key(&self) -> u64 {
        self.stops.key
    }

    pub(crate) fn themed(
        geometry: [f64; 4],
        inner: Option<f32>,
        extend: GradientExtend,
        stops: Arc<Stops>,
    ) -> Self {
        Self {
            geometry,
            inner,
            extend,
            stops,
            policy: GradientRangePolicy::LastStop,
        }
    }
    /// Position and axis displacement (or ellipse radii) in logical coordinates.
    #[must_use]
    pub fn geometry(&self) -> [f64; 4] {
        self.geometry
    }
    /// Behavior at the frame-dependent numeric limit.
    #[must_use]
    pub fn range_policy(&self) -> GradientRangePolicy {
        self.policy
    }
    /// Prepares a recorded gradient for drawing, applying its range policy.
    ///
    /// # Errors
    /// Returns the strict preparation error for explicitly authored gradients.
    pub fn prepare_paint(&self, mapping: &FrameMapping) -> Result<PreparedPaint, GradientError> {
        match self.prepare(mapping) {
            Err(GradientError::OutOfRange) if self.policy == GradientRangePolicy::LastStop => Ok(
                PreparedPaint::Solid(self.stops.original[self.stops.original.len() - 1].1),
            ),
            result => result.map(PreparedPaint::Gradient),
        }
    }
    pub(crate) fn placed(&self, origin: (f64, f64), view: f32) -> Self {
        let [x, y, dx, dy] = self.geometry.map(|v| v * f64::from(view));
        Self {
            geometry: [origin.0 + x, origin.1 + y, dx, dy],
            ..self.clone()
        }
    }
    /// Prepares a window-space scene gradient for physical-pixel evaluation.
    /// For backend replay use [`Self::prepare_paint`] to apply the recorded range policy.
    /// Returns the pixel origin and two coefficients. For a linear gradient
    /// take their dot product with displacement; for an ellipse multiply
    /// displacement componentwise and take the length before applying `inner`.
    ///
    /// # Errors
    /// Returns [`GradientError::OutOfRange`] for origins beyond 2²² pixels,
    /// or coefficients that overflow, underflow, or exceed 65,536 per pixel.
    /// Preparation also rejects phase uncertainty larger than 1/1024 of the
    /// narrowest distinct stop interval across the frame. Repeated phases and
    /// hard stops additionally require uncertainty below a quarter pixel.
    pub fn prepare(&self, mapping: &FrameMapping) -> Result<GradientMapping, GradientError> {
        let [sx, sy, _] = mapping.factors();
        let [x, y, dx, dy] = self.geometry;
        let (a, b) = if self.inner.is_some() {
            (1. / dx / sx, 1. / dy / sy)
        } else {
            let norm = dx * dx + dy * dy;
            (dx / norm / sx, dy / norm / sy)
        };
        let origin = [x * sx, y * sy];
        if !origin[0].is_finite()
            || !origin[1].is_finite()
            || origin[0].abs() > 4194304.
            || origin[1].abs() > 4194304.
            || [a, b].iter().any(|v| {
                !v.is_finite()
                    || v.abs() > 65536.
                    || (*v != 0. && (*v as f32).abs() < f32::MIN_POSITIVE)
            })
        {
            return Err(GradientError::OutOfRange);
        }
        let axis = [dx * sx, dy * sy].map(|v| v as f32);
        if axis.iter().any(|v| !v.is_finite()) {
            return Err(GradientError::OutOfRange);
        }
        let extents = [mapping.frame_width(), mapping.frame_height()];
        let terms = std::array::from_fn::<_, 2, _>(|i| {
            origin[i]
                .abs()
                .max((f64::from(extents[i]) - origin[i]).abs())
                * [a, b][i].abs()
        });
        let mut magnitude = terms[0] + terms[1];
        if self.extend == GradientExtend::Pad {
            // Outside the interpolation interval pad is constant. Opposing
            // projection terms can still cancel into that interval.
            magnitude = magnitude.min(if self.inner.is_some() {
                2.
            } else {
                2. + 2. * terms[0].min(terms[1])
            });
        }
        let remaining = 1. - f64::from(self.inner.unwrap_or(0.));
        let rounding = origin
            .iter()
            .zip([a, b])
            .map(|(&v, k)| (v - f64::from(v as f32)).abs() * k.abs())
            .sum::<f64>();
        let uncertainty = (rounding + 8. * f64::from(f32::EPSILON) * magnitude) / remaining;
        let mut gap = 1f64;
        let mut hard = self.extend == GradientExtend::Repeat;
        for pair in self.stops().windows(2) {
            let d = f64::from(pair[1].0) - f64::from(pair[0].0);
            if d > 0. {
                gap = gap.min(d);
            } else {
                hard = true;
            }
        }
        let slope = if self.inner.is_some() {
            a.abs().min(b.abs()) / remaining
        } else {
            a.hypot(b)
        };
        if !uncertainty.is_finite()
            || uncertainty > gap / 1024.
            || (hard && (!slope.is_finite() || uncertainty > slope * 0.25))
        {
            return Err(GradientError::OutOfRange);
        }
        Ok(GradientMapping {
            coefficients: [origin[0], origin[1], a, b].map(|v| v as f32),
            axis,
        })
    }
    /// Evaluates physical pixel (x, y) using this gradient's frame mapping,
    /// returning premultiplied linear RGBA with frame-anchored ordered RGB dither.
    #[must_use]
    pub fn sample(&self, mapping: GradientMapping, x: u32, y: u32) -> [f32; 4] {
        let [ox, oy, a, b] = mapping.coefficients;
        let dx = x as f32 + 0.5 - ox;
        let dy = y as f32 + 0.5 - oy;
        let raw = match self.inner {
            Some(inner) => {
                (((dx / mapping.axis[0]).powi(2) + (dy / mapping.axis[1]).powi(2)).sqrt() - inner)
                    / (1. - inner)
            }
            None if mapping.axis[1] == 0. => dx / mapping.axis[0],
            None if mapping.axis[0] == 0. => dy / mapping.axis[1],
            None => dx * a + dy * b,
        };
        // Rebase comparisons at the boundary. A rounded reciprocal can put
        // an exact midpoint or seam just below its mathematical phase.
        //
        // A result within `SIDE_TIE` rounding steps of its terms is a tie
        // and reads as zero, the boundary itself. The terms cancel there, so
        // an evaluation that fuses a multiplication into the addition, as a
        // GPU may, leaves a residue of either sign where this one leaves
        // zero; the tie makes both decide such a pixel alike.
        let side = |phase: f32| {
            let (value, magnitude) = if let Some(inner) = self.inner {
                let radius = (inner + phase * (1. - inner)) * mapping.axis[0].min(mapping.axis[1]);
                if radius < 0. {
                    return 1.;
                }
                let minor = mapping.axis[0].min(mapping.axis[1]);
                let u = dx * (minor / mapping.axis[0]);
                let v = dy * (minor / mapping.axis[1]);
                let norm = radius.abs().max(u.abs()).max(v.abs());
                let (u, v, radius) = if norm > 1e15 || (norm > 0. && norm < 1e-15) {
                    (u / norm, v / norm, radius / norm)
                } else {
                    (u, v, radius)
                };
                (
                    u * u + v * v - radius * radius,
                    u * u + v * v + radius * radius,
                )
            } else {
                // The axis projects onto itself as one, so the phase's own
                // term has the phase's magnitude.
                (
                    (dx - phase * mapping.axis[0]) * a + (dy - phase * mapping.axis[1]) * b,
                    (dx * a).abs() + (dy * b).abs() + phase.abs(),
                )
            };
            if value.abs() <= SIDE_TIE * f32::EPSILON * magnitude {
                0.
            } else {
                value
            }
        };
        let periodic = self.extend != GradientExtend::Pad;
        let mut cycle = if periodic { raw.floor() } else { 0. };
        if periodic && (raw - raw.round()).abs() < 0.001 {
            let nearest = raw.round();
            cycle = if side(nearest) >= 0. {
                nearest
            } else {
                nearest - 1.
            };
        }
        let reverse = self.extend == GradientExtend::Reflect && cycle.rem_euclid(2.) == 1.;
        let local = raw - cycle;
        let t = if reverse { 1. - local } else { local }.clamp(0., 1.);
        let stops = self.stops();
        let end = stops.partition_point(|s| {
            if s.0 == 0. || (s.0 - t).abs() > 0.001 {
                return s.0 <= t;
            }
            if reverse {
                side(cycle + (1. - s.0)) <= 0.
            } else {
                side(cycle + s.0) >= 0.
            }
        });
        let lower = end.saturating_sub(1);
        let (offset, color) = stops[lower];
        let [r, g, b, alpha] = if end == 0 || end == stops.len() || offset == t {
            color.channels()
        } else {
            let f = ((t - offset) / (stops[end].0 - offset)).clamp(0., 1.);
            let left = self.components()[lower];
            let right = self.components()[end];
            let [r, g, b, alpha] = std::array::from_fn(|i| left[i] * (1. - f) + right[i] * f);
            if alpha <= 0. {
                return [0.; 4];
            }
            let rgb = [r / alpha, g / alpha, b / alpha];
            let [r, g, b] = match self.space() {
                GradientSpace::Oklab => from_lab(rgb),
                GradientSpace::Linear => rgb,
                GradientSpace::Srgb => {
                    rgb.map(|v| crate::drawing::srgb_decode(f64::from(v.clamp(0., 1.))))
                }
            };
            [r, g, b, alpha]
        };
        if alpha == 0. {
            return [0.; 4];
        }
        let mut rank = 0;
        for bit in 0..3 {
            let i = (x >> bit) & 1;
            let j = (y >> bit) & 1;
            rank = 4 * rank + 2 * (i ^ j) + j;
        }
        let d = ((f64::from(rank) + 0.5) / 64. - 0.5) / 255.;
        let [r, g, b] = [r, g, b].map(|v| {
            crate::drawing::srgb_decode(
                (crate::drawing::srgb_encode(f64::from(v.clamp(0., 1.))) + d).clamp(0., 1.),
            ) * alpha
        });
        [r, g, b, alpha]
    }
}
/// How many rounding steps of its terms' magnitude a boundary side may lie
/// from zero and still be a tie; `gradients.wgsl` in `pert-ui-wgpu` holds the
/// same factor. The terms' magnitude is at most twice the magnitude
/// [`Gradient::prepare`] bounds with eight steps, so the tie reaches no
/// further than the phase uncertainty admitted there: at most a quarter
/// pixel for a gradient at the limit of the range, where a hard stop may
/// move by that much towards its start, and far less otherwise.
const SIDE_TIE: f32 = 4.;
impl crate::resources::SceneResource for Gradient {
    fn content_key(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.stops.key.hash(&mut h);
        self.extend.hash(&mut h);
        self.policy.hash(&mut h);
        self.inner
            .map(|v| if v == 0. { 0 } else { v.to_bits() })
            .hash(&mut h);
        self.geometry
            .map(|v| if v == 0. { 0 } else { v.to_bits() })
            .hash(&mut h);
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeat_seam_and_hard_stop_take_the_right_hand_color() {
        let frame =
            FrameMapping::new(320, 24, crate::Viewport::new(320., 24., 1.).unwrap()).unwrap();
        let black = Color::from_srgb8(0, 0, 0, 255);
        let start = Point::new(0.5, 0.5).unwrap();
        let repeat = Gradient::linear(
            start,
            Point::new(41.5, 0.5).unwrap(),
            [(0., black), (1., Color::WHITE)],
        )
        .unwrap()
        .with_extend(GradientExtend::Repeat);
        assert!(repeat.sample(repeat.prepare(&frame).unwrap(), 41, 0)[0] < 0.001);
        let hard = Gradient::linear(
            start,
            Point::new(82.5, 0.5).unwrap(),
            [(0., black), (0.5, black), (0.5, Color::WHITE)],
        )
        .unwrap();
        let prepared = hard.prepare(&frame).unwrap();
        assert!(hard.sample(prepared, 40, 0)[0] < 0.001);
        assert!(hard.sample(prepared, 41, 0)[0] > 0.99);
        let stops = [(0., black), (0.5, black), (0.5, Color::WHITE)];
        let diagonal = Gradient::linear(start, Point::new(2.5, 12.5).unwrap(), stops).unwrap();
        assert!(diagonal.sample(diagonal.prepare(&frame).unwrap(), 1, 6)[0] > 0.99);
        let radial = Gradient::radial(start, Size::from([74, 74]), 0., stops).unwrap();
        assert!(radial.sample(radial.prepare(&frame).unwrap(), 12, 35)[0] > 0.99);
        // A hard stop that is the first stop, away from zero, through pixel
        // centers in every cycle: the terms of the side cancel there.
        let white = Color::WHITE;
        let first = [(0.375, black), (0.375, white), (1., black)];
        for extend in [
            GradientExtend::Pad,
            GradientExtend::Repeat,
            GradientExtend::Reflect,
        ] {
            let gradient = Gradient::linear(start, Point::new(16.5, 8.5).unwrap(), first)
                .unwrap()
                .with_extend(extend);
            let prepared = gradient.prepare(&frame).unwrap();
            // 2x + y = 15 is the stop in the first cycle, and the cycle is
            // 40 along that sum.
            // An odd cycle of Reflect runs backwards and is left out.
            let cycles: &[u32] = match extend {
                GradientExtend::Pad => &[0],
                GradientExtend::Repeat => &[0, 1, 2],
                _ => &[0, 2],
            };
            for &cycle in cycles {
                for y in (1..24u32).step_by(2) {
                    let sum = 15 + 40 * cycle;
                    if y + 2 > sum {
                        continue;
                    }
                    let x = (sum - y) / 2;
                    let on = gradient.sample(prepared, x, y)[0];
                    let before = gradient.sample(prepared, x - 1, y)[0];
                    assert!(on > 0.99, "{extend:?} cycle {cycle} at ({x}, {y}): {on}");
                    assert!(before < 0.01, "{extend:?} before ({x}, {y}): {before}");
                }
            }
        }
        let tiny = Gradient::linear(
            Point::default(),
            Point::new(3. / 65536., 0.).unwrap(),
            [(0., black), (1., Color::WHITE)],
        )
        .unwrap()
        .with_extend(GradientExtend::Repeat);
        assert!(matches!(
            tiny.prepare(&frame),
            Err(GradientError::OutOfRange)
        ));
    }

    #[test]
    fn invalid_geometry_or_stops_are_rejected_before_recording() {
        let a = Point::default();
        let b = Point::new(1., 0.).unwrap();
        let c = Color::WHITE;
        let stops = [(0., c), (1., c)];
        assert_eq!(Gradient::linear(a, a, stops), Err(GradientError::Geometry));
        for offsets in [[-0.1, 1.], [0., 1.1], [0.7, 0.6], [f32::NAN, 1.]] {
            assert_eq!(
                Gradient::linear(a, b, offsets.map(|t| (t, c))),
                Err(GradientError::Stops)
            );
        }
        assert_eq!(
            Gradient::linear(a, b, [(0., c); 17]),
            Err(GradientError::Stops)
        );
        assert_eq!(
            Gradient::linear(a, b, [(0., c); 1]),
            Err(GradientError::Stops)
        );
        assert_eq!(
            Gradient::radial(a, Size::from([0, 1]), 0., stops),
            Err(GradientError::Geometry)
        );
        assert_eq!(
            Gradient::radial(a, Size::from([1, 1]), 1., stops),
            Err(GradientError::Geometry)
        );
    }
}
