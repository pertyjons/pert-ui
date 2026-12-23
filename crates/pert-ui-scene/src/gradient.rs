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
    /// The linear axis is empty, the ellipse or its inner fraction is invalid,
    /// or the sweep angles are non-finite or outside `(0, 360]` degrees.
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

/// Validated, pre-baked color stops shared across gradients.
#[derive(Clone, Debug, PartialEq)]
pub struct GradientStops {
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
#[inline]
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
/// [`from_lab`] for several colors held as one array per channel, a shape the
/// compiler can evaluate with vector instructions.
fn from_lab_lanes<const N: usize>(channels: &mut [[f32; N]; 3]) {
    let [x, y, z] = channels;
    for ((x, y), z) in x.iter_mut().zip(y).zip(z) {
        [*x, *y, *z] = from_lab([*x, *y, *z]);
    }
}
/// Validates a sequence of gradient stop offsets (at least 2 and at most
/// [`Gradient::MAX_STOPS`], monotonic within `0.0..=1.0`).
///
/// # Errors
/// Returns [`GradientError::Stops`] when the count, range or ordering is invalid.
pub fn validate_gradient_stops<T>(stops: &[(f32, T)]) -> Result<(), GradientError> {
    if !(2..=Gradient::MAX_STOPS).contains(&stops.len())
        || stops.iter().any(|(t, _)| !(0. ..=1.).contains(t))
        || stops.windows(2).any(|w| w[0].0 > w[1].0)
    {
        return Err(GradientError::Stops);
    }
    Ok(())
}
impl GradientStops {
    /// Whether these stops match `stops` in `space`.
    #[must_use]
    pub fn matches(&self, stops: &[(f32, Color)], space: GradientSpace) -> bool {
        self.space == space && self.original == stops
    }
    /// Validates and prepares shared gradient stops in `space`.
    ///
    /// # Errors
    /// Returns [`GradientError::Stops`] when the stop list is invalid.
    pub fn new(stops: &[(f32, Color)], space: GradientSpace) -> Result<Arc<Self>, GradientError> {
        validate_gradient_stops(stops)?;
        Ok(Self::prepare(stops, space))
    }
    fn prepare(stops: &[(f32, Color)], space: GradientSpace) -> Arc<Self> {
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
    /// Use the final stop as a solid for a theme-generated or built-in widget
    /// gradient when a frame exceeds the numeric evaluation range.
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

/// Logical geometry of a [`Gradient`], in component-local or window logical pixels.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientGeometry {
    /// Linear ramp starting at `start` and advancing along `axis` (`end - start`).
    Linear {
        /// Starting point in logical pixels.
        start: [f64; 2],
        /// Displacement from start to end in logical pixels.
        axis: [f64; 2],
    },
    /// Concentric elliptical ramp centered at `center`.
    Radial {
        /// Center in logical pixels.
        center: [f64; 2],
        /// Positive outer radii in logical pixels.
        radii: [f64; 2],
        /// Inner ellipse fraction in `0.0..1.0`.
        inner: f32,
    },
    /// Angular sweep around `center`, measured clockwise from `+x` in y-down coordinates.
    Sweep {
        /// Center in logical pixels.
        center: [f64; 2],
        /// Starting angle in degrees, normalized to `[0.0, 360.0)`.
        start_degrees: f32,
        /// Positive clockwise angular span in degrees, within `(0.0, 360.0]`.
        sweep_degrees: f32,
    },
}

/// Frame-specific projection prepared from a validated gradient. The position
/// and parameters are in physical pixels (or isotropic scale factors and unit
/// start-ray direction for sweeps), incorporating viewport scaling independently
/// on both axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientMapping {
    coefficients: [f32; 4],
    parameters: [f32; 4],
}
impl GradientMapping {
    /// Physical origin followed by the two scale or projection coefficients.
    #[must_use]
    pub const fn coefficients(self) -> [f32; 4] {
        self.coefficients
    }
    /// Geometry-specific prepared parameters:
    /// - Linear: `[axis_x, axis_y, 0.0, 0.0]`
    /// - Radial: `[radius_x, radius_y, inner, 0.0]`
    /// - Sweep: `[cos_start, sin_start, span_rad, 0.0]`
    #[must_use]
    pub const fn parameters(self) -> [f32; 4] {
        self.parameters
    }
}

/// Immutable linear, concentric elliptical, or angular sweep paint in
/// component-local logical pixels.
/// Clones share their stops. New gradients use Oklab interpolation and pad extension.
/// Adjacent equal offsets create a jump; exactly at a jump the last stop wins.
/// Stop colors extend to the interval endpoints if those have no explicit stop.
///
/// ```
/// # use pert_ui_scene as pert_ui;
/// use pert_ui::{Color, Gradient, Point};
/// let title = Gradient::linear(Point::default(), Point::new(40., 0.)?,
///     [(0., Color::ACCENT), (1., Color::SURFACE)])?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    policy: GradientRangePolicy,
    geometry: GradientGeometry,
    extend: GradientExtend,
    stops: Arc<GradientStops>,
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
            geometry: GradientGeometry::Linear {
                start: [x, y],
                axis: [dx, dy],
            },
            policy: GradientRangePolicy::Strict,
            extend: GradientExtend::Pad,
            stops: GradientStops::new(stops.as_ref(), GradientSpace::Oklab)?,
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
            geometry: GradientGeometry::Radial {
                center: [f64::from(center.x()), f64::from(center.y())],
                radii: [f64::from(radii.width()), f64::from(radii.height())],
                inner,
            },
            policy: GradientRangePolicy::Strict,
            extend: GradientExtend::Pad,
            stops: GradientStops::new(stops.as_ref(), GradientSpace::Oklab)?,
        })
    }
    /// Angular sweep ramp centered at `center`, measured clockwise from `+x` in
    /// y-down screen coordinates starting at `start_degrees` through
    /// `sweep_degrees` (`0.0 < sweep_degrees <= 360.0`).
    ///
    /// At the center and on the starting ray the phase is zero. With
    /// [`GradientExtend::Pad`], a partial sweep (`sweep_degrees < 360.0`) holds
    /// its final stop color from its ending ray back to its starting ray.
    ///
    /// # Errors
    /// Returns [`GradientError::Geometry`] for non-finite angles or
    /// `sweep_degrees` outside `(0.0, 360.0]`, and [`GradientError::Stops`] for
    /// invalid stops.
    pub fn sweep(
        center: Point,
        start_degrees: f32,
        sweep_degrees: f32,
        stops: impl AsRef<[(f32, Color)]>,
    ) -> Result<Self, GradientError> {
        if !start_degrees.is_finite()
            || !sweep_degrees.is_finite()
            || !(sweep_degrees > 0.0 && sweep_degrees <= 360.0)
        {
            return Err(GradientError::Geometry);
        }
        let mut start = f64::from(start_degrees).rem_euclid(360.0) as f32;
        if start >= 360.0 || start == 0.0 {
            start = 0.0;
        }
        Ok(Self {
            geometry: GradientGeometry::Sweep {
                center: [f64::from(center.x()), f64::from(center.y())],
                start_degrees: start,
                sweep_degrees,
            },
            policy: GradientRangePolicy::Strict,
            extend: GradientExtend::Pad,
            stops: GradientStops::new(stops.as_ref(), GradientSpace::Oklab)?,
        })
    }
    /// Replaces the interpolation space, preparing the bounded stop list once.
    #[must_use]
    pub fn with_space(mut self, space: GradientSpace) -> Self {
        if self.space() != space {
            self.stops = GradientStops::prepare(&self.stops.original, space);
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
    /// Content key for indexing ramps independently of placement. Equal
    /// stops in the same space have the same key; confirm equality after a hit.
    #[must_use]
    pub fn ramp_key(&self) -> u64 {
        self.stops.key
    }

    /// Sets the numeric range policy for this gradient.
    #[must_use]
    pub fn with_range_policy(mut self, policy: GradientRangePolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Builds a gradient from validated shared [`GradientStops`] using
    /// [`GradientRangePolicy::LastStop`].
    #[must_use]
    pub fn from_stops(
        geometry: GradientGeometry,
        extend: GradientExtend,
        stops: Arc<GradientStops>,
    ) -> Self {
        Self {
            geometry,
            extend,
            stops,
            policy: GradientRangePolicy::LastStop,
        }
    }
    /// Logical geometry of this gradient.
    #[must_use]
    pub const fn geometry(&self) -> GradientGeometry {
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
    /// Places a component-local gradient into scene coordinates at `origin`
    /// and uniform view scale `view`.
    #[must_use]
    pub fn placed(&self, origin: (f64, f64), view: f32) -> Self {
        let scale = f64::from(view);
        let geometry = match self.geometry {
            GradientGeometry::Linear { start, axis } => GradientGeometry::Linear {
                start: [origin.0 + start[0] * scale, origin.1 + start[1] * scale],
                axis: [axis[0] * scale, axis[1] * scale],
            },
            GradientGeometry::Radial {
                center,
                radii,
                inner,
            } => GradientGeometry::Radial {
                center: [origin.0 + center[0] * scale, origin.1 + center[1] * scale],
                radii: [radii[0] * scale, radii[1] * scale],
                inner,
            },
            GradientGeometry::Sweep {
                center,
                start_degrees,
                sweep_degrees,
            } => GradientGeometry::Sweep {
                center: [origin.0 + center[0] * scale, origin.1 + center[1] * scale],
                start_degrees,
                sweep_degrees,
            },
        };
        Self {
            geometry,
            ..self.clone()
        }
    }
    /// Prepares a window-space scene gradient for physical-pixel evaluation.
    /// For backend replay use [`Self::prepare_paint`] to apply the recorded range policy.
    ///
    /// # Errors
    /// Returns [`GradientError::OutOfRange`] for origins beyond 2²² pixels,
    /// or coefficients that overflow, underflow, or exceed 65,536 per pixel.
    /// Preparation also rejects phase uncertainty larger than 1/1024 of the
    /// narrowest distinct stop interval (for sweeps, `8 ε · 2π / span_rad`
    /// bounds narrow spans so angular rounding stays within the same tolerance);
    /// for linear and radial gradients, repeated phases and hard stops
    /// additionally require uncertainty below a quarter pixel.
    pub fn prepare(&self, mapping: &FrameMapping) -> Result<GradientMapping, GradientError> {
        let [sx, sy, _] = mapping.factors();
        let ([x, y, dx, dy], inner) = match self.geometry {
            GradientGeometry::Sweep {
                center: [x, y],
                start_degrees,
                sweep_degrees,
            } => {
                let origin = [x * sx, y * sy];
                let inv_sx = 1.0 / sx;
                let inv_sy = 1.0 / sy;
                let start_rad = f64::from(start_degrees).to_radians();
                let span_rad = f64::from(sweep_degrees).to_radians();
                let inv_span = 1.0 / span_rad;
                if !origin[0].is_finite()
                    || !origin[1].is_finite()
                    || origin[0].abs() > 4194304.0
                    || origin[1].abs() > 4194304.0
                    || [inv_sx, inv_sy, inv_span].iter().any(|v| {
                        !v.is_finite()
                            || v.abs() > 65536.0
                            || (*v != 0.0 && (*v as f32).abs() < f32::MIN_POSITIVE)
                    })
                {
                    return Err(GradientError::OutOfRange);
                }
                let mut gap = 1f64;
                for pair in self.stops().windows(2) {
                    let d = f64::from(pair[1].0) - f64::from(pair[0].0);
                    if d > 0.0 {
                        gap = gap.min(d);
                    }
                }
                let uncertainty = 8.0 * f64::from(f32::EPSILON) * std::f64::consts::TAU / span_rad;
                if !uncertainty.is_finite() || uncertainty > gap / 1024.0 {
                    return Err(GradientError::OutOfRange);
                }
                let cos_start = start_rad.cos() as f32;
                let sin_start = start_rad.sin() as f32;
                let span = span_rad as f32;
                if !cos_start.is_finite()
                    || !sin_start.is_finite()
                    || !span.is_finite()
                    || span <= 0.0
                {
                    return Err(GradientError::OutOfRange);
                }
                return Ok(GradientMapping {
                    coefficients: [origin[0], origin[1], inv_sx, inv_sy].map(|v| v as f32),
                    parameters: [cos_start, sin_start, span, 0.0],
                });
            }
            GradientGeometry::Linear {
                start: [x, y],
                axis: [dx, dy],
            } => ([x, y, dx, dy], None),
            GradientGeometry::Radial {
                center: [x, y],
                radii: [dx, dy],
                inner,
            } => ([x, y, dx, dy], Some(inner)),
        };
        let (a, b) = if inner.is_some() {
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
            magnitude = magnitude.min(if inner.is_some() {
                2.
            } else {
                2. + 2. * terms[0].min(terms[1])
            });
        }
        let remaining = 1. - f64::from(inner.unwrap_or(0.));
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
        let slope = if inner.is_some() {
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
            parameters: [axis[0], axis[1], inner.unwrap_or(0.0), 0.0],
        })
    }
    /// Evaluates physical pixel (x, y) using this gradient's frame mapping,
    /// returning premultiplied linear RGBA with frame-anchored ordered RGB dither.
    #[must_use]
    pub fn sample(&self, mapping: GradientMapping, x: u32, y: u32) -> [f32; 4] {
        let [r, g, b, alpha] = self.interpolate(mapping, x, y);
        if alpha == 0. {
            return [0.; 4];
        }
        let d = dither(rank(x, y));
        let [r, g, b] = [r, g, b].map(|v| dithered(v, d) * alpha);
        [r, g, b, alpha]
    }

    /// Returns the dithered sRGB bytes and alpha 255 at physical pixel
    /// `(x, y)`, or `None` if the interpolated alpha is below one.
    ///
    /// Use the mapping from [`Self::prepare`] for this gradient and frame.
    /// A renderer can copy the result directly at full coverage. For partial
    /// coverage or translucent samples, blend [`Self::sample`] in linear light.
    /// Each dither phase initializes a shared table of rounding thresholds
    /// on first use (68 KiB including the shared index across all phases).
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::{Color, FrameMapping, Gradient, Point, Viewport};
    /// let frame = FrameMapping::new(80, 20, Viewport::new(80., 20., 1.)?)?;
    /// let ramp = Gradient::linear(Point::default(), Point::new(80., 0.)?,
    ///     [(0., Color::WHITE), (1., Color::WHITE)])?;
    /// assert_eq!(ramp.sample_opaque_srgba8(ramp.prepare(&frame)?, 0, 0), Some([255; 4]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn sample_opaque_srgba8(
        &self,
        mapping: GradientMapping,
        x: u32,
        y: u32,
    ) -> Option<[u8; 4]> {
        let [r, g, b, alpha] = self.interpolate(mapping, x, y);
        if alpha != 1. {
            return None;
        }
        let thresholds = thresholds(rank(x, y));
        let [r, g, b] = [r, g, b].map(|v| quantize(v, thresholds));
        Some([r, g, b, 255])
    }

    /// Writes the dithered sRGB bytes of consecutive physical pixels of row
    /// `y`, starting at column `x`, and returns whether every pixel was opaque.
    ///
    /// Each written pixel equals [`Self::sample_opaque_srgba8`] exactly. If
    /// this returns `false`, the interpolated alpha was below one somewhere
    /// and the contents of `out` are unspecified. A padded diagonal
    /// linear ramp whose stops are all opaque shares its stop selection between
    /// pixels, which makes long runs cheaper than separate samples. Other
    /// gradients are sampled one pixel at a time.
    #[must_use]
    pub fn sample_opaque_srgba8_row(
        &self,
        mapping: GradientMapping,
        x: u32,
        y: u32,
        out: &mut [[u8; 4]],
    ) -> bool {
        let [dx, dy, ..] = mapping.parameters;
        let shared = matches!(self.geometry, GradientGeometry::Linear { .. })
            && self.extend == GradientExtend::Pad
            && dx != 0.
            && dy != 0.
            && self.stops().iter().all(|(_, color)| color.alpha() == 1.);
        if shared {
            self.opaque_ramp_row(mapping, x, y, out);
            return true;
        }
        // Indexed, since a range of columns would step past the last one.
        for (i, pixel) in out.iter_mut().enumerate() {
            let Some(bytes) = self.sample_opaque_srgba8(mapping, x + i as u32, y) else {
                return false;
            };
            *pixel = bytes;
        }
        true
    }

    /// The row of a padded diagonal ramp between opaque stops. Runs of pixels
    /// clear of every stop share their pair of stops. The others, where a tie
    /// may decide the stop, take the per-pixel path.
    fn opaque_ramp_row(&self, mapping: GradientMapping, x: u32, y: u32, out: &mut [[u8; 4]]) {
        // Wider than the distance at which `interpolate` rebases a comparison.
        const CLEAR: f32 = 0.0011;
        const LANES: usize = 8;
        let [ox, oy, a, b] = mapping.coefficients;
        let across = (y as f32 + 0.5 - oy) * b;
        let phase = |x: u32| (x as f32 + 0.5 - ox) * a + across;
        let tables: [_; LANES] = std::array::from_fn(|i| thresholds(rank(i as u32, y)));
        let stops = self.stops();
        let mut done = 0;
        while done < out.len() {
            let column = x + done as u32;
            let first = phase(column);
            let end = stops.partition_point(|stop| stop.0 <= first);
            let low = end.checked_sub(1).map_or(f32::NEG_INFINITY, |i| stops[i].0) + CLEAR;
            let high = stops.get(end).map_or(f32::INFINITY, |stop| stop.0) - CLEAR;
            let clear = |x: u32| {
                let phase = phase(x);
                low < phase && phase < high
            };
            if !clear(column) {
                let [r, g, b, _] = self.interpolate(mapping, column, y);
                let table = tables[column as usize % LANES];
                let [r, g, b] = [r, g, b].map(|v| quantize(v, table));
                out[done] = [r, g, b, 255];
                done += 1;
                continue;
            }
            // The phase is monotone along the row, so the run ends where the
            // first pixel is no longer clear.
            let mut length = 1;
            let mut past = out.len() - done;
            while length < past {
                let middle = length + (past - length) / 2;
                if clear(column + middle as u32) {
                    length = middle + 1;
                } else {
                    past = middle;
                }
            }
            let run = &mut out[done..done + length];
            if end == 0 || end == stops.len() {
                let [r, g, b, _] = self.interpolate(mapping, column, y);
                let period: [_; LANES] = std::array::from_fn(|i| {
                    let table = tables[(column as usize + i) % LANES];
                    let [r, g, b] = [r, g, b].map(|v| quantize(v, table));
                    [r, g, b, 255]
                });
                for (i, pixel) in run.iter_mut().enumerate() {
                    *pixel = period[i % LANES];
                }
            } else {
                let offset = stops[end - 1].0;
                let width = stops[end].0 - offset;
                let left = self.components()[end - 1];
                let right = self.components()[end];
                for (chunk, pixels) in run.chunks_mut(LANES).enumerate() {
                    let start = column + (chunk * LANES) as u32;
                    // Lanes past the end of a short chunk are computed but
                    // not written, so their columns may wrap.
                    let mix: [f32; LANES] = std::array::from_fn(|i| {
                        ((phase(start.wrapping_add(i as u32)) - offset) / width).clamp(0., 1.)
                    });
                    let mut channels: [[f32; LANES]; 3] = std::array::from_fn(|channel| {
                        mix.map(|f| left[channel] * (1. - f) + right[channel] * f)
                    });
                    match self.space() {
                        GradientSpace::Oklab => from_lab_lanes(&mut channels),
                        GradientSpace::Linear => {}
                        GradientSpace::Srgb => {
                            for v in channels.as_flattened_mut() {
                                *v = crate::color::srgb_decode(f64::from(v.clamp(0., 1.)));
                            }
                        }
                    }
                    for (i, pixel) in pixels.iter_mut().enumerate() {
                        let table = tables[(start as usize + i) % LANES];
                        let [r, g, b] = channels.map(|lanes| quantize(lanes[i], table));
                        *pixel = [r, g, b, 255];
                    }
                }
            }
            done += length;
        }
    }

    // Straight linear RGB before clipping and dithering.
    fn interpolate(&self, mapping: GradientMapping, x: u32, y: u32) -> [f32; 4] {
        let [ox, oy, a, b] = mapping.coefficients;
        let params = mapping.parameters;
        let dx = x as f32 + 0.5 - ox;
        let dy = y as f32 + 0.5 - oy;
        let (raw, rx, ry) = match self.geometry {
            GradientGeometry::Radial { inner, .. } => (
                (((dx / params[0]).powi(2) + (dy / params[1]).powi(2)).sqrt() - inner)
                    / (1. - inner),
                0.0,
                0.0,
            ),
            GradientGeometry::Linear { .. } if params[1] == 0. => (dx / params[0], 0.0, 0.0),
            GradientGeometry::Linear { .. } if params[0] == 0. => (dy / params[1], 0.0, 0.0),
            GradientGeometry::Linear { .. } => (dx * a + dy * b, 0.0, 0.0),
            GradientGeometry::Sweep { .. } => {
                let lx = dx * a;
                let ly = dy * b;
                if lx == 0.0 && ly == 0.0 {
                    (0.0, 0.0, 0.0)
                } else {
                    let cos_s = params[0];
                    let sin_s = params[1];
                    let span = params[2];
                    let rx = lx * cos_s + ly * sin_s;
                    let mut ry = -lx * sin_s + ly * cos_s;
                    let ry_mag = (lx * sin_s).abs() + (ly * cos_s).abs();
                    if rx >= 0.0 && ry.abs() <= SIDE_TIE * f32::EPSILON * ry_mag {
                        ry = 0.0;
                    }
                    (atan2_pos(ry, rx) / span, rx, ry)
                }
            }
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
            let (value, magnitude) = match self.geometry {
                GradientGeometry::Radial { inner, .. } => {
                    let radius = (inner + phase * (1. - inner)) * params[0].min(params[1]);
                    if radius < 0. {
                        return 1.;
                    }
                    let minor = params[0].min(params[1]);
                    let u = dx * (minor / params[0]);
                    let v = dy * (minor / params[1]);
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
                }
                GradientGeometry::Linear { .. } => {
                    // The axis projects onto itself as one, so the phase's own
                    // term has the phase's magnitude.
                    (
                        (dx - phase * params[0]) * a + (dy - phase * params[1]) * b,
                        (dx * a).abs() + (dy * b).abs() + phase.abs(),
                    )
                }
                GradientGeometry::Sweep { .. } => {
                    if rx == 0.0 && ry == 0.0 {
                        return if phase > 0.0 { -1.0 } else { 0.0 };
                    }
                    let rel = phase * params[2];
                    if rel >= std::f32::consts::TAU - 1e-5 {
                        return -1.0;
                    }
                    let (sr, cr) = sin_cos_f32(rel);
                    (cr * ry - sr * rx, (cr * ry).abs() + (sr * rx).abs())
                }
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
            let phase = cycle + if reverse { 1. - s.0 } else { s.0 };
            if s.0 == 0. || (phase - raw).abs() > 0.001 {
                return s.0 <= t;
            }
            if reverse {
                side(phase) <= 0.
            } else {
                side(phase) >= 0.
            }
        });
        let lower = end.saturating_sub(1);
        let (offset, color) = stops[lower];
        if end == 0 || end == stops.len() || offset == t {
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
                    rgb.map(|v| crate::color::srgb_decode(f64::from(v.clamp(0., 1.))))
                }
            };
            [r, g, b, alpha]
        }
    }
}

