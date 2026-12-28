//! One-dimensional mapping shared by the records chart and the dense line probe.
//! Keep domain endpoints so a resize only changes the mapping to logical pixels.
use pert_ui::{AxisMapping, GeometryError};

#[derive(Clone, Copy, Debug, PartialEq)]
/// Coordinate spacing along an axis.
pub enum PlotScale {
    /// Equal differences have equal pixel lengths.
    Linear,
    /// Equal positive ratios have equal pixel lengths (base ten).
    Log,
}

impl PlotScale {
    // Relative coordinates keep narrow windows at large origins distinguishable.
    fn delta(self, origin: f64, value: f64) -> f64 {
        match self {
            Self::Linear => value - origin,
            Self::Log => {
                let ratio = (value - origin) / origin;
                if ratio.abs() < 0.5 {
                    ratio.ln_1p() / std::f64::consts::LN_10
                } else {
                    (value.ln() - origin.ln()) / std::f64::consts::LN_10
                }
            }
        }
    }

    fn offset(self, origin: f64, distance: f64) -> f64 {
        match self {
            Self::Linear => origin + distance,
            Self::Log => {
                let exponent = distance * std::f64::consts::LN_10;
                if exponent.abs() < 0.5 {
                    exponent.exp_m1().mul_add(origin, origin)
                } else {
                    (origin.ln() + exponent).exp()
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Finite increasing domain interval, used as full limits or a visible window.
#[must_use]
pub struct PlotAxis {
    scale: PlotScale,
    low: f64,
    high: f64,
}

impl PlotAxis {
    /// Constructs a linear range.
    ///
    /// # Errors
    /// As in [Self::new].
    pub fn linear(low: f64, high: f64) -> Result<Self, GeometryError> {
        Self::new(PlotScale::Linear, low, high)
    }
    /// Constructs a base-ten range.
    ///
    /// # Errors
    /// As in [Self::new].
    pub fn log(low: f64, high: f64) -> Result<Self, GeometryError> {
        Self::new(PlotScale::Log, low, high)
    }
    /// Returns both inclusive endpoints in domain units.
    #[must_use]
    pub fn bounds(self) -> (f64, f64) {
        (self.low, self.high)
    }
    /// Returns the spacing used by this interval.
    #[must_use]
    pub fn scale(self) -> PlotScale {
        self.scale
    }
    pub(super) fn contains(self, v: f64) -> bool {
        v >= self.low && v <= self.high
    }
    /// Validates finite increasing limits, positive for log axes.
    ///
    /// # Errors
    /// Rejects invalid endpoints and unrepresentable or collapsed spans.
    pub fn new(scale: PlotScale, low: f64, high: f64) -> Result<Self, GeometryError> {
        if !low.is_finite() || !high.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if scale == PlotScale::Log && low <= 0. {
            return Err(GeometryError::NonPositiveScale);
        }
        if high < low {
            return Err(GeometryError::InvertedBounds);
        }
        let span = scale.delta(low, high);
        if !span.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if span <= 0. {
            return Err(GeometryError::Empty);
        }
        Ok(Self { scale, low, high })
    }

    /// Maps this window onto a positive length in logical pixels.
    ///
    /// # Errors
    /// Rejects a nonfinite extent or a nonpositive or non-normal pixel scale.
    pub fn map(self, extent: f64) -> Result<PlotMapping, GeometryError> {
        if !extent.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if extent <= 0. {
            return Err(GeometryError::Empty);
        }
        let span = self.scale.delta(self.low, self.high);
        let pixels = AxisMapping::new(0., extent / span)?;
        Ok(PlotMapping {
            window: self,
            extent,
            pixels,
        })
    }
}

#[derive(Clone, Copy, Debug)]
/// Relative f64 coordinates for a single sized [PlotAxis]. Pixel zero
/// corresponds to the lower endpoint. Reflect y at the bottom when drawing.
#[must_use]
pub struct PlotMapping {
    window: PlotAxis,
    extent: f64,
    pixels: AxisMapping,
}

impl PlotMapping {
    /// The values `reach` pixels outside each end.
    pub(super) fn reached(self, reach: f64) -> Result<(f64, f64), GeometryError> {
        Ok((self.value(-reach)?, self.value(self.extent + reach)?))
    }
    pub(super) fn is_log(self) -> bool {
        self.window.scale == PlotScale::Log
    }
    /// Logical length supplied to [PlotAxis::map].
    #[must_use]
    pub fn extent(self) -> f64 {
        self.extent
    }

    // Positive pan advances through the data. Work relative to the visible
    // start, so a distant lower limit cannot swallow a small displacement.
    /// Zoom by a positive factor around a logical pixel (bounded to the
    /// viewport), then pan in the new logical pixels. Positive pan advances
    /// toward higher values. Stops at full limits and retains the window if
    /// zoom would collapse it. Remap the result after resizing.
    ///
    /// # Errors
    /// Rejects incompatible or non-enclosing limits, nonfinite arguments,
    /// nonpositive zoom and unrepresentable resulting geometry.
    pub fn navigate(
        self,
        limits: PlotAxis,
        pan: f64,
        factor: f64,
        anchor: f64,
    ) -> Result<PlotAxis, GeometryError> {
        let PlotAxis { scale, low, high } = self.window;
        if scale != limits.scale || low < limits.low || high > limits.high {
            return Err(GeometryError::InvertedBounds);
        }
        if !pan.is_finite() || !anchor.is_finite() || !factor.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if factor <= 0. {
            return Err(GeometryError::NonPositiveScale);
        }
        if pan == 0. && factor == 1. {
            return Ok(self.window);
        }
        let span = scale.delta(low, high) / factor;
        if span >= scale.delta(limits.low, limits.high) {
            return Ok(limits);
        }
        let pixels = self.pixels.pixels_per_unit() * factor;
        if !pixels.is_normal() || span == 0. {
            return Ok(self.window);
        }
        let offset = self
            .pixels
            .zoomed_at(pixels, anchor.clamp(0., self.extent))?
            .panned(-pan)?
            .start();
        let (a, b) = if offset <= scale.delta(low, limits.low) {
            (limits.low, scale.offset(limits.low, span))
        } else if offset + span >= scale.delta(low, limits.high) {
            (scale.offset(limits.high, -span), limits.high)
        } else {
            (scale.offset(low, offset), scale.offset(low, offset + span))
        };
        if !a.is_finite() || !b.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        let (a, b) = (a.max(limits.low), b.min(limits.high));
        if a >= b {
            return Ok(self.window);
        }
        let window = PlotAxis::new(scale, a, b)?;
        let _validated = window.map(self.extent)?;
        Ok(window)
    }

    /// Domain value mapped to pixel zero.
    #[must_use]
    pub fn start(self) -> f64 {
        self.window.low
    }

    /// Maps a value in domain units to logical pixels, extrapolating offscreen.
    ///
    /// # Errors
    /// Rejects nonpositive log values and nonfinite inputs or results.
    pub fn pixel(self, value: f64) -> Result<f64, GeometryError> {
        if self.window.scale == PlotScale::Log && value <= 0. {
            return Err(GeometryError::NonPositiveScale);
        }
        if value == self.window.high {
            return Ok(self.extent);
        }
        let x = self
            .pixels
            .pixel(self.window.scale.delta(self.start(), value));
        if x.is_finite() {
            Ok(x)
        } else {
            Err(GeometryError::NonFinite)
        }
    }

    /// Inverse of [Self::pixel], extrapolating beyond both ends.
    ///
    /// # Errors
    /// Rejects nonfinite inputs or results and log underflow to zero.
    pub fn value(self, pixel: f64) -> Result<f64, GeometryError> {
        if pixel == self.extent {
            return Ok(self.window.high);
        }
        let x = self
            .window
            .scale
            .offset(self.start(), self.pixels.value(pixel));
        if !x.is_finite() || (self.window.scale == PlotScale::Log && x <= 0.) {
            return Err(GeometryError::NonFinite);
        }
        Ok(x)
    }

    /// Returns increasing in-window tick values at least approximately
    /// `gap` logical pixels apart. Uses 1/2/5 steps, falling back to
    /// linear ticks for a narrow log window. At most 10,000 ticks.
    ///
    /// # Errors
    /// Rejects nonpositive or nonfinite spacing or unrepresentable geometry.
    pub fn ticks(self, gap: f64) -> Result<Vec<f64>, GeometryError> {
        if !gap.is_finite() || gap <= 0. {
            return Err(GeometryError::NonPositiveScale);
        }
        let PlotAxis { scale, low, high } = self.window;
        let mut ticks = Vec::new();
        let mut next = 0.;
        let mut accept = |value: f64| -> Result<(), GeometryError> {
            if value >= low && value <= high {
                let x = self.pixel(value)?;
                if x >= next && ticks.last().is_none_or(|last| value > *last) {
                    ticks.push(value);
                    next = x + gap;
                }
            }
            Ok(())
        };
        if scale == PlotScale::Linear || scale.delta(low, high) < 0.5 {
            let axis = AxisMapping::new(low, self.extent / (high - low))?;
            for value in axis.ticks(self.extent, gap) {
                accept(value)?;
            }
        } else {
            // At most the finite f64 decades. Favor powers when minor ticks
            // would displace the following decade.
            let minors = self.pixels.pixels_per_unit() * 2f64.log10() >= gap;
            for exponent in low.log10().floor() as i32..=high.log10().ceil() as i32 {
                // Match decimal input at a closed decade boundary.
                let power = format!("1e{exponent}")
                    .parse::<f64>()
                    .map_err(|_| GeometryError::NonFinite)?;
                accept(power)?;
                if minors {
                    accept(2. * power)?;
                    accept(5. * power)?;
                }
            }
        }
        if ticks.is_empty() {
            ticks.push(self.value(self.extent / 2.)?);
        }
        Ok(ticks)
    }
}

#[cfg(test)]
mod tests;
