//! Interactive plots and validated series. Enable the `plot` feature.
//!
//! Project once when records change. Keep the original [DataSource] for
//! selection and editing. A table can sort its own view independently.
//! The application supplies units and chooses which omissions break a line.
//!
//! ```
//! use pert_ui::{DataSource, Label, Runtime};
//! use pert_ui_extras::plot::{PlotData, PlotSeries, PlotSeriesId};
//!
//! struct Reading { id: u32, time: f64, value: f64 }
//! let rows = DataSource::new([
//!     Reading { id: 8, time: 0., value: 7. },
//!     Reading { id: 2, time: 2., value: 4. },
//! ]);
//! let list = rows.list_rows(|r| r.id.to_string(), |r| Label::new(r.value.to_string()));
//! let id = PlotSeriesId::new();
//! let line = PlotSeries::line_from(id, &rows, |r| (r.time, r.value))?;
//! let ui = Runtime::with_fonts(pert_ui::FontSource::none());
//! let data = ui.signal(PlotData::new([line])?);
//! assert_eq!(list.key(1).as_deref(), Some("2"));
//! assert_eq!(data.get()?.series()[0].runs()[0][1], (2., 4.));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Overlay different marks in drawing order. Intervals use domain units.
//! A bar covers its left endpoint and excludes the right endpoint.
//!
//! ```
//! use pert_ui_extras::plot::{Plot, PlotAxis, PlotSeries, PlotSeriesId};
//! let id = PlotSeriesId::new;
//! let frequency = PlotAxis::log(10., 10000.)?;
//! let level = PlotAxis::linear(-60., 6.)?;
//! let chart = Plot::new(frequency, level, [
//!     PlotSeries::band(id(), [[(10., -15., -5.), (100., -9., 0.)]])?,
//!     PlotSeries::area(id(), -60., [[(100., -10.), (1000., -3.)]])?,
//!     PlotSeries::bars(id(), -60., [(2000., 2500., -4.)])?,
//!     PlotSeries::points(id(), [(20., -10.), (300., -6.)])?,
//!     PlotSeries::horizontal(id(), -3.)?,
//!     PlotSeries::vertical(id(), 1000.)?,
//! ])?;
//! # Ok::<(),Box<dyn std::error::Error>>(())
//! ```
mod annotation;
mod axis;
mod inspection;
mod link;
mod marks;
mod style;
mod view;
pub use annotation::{PlotAnnotation, PlotPlacement};
use marks::Kind;
pub use style::{PlotAxisStyle, PlotMarker, PlotStyle};
pub use view::{Plot, PlotEvent, PlotX};
mod reduce;
pub use axis::{PlotAxis, PlotMapping, PlotScale};
pub use link::PlotLink;
use pert_ui::DataSource;
use std::{
    collections::HashSet,
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};

/// Process-local identity of one series. Clone across snapshot replacements
/// and reordering. Create a fresh ID when recreating a removed series.
/// Retain a clone in pending hits to keep the identity live.
/// Both [Self::new] and [Default] allocate a new identity.
#[derive(Clone, Debug, Default)]
#[must_use]
pub struct PlotSeriesId(Arc<()>);

impl PlotSeriesId {
    /// Allocates a unique identity, independent of labels and row positions.
    pub fn new() -> Self {
        Self::default()
    }
}
impl PartialEq for PlotSeriesId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for PlotSeriesId {}
impl Hash for PlotSeriesId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

/// Why plot data or navigation was refused. Positions are zero-based.
/// Keep the previous publication if a replacement fails validation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PlotError {
    /// Nonfinite reference or baseline value.
    #[error("nonfinite reference or baseline")]
    InvalidLevel(PlotSeriesId),
    /// A band is reversed or a bar has invalid bounds or overlaps its predecessor.
    #[error("invalid interval at sample {1}")]
    InvalidInterval(PlotSeriesId, usize),
    /// An annotation needs two finite coordinates.
    #[error("invalid annotation coordinates")]
    InvalidAnnotation,
    /// The annotation does not match an original point on this series.
    #[error("missing annotated point")]
    MissingPoint(PlotSeriesId),
    /// Nonpositive coordinate on a logarithmic axis at a flat sample index.
    #[error("invalid logarithmic coordinate at sample {1}")]
    LogDomain(PlotSeriesId, usize),
    /// Visible range has another scale or exceeds the shared x limits.
    #[error("incompatible plot window")]
    InvalidWindow,
    /// A shared cursor must be finite and within the full x limits.
    #[error("invalid plot cursor")]
    InvalidCursor,
    /// Either coordinate is infinite or NaN. Counts samples across all runs.
    #[error("non-finite coordinate at sample {1}")]
    NonFinite(PlotSeriesId, usize),
    /// X repeats or decreases, including across a gap. Counts samples across all runs.
    #[error("x must increase at sample {1}")]
    Unordered(PlotSeriesId, usize),
    /// An explicitly supplied run contains no samples. The position is a run index.
    #[error("empty plot run {1}")]
    EmptyRun(PlotSeriesId, usize),
    /// The same ID occurs twice in one snapshot.
    #[error("duplicate plot series at position {1}")]
    DuplicateSeries(PlotSeriesId, usize),
}