fn rank(x: u32, y: u32) -> usize {
    let mut rank = 0;
    for bit in 0..3 {
        let i = (x >> bit) & 1;
        let j = (y >> bit) & 1;
        rank = 4 * rank + 2 * (i ^ j) + j;
    }
    rank as usize
}

fn dither(rank: usize) -> f64 {
    ((rank as f64 + 0.5) / 64. - 0.5) / 255.
}

fn dithered(v: f32, d: f64) -> f32 {
    crate::color::srgb_decode(
        (crate::color::srgb_encode(f64::from(v.clamp(0., 1.))) + d).clamp(0., 1.),
    )
}

// The darkest dither at the lower end of each linear bin gives a lower
// bound for every phase. Across a bin the encoded value moves by at most
// 12.92 * 255 / 4096 < 1 byte, and the whole dither range adds < 1 more.
fn quantize(v: f32, thresholds_for_pixel: &[f32; 256]) -> u8 {
    static LOWER: std::sync::OnceLock<[u8; 4096]> = std::sync::OnceLock::new();
    let lower = LOWER.get_or_init(|| {
        let darkest = thresholds(0);
        std::array::from_fn(|i| darkest.partition_point(|&t| t <= i as f32 / 4096.) as u8)
    });
    let bin = ((v * 4096.) as usize).min(4095);
    let base = lower[bin];
    let next = base + u8::from(thresholds_for_pixel[base as usize] <= v);
    next + u8::from(thresholds_for_pixel[next as usize] <= v)
}

