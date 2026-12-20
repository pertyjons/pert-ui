//! Mark-specific input. Each layer still has one identity and one set of
//! sample positions for navigation and captions.
use super::{PlotError, PlotSeries, PlotSeriesId};
use std::sync::Arc;
#[derive(Clone)]
pub(super) enum Kind {
    Line,
    Points,
    Area(f64),
    Band(Arc<[Vec<f64>]>),
    Bars(f64, Arc<[(f64, f64, f64)]>),
    Horizontal(f64),
    Vertical(f64),
}

impl PlotSeries {
    fn with_kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// Individual points. Shared readings require an exact x match.
    ///
    /// # Errors
    /// As [Self::line]. X must strictly increase.
    pub fn points(
        id: PlotSeriesId,
        points: impl IntoIterator<Item = (f64, f64)>,
    ) -> Result<Self, PlotError> {
        Ok(Self::line(id, points)?.with_kind(Kind::Points))
    }

    /// Fills each continuous run to a horizontal baseline. Values may
    /// cross the baseline. Use a separate line layer to add an outline.
    ///
    /// # Errors
    /// As [Self::line_runs]. Rejects nonfinite baselines.
    pub fn area(
        id: PlotSeriesId,
        baseline: f64,
        runs: impl IntoIterator<Item = impl IntoIterator<Item = (f64, f64)>>,
    ) -> Result<Self, PlotError> {
        if !baseline.is_finite() {
            return Err(PlotError::InvalidLevel(id));
        }
        Ok(Self::line_runs(id, runs)?.with_kind(Kind::Area(baseline)))
    }

    /// Fills ordered (x, low, high) runs independently. Equal edges are
    /// allowed. A single sample draws a vertical span.
    ///
    /// # Errors
    /// As [Self::line_runs]. Rejects nonfinite or reversed upper bounds.
    pub fn band(
        id: PlotSeriesId,
        runs: impl IntoIterator<Item = impl IntoIterator<Item = (f64, f64, f64)>>,
    ) -> Result<Self, PlotError> {
        let mut lower = Vec::new();
        let mut upper = Vec::new();
        let mut index = 0;
        for run in runs {
            let mut bottom = Vec::new();
            let mut top = Vec::new();
            for (x, low, high) in run {
                if !high.is_finite() {
                    return Err(PlotError::NonFinite(id, index));
                }
                if low > high {
                    return Err(PlotError::InvalidInterval(id, index));
                }
                bottom.push((x, low));
                top.push(high);
                index += 1;
            }
            lower.push(bottom);
            upper.push(top);
        }
        Ok(Self::line_runs(id, lower)?.with_kind(Kind::Band(upper.into())))
    }

    /// Ordered, nonoverlapping (left, right, value) bars filled from
    /// `baseline`. A cursor reads [left, right) in domain units. Navigation
    /// and sample labels use the arithmetic midpoint.
    ///
    /// # Errors
    /// Rejects nonfinite values, nonpositive widths, overlapping or
    /// unordered intervals and midpoints rounding to the excluded right endpoint.
    pub fn bars(
        id: PlotSeriesId,
        baseline: f64,
        bars: impl IntoIterator<Item = (f64, f64, f64)>,
    ) -> Result<Self, PlotError> {
        if !baseline.is_finite() {
            return Err(PlotError::InvalidLevel(id));
        }
        let mut values = Vec::new();
        let mut last = None;
        for (i, (a, b, v)) in bars.into_iter().enumerate() {
            if !a.is_finite() || !b.is_finite() || !v.is_finite() {
                return Err(PlotError::NonFinite(id, i));
            }
            if a >= b || last.is_some_and(|end| end > a) || a.midpoint(b) >= b {
                return Err(PlotError::InvalidInterval(id, i));
            }
            values.push((a, b, v));
            last = Some(b);
        }
        let result = Self::line(id, values.iter().map(|&(a, b, v)| (a.midpoint(b), v)))?;
        Ok(result.with_kind(Kind::Bars(baseline, values.into())))
    }

    /// Draws a constant y across the visible x extent.
    ///
    /// # Errors
    /// Rejects a nonfinite level. Log compatibility is checked by the plot.
    pub fn horizontal(id: PlotSeriesId, y: f64) -> Result<Self, PlotError> {
        if !y.is_finite() {
            return Err(PlotError::InvalidLevel(id));
        }
        Ok(Self::line(id, [])?.with_kind(Kind::Horizontal(y)))
    }
    /// Draws a constant x across the visible y extent.
    ///
    /// # Errors
    /// Rejects a nonfinite position. Log compatibility is checked by the plot.
    pub fn vertical(id: PlotSeriesId, x: f64) -> Result<Self, PlotError> {
        if !x.is_finite() {
            return Err(PlotError::InvalidLevel(id));
        }
        Ok(Self::line(id, [])?.with_kind(Kind::Vertical(x)))
    }
}