/// An immutable layer with coordinates in application units.
/// Each run is continuous. Never draw or interpolate between runs. Clones
/// share the numeric storage and carry the same series identity.
#[derive(Clone)]
#[must_use]
pub struct PlotSeries {
    kind: Kind,
    id: PlotSeriesId,
    name: String,
    style: PlotStyle,
    annotations: Vec<PlotAnnotation>,
    runs: Arc<[Vec<(f64, f64)>]>,
}

impl fmt::Debug for PlotSeries {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlotSeries")
            .field("runs", &self.runs.len())
            .finish_non_exhaustive()
    }
}

impl PlotSeries {
    /// Projects one continuous line in view order on the UI thread.
    /// Calls the mapper once per visited record up to the first error.
    /// Stores only numeric pairs, so records need no Clone implementation.
    /// An empty view yields an empty series. For multiple series call this
    /// with a different ID and projection for each, possibly on different views.
    ///
    /// # Errors
    /// As [Self::line]. A sample position is a position in this view.
    pub fn line_from<T>(
        id: PlotSeriesId,
        rows: &DataSource<T>,
        project: impl FnMut(&T) -> (f64, f64),
    ) -> Result<Self, PlotError> {
        Self::line(id, rows.iter().map(project))
    }

    /// Collects a continuous line in input order. Empty input yields no runs.
    ///
    /// # Errors
    /// Rejects nonfinite coordinates and duplicate or decreasing x.
    ///
    /// ```
    /// use pert_ui_extras::plot::{PlotSeries, PlotSeriesId};
    /// let line = PlotSeries::line(PlotSeriesId::new(), [(1., 3.), (2., 4.)])?;
    /// assert_eq!(line.runs()[0].len(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn line(
        id: PlotSeriesId,
        samples: impl IntoIterator<Item = (f64, f64)>,
    ) -> Result<Self, PlotError> {
        // An empty line has no runs. Explicit empty runs are invalid.
        let mut samples = samples.into_iter().peekable();
        let present = samples.peek().is_some();
        Self::line_runs(id, present.then_some(samples))
    }

    /// Collects disconnected segments. Empty input is valid. A single
    /// sample is an isolated point. No sorting or gap inference occurs.
    ///
    /// # Errors
    /// Rejects empty runs, nonfinite coordinates and x that fails to
    /// increase strictly, including between consecutive runs.
    ///
    /// ```
    /// use pert_ui_extras::plot::{PlotSeries, PlotSeriesId};
    /// let curve = PlotSeries::line_runs(PlotSeriesId::new(),
    ///     [vec![(0., 1.), (1., 2.)], vec![(3., 1.)]])?;
    /// assert_eq!(curve.runs().len(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn line_runs(
        id: PlotSeriesId,
        runs: impl IntoIterator<Item = impl IntoIterator<Item = (f64, f64)>>,
    ) -> Result<Self, PlotError> {
        let mut previous = None;
        let mut count = 0;
        let mut output = Vec::new();
        for run in runs {
            let mut values = Vec::new();
            for (x, y) in run {
                if !x.is_finite() || !y.is_finite() {
                    return Err(PlotError::NonFinite(id, count));
                }
                if previous.is_some_and(|last| x <= last) {
                    return Err(PlotError::Unordered(id, count));
                }
                previous = Some(x);
                count += 1;
                values.push((x, y));
            }
            if values.is_empty() {
                return Err(PlotError::EmptyRun(id, output.len()));
            }
            output.push(values);
        }
        Ok(Self {
            id,
            kind: Kind::Line,
            name: String::new(),
            style: PlotStyle::default(),
            annotations: Vec::new(),
            runs: output.into(),
        })
    }

    /// Replaces the mark appearance, including any previous shadow.
    pub fn style(mut self, style: PlotStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets the legend and readout label. Empty uses a numbered fallback.
    pub fn label(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Adds a permanent label to an exact sample in this snapshot. Attach it
    /// again when projecting a replacement, resolving the record by stable key.
    /// This keeps stale positions from labeling different records.
    /// Both band edges qualify. Bars use their midpoint and value. On a
    /// reference the other coordinate selects a location along the rule.
    ///
    /// # Errors
    /// Returns [PlotError::MissingPoint] unless both coordinates match.
    pub fn annotate(mut self, label: PlotAnnotation) -> Result<Self, PlotError> {
        let index = self.run_from(label.x);
        let matches = match &self.kind {
            Kind::Vertical(x) => label.x == *x,
            Kind::Horizontal(y) => label.y == *y,
            _ => self.runs.get(index).is_some_and(|r| {
                let i = r.partition_point(|s| s.0 < label.x);
                r.get(i).is_some_and(|&(x, y)| {
                    x == label.x && (y == label.y || self.upper(index, i) == Some(label.y))
                })
            }),
        };
        if !matches {
            return Err(PlotError::MissingPoint(self.id));
        }
        self.annotations.push(label);
        Ok(self)
    }

    /// Stable identity supplied at construction.
    pub fn id(&self) -> &PlotSeriesId {
        &self.id
    }

    /// Borrows the ordered, nonempty segments without copying any samples.
    /// Returns lower edges for bands, midpoint and value for bars and
    /// no samples for references. Points have one run without connections.
    pub fn runs(&self) -> &[Vec<(f64, f64)>] {
        &self.runs
    }

    /// The first run that reaches `x`, or how many runs there are. Runs are
    /// nonempty and ordered, also across the gaps between them.
    fn run_from(&self, x: f64) -> usize {
        self.runs.partition_point(|run| run[run.len() - 1].0 < x)
    }

    /// The x nearest to `from` on one side of it, of a sample or a vertical
    /// line.
    fn next_x(&self, from: f64, forward: bool) -> Option<f64> {
        if let Kind::Vertical(x) = self.kind {
            return Some(x).filter(|&x| if forward { x > from } else { x < from });
        }
        // Samples increase through a run and from one run to the next.
        if forward {
            let run = self
                .runs
                .partition_point(|run| run[run.len() - 1].0 <= from);
            let run = self.runs.get(run)?;
            Some(run[run.partition_point(|sample| sample.0 <= from)].0)
        } else {
            let runs = self.runs.partition_point(|run| run[0].0 < from);
            let run = &self.runs[runs.checked_sub(1)?];
            Some(run[run.partition_point(|sample| sample.0 < from) - 1].0)
        }
    }

    /// The runs that reach from `low` to `high`, each with its index.
    fn runs_in(&self, low: f64, high: f64) -> impl Iterator<Item = (usize, &Vec<(f64, f64)>)> {
        let runs = self.runs.iter().enumerate().skip(self.run_from(low));
        runs.take_while(move |(_, run)| run[0].0 <= high)
    }

    /// The run and place in it of each sample from `low` to `high`.
    fn within(&self, low: f64, high: f64) -> impl Iterator<Item = (usize, usize)> {
        self.runs_in(low, high).flat_map(move |(index, run)| {
            let start = run.partition_point(|sample| sample.0 < low);
            let end = run.partition_point(|sample| sample.0 <= high);
            (start..end).map(move |i| (index, i))
        })
    }

    /// The upper edge at a sample, which only a band has.
    fn upper(&self, run: usize, sample: usize) -> Option<f64> {
        match &self.kind {
            Kind::Band(upper) => Some(upper[run][sample]),
            _ => None,
        }
    }

    /// The baseline or the position a mark has besides its samples.
    fn level(&self) -> Option<f64> {
        match self.kind {
            Kind::Area(level)
            | Kind::Bars(level, _)
            | Kind::Horizontal(level)
            | Kind::Vertical(level) => Some(level),
            Kind::Line | Kind::Points | Kind::Band(_) => None,
        }
    }
}

/// An ordered snapshot of independently sampled series. Clones share
/// storage. Equality compares snapshot identity, so a new publication
/// invalidates old hit results even when numeric values are unchanged.
/// Keep the associated row keys with each publication and check identity
/// before resolving a sample position. No application records are retained.
#[must_use]
#[derive(Clone, Debug)]
pub struct PlotData(Arc<[PlotSeries]>);

impl PartialEq for PlotData {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for PlotData {}
impl PlotData {
    /// Collects series in drawing order with a new snapshot identity.
    /// An empty snapshot clears the plot.
    ///
    /// # Errors
    /// Returns [PlotError::DuplicateSeries] for a repeated series ID.
    pub fn new(series: impl IntoIterator<Item = PlotSeries>) -> Result<Self, PlotError> {
        let mut seen = HashSet::new();
        let mut output = Vec::new();
        for line in series {
            if !seen.insert(line.id.clone()) {
                return Err(PlotError::DuplicateSeries(line.id, output.len()));
            }
            output.push(line);
        }
        Ok(Self(output.into()))
    }

    /// Borrow the series in drawing order. Positions can change across publications.
    pub fn series(&self) -> &[PlotSeries] {
        &self.0
    }
}