// Invert the monotone dither + quantization once per phase. Starting at the
// ideal inverse, step to the first f32 that reaches the decoded byte midpoint.
// This accounts for both f32 roundings in the linear-light reference path.
fn thresholds(phase: usize) -> &'static [f32; 256] {
    use std::sync::OnceLock;
    static TABLES: [OnceLock<[f32; 256]>; 64] = [const { OnceLock::new() }; 64];
    TABLES[phase].get_or_init(|| {
        let d = dither(phase);
        std::array::from_fn(|i| {
            if i == 255 {
                return f32::INFINITY;
            }
            let midpoint = (i as f64 + 0.5) / 255.;
            let target = crate::color::srgb_decode(midpoint);
            let mut first = crate::color::srgb_decode(midpoint - d);
            while dithered(first, d) < target {
                first = first.next_up();
            }
            while dithered(first.next_down(), d) >= target {
                first = first.next_down();
            }
            first
        })
    })
}

/// How many rounding steps of its terms' magnitude a boundary side may lie
/// from zero and still be a tie; `gradients.wgsl` in `pert-ui-wgpu` holds the
/// same factor. The terms' magnitude is at most twice the magnitude
/// [`Gradient::prepare`] bounds with eight steps, so the tie reaches no
/// further than the phase uncertainty admitted there: at most a quarter
/// pixel for a gradient at the limit of the range, where a hard stop may
/// move by that much towards its start, and far less otherwise.
const SIDE_TIE: f32 = 4.;

