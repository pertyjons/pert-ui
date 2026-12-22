//! Mapping a domain value to pixels along one axis, for views that zoom per axis.
use crate::GeometryError;

/// Maps a domain value, such as a time in seconds or a sample index, to a local
/// pixel along one axis, and back.
///
/// A timeline zooms in time while its rows keep their height, and a plot zooms
/// each axis independently. Neither is a drawing transform: text and strokes
/// stretched along one axis are never what such a view wants, so it maps
/// positions itself and draws undistorted, one `AxisMapping` per zooming axis.
/// `docs/rendering-platform.md` records why this is a mapping and not a transform.
///
/// The mapping is the domain value shown at pixel zero, [`Self::start`], and a
/// scale in [`Self::pixels_per_unit`]. Both are `f64` and a position is computed
/// relative to the start, so a value far from zero, such as sample 3,000,000,000
/// of a long recording, keeps its precision near the window, which a single
/// global `f32` coordinate would not. [`Self::pixel`] returns `f64`; narrow it to
/// `f32` for drawing after leaving out what lies outside the view.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::AxisMapping;
/// // Ten seconds from 60 s, over 500 pixels.
/// let time = AxisMapping::new(60.0, 50.0)?;
/// assert_eq!(time.pixel(62.0), 100.0);
/// assert_eq!(time.value(250.0), 65.0);
/// // Zoom in twofold, keeping the moment under pixel 100 where it is.
/// let zoomed = time.zoomed_at(100.0, 100.0)?;
/// assert_eq!(zoomed.pixel(62.0), 100.0);
/// assert_eq!(zoomed.visible(500.0), (61.0, 66.0));
/// // Ruler marks at least 40 pixels apart: every half second.
/// let marks: Vec<f64> = zoomed.ticks(500.0, 40.0).collect();
/// assert_eq!(marks.first(), Some(&61.0));
/// assert_eq!(marks[1], 61.5);
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisMapping {
    start: f64,
    pixels_per_unit: f64,
}

/// The most marks [`AxisMapping::ticks`] yields, whatever it is asked for.
const MAX_TICKS: usize = 10_000;