/// Shared deterministic `f32` `atan(z)` on `[0, 1]` (max error ~1.1e-7),
/// mirrored verbatim in `pert-ui-wgpu/src/shaders/gradients.wgsl` so CPU and GPU
/// avoid cross-driver `atan2` variance.
fn atan_unit(z: f32) -> f32 {
    let z2 = z * z;
    let p = -0.004_054_06;
    let p = p * z2 + 0.021_861_23;
    let p = p * z2 - 0.055_909_89;
    let p = p * z2 + 0.096_420_04;
    let p = p * z2 - 0.139_085_34;
    let p = p * z2 + 0.199_465_36;
    let p = p * z2 - 0.333_298_56;
    let p = p * z2 + 0.999_999_34;
    z * p
}

/// Shared deterministic clockwise angle in `[0, TAU)` from `+x` in y-down
/// coordinates, clamping `-tiny + TAU` to the largest `f32` strictly below
/// `TAU` so pixels strictly before the start ray stay on its incoming side.
fn atan2_pos(y: f32, x: f32) -> f32 {
    let ax = x.abs();
    let ay = y.abs();
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    let mut a = if ax >= ay {
        atan_unit(ay / ax)
    } else {
        std::f32::consts::FRAC_PI_2 - atan_unit(ax / ay)
    };
    if x < 0.0 {
        a = std::f32::consts::PI - a;
    }
    if y < 0.0 {
        a = std::f32::consts::TAU - a;
        if a >= std::f32::consts::TAU {
            a = f32::from_bits(std::f32::consts::TAU.to_bits() - 1);
        }
    }
    a
}