impl AxisMapping {
    /// A mapping that shows `start` at pixel zero and `pixels_per_unit` pixels
    /// per domain unit.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] when either is not finite and
    /// [`GeometryError::NonPositiveScale`] when the scale is not a positive
    /// normal number.
    pub fn new(start: f64, pixels_per_unit: f64) -> Result<Self, GeometryError> {
        if !start.is_finite() || !pixels_per_unit.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if !(pixels_per_unit > 0.0 && pixels_per_unit.is_normal()) {
            return Err(GeometryError::NonPositiveScale);
        }
        Ok(Self {
            start,
            pixels_per_unit,
        })
    }
    /// The domain value shown at pixel zero.
    #[must_use]
    pub const fn start(self) -> f64 {
        self.start
    }
    /// Pixels per domain unit.
    #[must_use]
    pub const fn pixels_per_unit(self) -> f64 {
        self.pixels_per_unit
    }
    /// The pixel at which `value` is shown, relative to the start.
    #[must_use]
    pub fn pixel(self, value: f64) -> f64 {
        (value - self.start) * self.pixels_per_unit
    }
    /// The domain value shown at `pixel`.
    #[must_use]
    pub fn value(self, pixel: f64) -> f64 {
        self.start + pixel / self.pixels_per_unit
    }
    /// The domain range shown by `extent_pixels` pixels from pixel zero, as
    /// start and end.
    #[must_use]
    pub fn visible(self, extent_pixels: f64) -> (f64, f64) {
        (self.start, self.value(extent_pixels))
    }
    /// The mapping at another scale that keeps the value under the pixel
    /// `anchor_pixel` where it is: what zooming at the pointer needs.
    ///
    /// The start moves by `anchor_pixel · (1/old − 1/new)`, computed without
    /// the anchor's absolute value, so zooming far from zero loses no precision and
    /// zooming to the same scale returns the mapping unchanged.
    ///
    /// # Errors
    /// As [`Self::new`] for the scale; [`GeometryError::NonFinite`] for a
    /// non-finite anchor or a start that overflows.
    pub fn zoomed_at(self, pixels_per_unit: f64, anchor_pixel: f64) -> Result<Self, GeometryError> {
        let zoomed = Self::new(self.start, pixels_per_unit)?;
        if !anchor_pixel.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if pixels_per_unit == self.pixels_per_unit {
            return Ok(self);
        }
        let shift = anchor_pixel * (self.pixels_per_unit.recip() - pixels_per_unit.recip());
        Self::new(zoomed.start + shift, pixels_per_unit)
    }
    /// The mapping with the content moved by `pixels`, positive to move it
    /// toward higher pixels, which shows earlier values.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] when the start overflows.
    pub fn panned(self, pixels: f64) -> Result<Self, GeometryError> {
        Self::new(
            self.start - pixels / self.pixels_per_unit,
            self.pixels_per_unit,
        )
    }
    /// The smallest step of 1, 2 or 5 times a power of ten, in domain units,
    /// whose marks lie at least `min_pixels` apart; `None` unless `min_pixels`
    /// is positive and finite.
    #[must_use]
    pub fn tick_step(self, min_pixels: f64) -> Option<f64> {
        if !(min_pixels > 0.0 && min_pixels.is_finite()) {
            return None;
        }
        let raw = min_pixels / self.pixels_per_unit;
        let base = 10f64.powf(raw.log10().floor());
        [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .map(|multiple| multiple * base)
            .find(|step| *step >= raw)
            .filter(|step| step.is_finite() && *step > 0.0)
    }
    /// The domain values of ruler marks inside the `extent_pixels` pixels from
    /// pixel zero, at [`Self::tick_step`]`(min_pixels)`: finite, strictly increasing
    /// and within the visible range. Each is computed from its index, so marks
    /// do not accumulate rounding error. At most 10,000 marks are yielded.
    /// Nothing is yielded for an invalid spacing or extent, and marks stop where
    /// `f64` can no longer tell one from the next, as it cannot for fine marks
    /// far from zero.
    pub fn ticks(self, extent_pixels: f64, min_pixels: f64) -> impl Iterator<Item = f64> {
        self.marks(extent_pixels, self.tick_step(min_pixels))
    }

    /// Smallest supplied domain step whose product with the scale is at least
    /// `min_pixels`. Order and duplicates do not matter. Returns `None` if
    /// no step fits, or if any step or the spacing is nonpositive or nonfinite.
    #[must_use]
    pub fn tick_step_from(self, min_pixels: f64, steps: &[f64]) -> Option<f64> {
        if !min_pixels.is_finite()
            || min_pixels <= 0.0
            || steps.iter().any(|s| !s.is_finite() || *s <= 0.0)
        {
            return None;
        }
        steps
            .iter()
            .copied()
            .filter(|s| s * self.pixels_per_unit >= min_pixels)
            .min_by(f64::total_cmp)
    }

    /// Visible multiples of [`Self::tick_step_from`] with the same inclusive
    /// endpoints, precision limits and count bound as [`Self::ticks`].
    /// Invalid inputs or no qualifying step give an empty iterator.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::AxisMapping;
    /// let axis = AxisMapping::new(-60.0, 0.5)?;
    /// assert_eq!(axis.ticks_from(90.0, 20.0, &[1.0, 15.0, 60.0]).collect::<Vec<_>>(),
    ///            [-60.0, 0.0, 60.0, 120.0]);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    pub fn ticks_from(
        self,
        extent_pixels: f64,
        min_pixels: f64,
        steps: &[f64],
    ) -> impl Iterator<Item = f64> + use<> {
        self.marks(extent_pixels, self.tick_step_from(min_pixels, steps))
    }

    fn marks(self, extent_pixels: f64, step: Option<f64>) -> impl Iterator<Item = f64> {
        let step = step.filter(|_| extent_pixels.is_finite() && extent_pixels >= 0.0);
        let (first, start, end, step) = match step {
            Some(step) => (
                (self.start / step).ceil(),
                self.start,
                self.value(extent_pixels),
                step,
            ),
            None => (f64::NAN, 0.0, 0.0, 1.0),
        };
        let mut previous = f64::NEG_INFINITY;
        (0..MAX_TICKS)
            .map(move |index| (first + index as f64) * step)
            .skip_while(move |value| value.is_finite() && *value < start)
            .take_while(move |value| {
                let next = value.is_finite() && *value > previous && *value <= end;
                previous = *value;
                next
            })
    }
}

#[cfg(test)]
mod tests;