/// Shared deterministic `f32` `(sin(rad), cos(rad))` via quadrant reduction
/// onto `[-π/4, π/4]` (max error ~8.1e-7), mirrored verbatim in `gradients.wgsl`.
fn sin_cos_f32(rad: f32) -> (f32, f32) {
    let q = (rad / std::f32::consts::FRAC_PI_2 + 0.5).floor();
    let x = rad - q * std::f32::consts::FRAC_PI_2;
    let x2 = x * x;
    let s = x
        * (1.0
            + x2 * (-1.0 / 6.0
                + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362_880.0)))));
    let c = 1.0 + x2 * (-0.5 + x2 * (1.0 / 24.0 + x2 * (-1.0 / 720.0 + x2 * (1.0 / 40_320.0))));
    match (q as i32).rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

impl crate::resources::SceneResource for Gradient {
    fn content_key(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.stops.key.hash(&mut h);
        self.extend.hash(&mut h);
        self.policy.hash(&mut h);
        let hash_f64 = |v: f64, h: &mut DefaultHasher| {
            (if v == 0. { 0 } else { v.to_bits() }).hash(h);
        };
        let hash_f32 = |v: f32, h: &mut DefaultHasher| {
            (if v == 0. { 0 } else { v.to_bits() }).hash(h);
        };
        match self.geometry {
            GradientGeometry::Linear { start, axis } => {
                0u8.hash(&mut h);
                for v in start.into_iter().chain(axis) {
                    hash_f64(v, &mut h);
                }
            }
            GradientGeometry::Radial {
                center,
                radii,
                inner,
            } => {
                1u8.hash(&mut h);
                for v in center.into_iter().chain(radii) {
                    hash_f64(v, &mut h);
                }
                hash_f32(inner, &mut h);
            }
            GradientGeometry::Sweep {
                center,
                start_degrees,
                sweep_degrees,
            } => {
                2u8.hash(&mut h);
                for v in center {
                    hash_f64(v, &mut h);
                }
                hash_f32(start_degrees, &mut h);
                hash_f32(sweep_degrees, &mut h);
            }
        }
        h.finish()
    }
}

#[cfg(test)]
mod tests;
