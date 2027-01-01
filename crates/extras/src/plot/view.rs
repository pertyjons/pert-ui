//! Shared presentation and interaction for fixed and reactive plots.
use super::{
    Kind, PlotAnnotation, PlotAxis, PlotAxisStyle, PlotData, PlotError, PlotLink, PlotMapping,
    PlotScale, PlotSeries, PlotSeriesId,
    inspection::{self, Summary},
};
use pert_ui::*;
use std::collections::{HashMap, HashSet};
mod actions;
pub use actions::PlotEvent;
mod input;
mod paint;

/// Source of a plot's horizontal limits. Pass a [PlotAxis] for local
/// navigation or a borrowed [PlotLink] to share navigation and cursor.
#[derive(Clone, Debug)]
pub enum PlotX {
    /// Each mount owns its own window and cursor.
    Local(PlotAxis),
    /// Use the runtime-local state of this link.
    Linked(PlotLink),
}
impl From<PlotAxis> for PlotX {
    fn from(x: PlotAxis) -> Self {
        Self::Local(x)
    }
}
impl From<&PlotLink> for PlotX {
    fn from(x: &PlotLink) -> Self {
        Self::Linked(x.clone())
    }
}
impl PlotX {
    fn limits(&self) -> PlotAxis {
        match self {
            Self::Local(x) => *x,
            Self::Linked(l) => l.limits(),
        }
    }
}

/// Fixed gutter, and the room of a legend or of y tick labels.
const GUTTER: f32 = 52.;
/// Room of x tick labels below the data.
const TICKS_BELOW: f32 = 27.;
/// Room of the cursor's readout.
const READOUT: f32 = 25.;

struct Drag {
    tracker: DragTracker,
    last: Point,
    origin: Point,
    legend: Option<PlotSeriesId>,
}

struct Axes {
    area: Rect,
    x: PlotMapping,
    y: PlotMapping,
}
impl Axes {
    fn pixel(&self, (x, y): (f64, f64)) -> Result<(f64, f64), GeometryError> {
        Ok((self.x.pixel(x)?, self.y.pixel(y)?))
    }
    /// Where a pixel of the mappings is in the plot. They count upward.
    fn local(&self, (x, y): (f64, f64)) -> Result<Point, GeometryError> {
        Point::new(
            self.area.x() + x as f32,
            self.area.y() + self.area.height() - y as f32,
        )
    }
    fn point(&self, x: f64, y: f64) -> Result<Point, GeometryError> {
        self.local(self.pixel((x, y))?)
    }
}

/// Interactive plot with independent y navigation and optional shared x.
/// Click to set the cursor, drag to pan, pinch or use primary-modifier
/// wheel to zoom. Arrows pan, plus/minus zoom, Home resets and Escape
/// ends a drag without rollback or clears an idle cursor. A new description
/// keeps compatible windows and visibility by series ID. A changed data
/// snapshot cancels pending gestures. Data and links belong to the UI thread.
///
/// Every side keeps a fixed gutter by default. A drag, wheel or pinch in the
/// left one moves the y axis alone and in the lower one the x axis alone. [`Self::fit_gutters`] gives the room of what
/// is not shown to the data. A plot smaller than its gutters draws nothing.
///
/// # Inspection
/// Name the plot with [`Element::with_label`](pert_ui::Element::with_label).
/// The plot does not draw the name, but a container such as `Tabs` can use it.
/// Without a label inspection reports no name.
///
/// The property `series` lists every series in drawing order, hidden ones too.
/// Each entry has these keys:
///
/// | Key | Series | Value |
/// |---|---|---|
/// | `label`, `visible` | all | the legend's text and whether it is shown |
/// | `kind` | all | `line`, `points`, `area`, `band`, `bars`, `horizontal` or `vertical` |
/// | `level` | `area`, `bars`, `horizontal`, `vertical` | baseline, or value of the reference line |
/// | `count` | all but reference lines | number of samples in the data |
/// | `runs` | all but reference lines | number of runs in the data |
/// | `samples` | all but reference lines | list of runs, each a list of samples |
///
/// A sample is `[x, low, high]` in a band, `[start, end, value]` among bars and
/// `[x, y]` otherwise, with the exact numbers supplied and whether or not it is
/// inside the visible window. A series of more than 64 samples reports at most
/// 64: the first, the last and the lowest and highest of each of 31 equal parts
/// between them, so a lone spike is present. A run without any of those is left
/// out, which `runs` reveals. Order and labels identify a series within one
/// inspection only.
///
/// ```
/// use pert_ui::{Runtime, prelude::*};
/// use pert_ui_extras::plot::{Plot,PlotAxis,PlotAnnotation,PlotSeries,PlotSeriesId};
/// let label = PlotAnnotation::at(2., 7.)?.label("Peak").value("7 V");
/// let line = PlotSeries::line(PlotSeriesId::new(), [(1., 2.), (2., 7.), (3., 5.)])?
///     .label("Voltage").annotate(label)?;
/// let chart = Plot::new(PlotAxis::linear(0., 4.)?, PlotAxis::linear(0., 10.)?, [line])?;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let _root = ui.mount_tree(chart.key("voltage").with_label("Voltage over time"))?;
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Plot {
    x_style: PlotAxisStyle,
    y_style: PlotAxisStyle,
    cache: std::cell::RefCell<Option<paint::Cache>>,
    source: Option<ReadSignal<PlotData>>,
    data: PlotData,
    /// What inspection says about `data`, scanned when first asked for.
    summary: std::cell::OnceCell<Vec<Summary>>,
    x: PlotX,
    limits: PlotAxis,
    horizontal: PlotAxis,
    vertical: PlotAxis,
    cursor: Option<f64>,
    annotations: Vec<PlotAnnotation>,
    permission: Permission,
    enabled: bool,
    focused: bool,
    drag: Option<Drag>,
    hover: Option<Point>,
    listener: Option<actions::Listener>,
    legend_focus: Option<PlotSeriesId>,
    show_legend: Option<bool>,
    show_readout: bool,
    fit_gutters: bool,
    hidden: HashSet<PlotSeriesId>,
    slots: HashMap<PlotSeriesId, usize>,
    next_slot: usize,
    refusal: Option<(PlotData, PlotError)>,
    reset: bool,
}
impl std::fmt::Debug for Plot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plot")
            .field("horizontal", &self.horizontal)
            .field("vertical", &self.vertical)
            .field("series", &self.data.series().len())
            .finish_non_exhaustive()
    }
}

/// What an update reads for the plot.
struct Followed {
    enabled: bool,
    /// A link's window and cursor.
    link: Option<(PlotAxis, Option<f64>)>,
    /// The data, where it is bound.
    data: Option<PlotData>,
}

fn validate(data: &PlotData, x: PlotAxis, y: PlotAxis) -> Result<(), PlotError> {
    if x.scale() == PlotScale::Linear && y.scale() == PlotScale::Linear {
        return Ok(());
    }
    // Each scale that is logarithmic refuses what lies at or below zero.
    let refused = |axis: PlotAxis, v: f64| axis.scale() == PlotScale::Log && v <= 0.;
    for s in data.series() {
        // Bars and all point-bearing layers have increasing x.
        let first = match &s.kind {
            Kind::Bars(_, bars) => bars.first().map(|bar| bar.0),
            Kind::Vertical(x) => Some(*x),
            _ => s.runs().first().map(|run| run[0].0),
        };
        let level = match s.kind {
            Kind::Vertical(_) => None,
            _ => s.level(),
        };
        let sample = if first.is_some_and(|v| refused(x, v)) || level.is_some_and(|v| refused(y, v))
        {
            Some(0)
        } else if y.scale() == PlotScale::Linear {
            // Nothing to refuse, and there can be many samples.
            None
        } else {
            let mut samples = s.runs().iter().flatten();
            samples.position(|&(_, v)| refused(y, v))
        };
        if let Some(sample) = sample {
            return Err(PlotError::LogDomain(s.id().clone(), sample));
        }
    }
    Ok(())
}
impl Plot {
    /// Creates a plot in series drawing order. Empty series are allowed.
    ///
    /// # Errors
    /// Rejects duplicate IDs and nonpositive values on log axes.
    pub fn new(
        x: impl Into<PlotX>,
        y: PlotAxis,
        series: impl IntoIterator<Item = PlotSeries>,
    ) -> Result<Self, PlotError> {
        let x = x.into();
        let data = PlotData::new(series)?;
        validate(&data, x.limits(), y)?;
        Ok(Self::build(x, y, data, None))
    }
    /// Observes an immutable snapshot. A refused log value reports
    /// [PlotError] through [ApplicationError] at update. The last compatible
    /// snapshot remains visible, initially empty. A valid replacement recovers.
    pub fn bound(x: impl Into<PlotX>, y: PlotAxis, data: ReadSignal<PlotData>) -> Self {
        Self::build(x.into(), y, PlotData([].into()), Some(data))
    }
    fn build(x: PlotX, y: PlotAxis, data: PlotData, source: Option<ReadSignal<PlotData>>) -> Self {
        Self {
            x_style: PlotAxisStyle::default(),
            y_style: PlotAxisStyle::default(),
            cache: std::cell::RefCell::new(None),
            horizontal: x.limits(),
            x,
            limits: y,
            vertical: y,
            data,
            summary: std::cell::OnceCell::new(),
            source,
            cursor: None,
            annotations: Vec::new(),
            permission: Permission::default(),
            enabled: true,
            focused: false,
            drag: None,
            hover: None,
            listener: None,
            legend_focus: None,
            show_legend: None,
            show_readout: true,
            fit_gutters: false,
            hidden: HashSet::new(),
            slots: HashMap::new(),
            next_slot: 0,
            refusal: None,
            reset: false,
        }
    }
    /// Adds a fixed domain label independent of all series. Coordinates
    /// outside the visible domain are hidden, including nonpositive log values.
    pub fn annotation(mut self, label: PlotAnnotation) -> Self {
        self.annotations.push(label);
        self
    }
    /// Restricts interaction by logical AND. Disabled plots still follow linked state.
    pub fn enabled(mut self, allowed: impl Into<Permission>) -> Self {
        self.permission = self.permission.and(allowed);
        self
    }
    /// Prevents focus and interaction.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Sets the lower axis presentation without changing linked domain values.
    pub fn x_style(mut self, style: PlotAxisStyle) -> Self {
        self.x_style = style;
        self
    }
    /// Sets the left axis presentation independently of the horizontal axis.
    pub fn y_style(mut self, style: PlotAxisStyle) -> Self {
        self.y_style = style;
        self
    }
    /// Reserves room at each side only for what the plot shows there. The
    /// default `false` keeps fixed gutters of 52 logical pixels, plus titles
    /// and [`PlotAxisStyle::extra_gutter`].
    ///
    /// With `true` the plot reserves, in logical pixels:
    ///
    /// - above, 52 for a legend;
    /// - to the left, 52 for y tick labels, 24 for a y title and the y style's
    ///   extra gutter;
    /// - below, 27 for x tick labels, 25 for the [readout](Self::readout), 24
    ///   for an x title and the x style's extra gutter;
    /// - to the right, nothing.
    ///
    /// Tick labels move inward to stay beside the data. The outermost two are
    /// kept before those between them, and all keep 6 pixels apart. Grid and
    /// cursor lines at the end of an axis are drawn just inside it.
    ///
    /// A side without a gutter has no area that moves one axis alone. The
    /// automatic legend takes its room when a second series arrives; set
    /// [`Self::legend`] to keep the data in place. Keep fixed gutters for
    /// stacked plots that should stay aligned while some hide their labels.
    ///
    /// With ticks, titles, legend and readout off, the data covers the whole
    /// plot: the x limits map to 0 and to its width, so an overlay needs no
    /// offset.
    ///
    /// ```
    /// use pert_ui::{Runtime, prelude::*};
    /// use pert_ui_extras::plot::{Plot, PlotAxis, PlotAxisStyle, PlotSeries, PlotSeriesId};
    /// let wave = PlotSeries::line(PlotSeriesId::new(), [(0., 0.), (0.5, 1.), (1., -1.)])?;
    /// let bare = || PlotAxisStyle::default().ticks(false).grid(false);
    /// let plot = Plot::new(PlotAxis::linear(0., 1.)?, PlotAxis::linear(-1., 1.)?, [wave])?
    ///     .x_style(bare())
    ///     .y_style(bare())
    ///     .legend(false)
    ///     .readout(false)
    ///     .fit_gutters(true);
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let _root = ui.mount_tree(plot.key("wave"))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fit_gutters(mut self, fit: bool) -> Self {
        self.fit_gutters = fit;
        self
    }
    /// Shows or hides the line of text below the data with the values at the
    /// cursor, shown by default. The cursor line, [`PlotEvent`]s and a linked
    /// cursor are unaffected. While shown, its room is reserved whether or not
    /// there is a cursor. Hiding it frees that room only with
    /// [`Self::fit_gutters`].
    pub fn readout(mut self, visible: bool) -> Self {
        self.show_readout = visible;
        self
    }
    fn axes(&self, size: Size) -> Result<Option<Axes>, GeometryError> {
        let [left, top, right, bottom] = if self.fit_gutters {
            let readout = if self.show_readout { READOUT } else { 0. };
            [
                self.y_style.fitted(GUTTER),
                if self.has_legend() { GUTTER } else { 0. },
                0.,
                self.x_style.fitted(TICKS_BELOW) + readout,
            ]
        } else {
            [self.y_style.margin(), GUTTER, GUTTER, self.x_style.margin()]
        };
        let area = Rect::new(
            left,
            top,
            (size.width() - left - right).max(0.),
            (size.height() - top - bottom).max(0.),
        )?;
        if area.is_empty() {
            return Ok(None);
        }
        Ok(Some(Axes {
            area,
            x: self.horizontal.map(area.width().into())?,
            y: self.vertical.map(area.height().into())?,
        }))
    }
    fn label(&self, s: &PlotSeries) -> String {
        if s.name.is_empty() {
            format!(
                "Series {}",
                self.slots.get(s.id()).copied().unwrap_or_default() + 1
            )
        } else {
            s.name.clone()
        }
    }
    /// The series that are not hidden, in drawing order.
    fn shown(&self) -> impl Iterator<Item = &PlotSeries> {
        let series = self.data.series().iter();
        series.filter(|s| !self.hidden.contains(s.id()))
    }
    /// What the plot follows, read in one go.
    fn follows(&self, cx: &mut UpdateContext) -> Result<Followed, RuntimeError> {
        let enabled = self.permission.read_paint(cx)?;
        let link = match &self.x {
            PlotX::Linked(link) => {
                let window = cx.read_paint(&link.window())?;
                Some((window, cx.read_paint(&link.cursor())?))
            }
            PlotX::Local(_) => None,
        };
        let source = self.source.as_ref();
        let data = source.map(|s| cx.read_paint(s)).transpose()?;
        Ok(Followed {
            enabled,
            link,
            data,
        })
    }
    fn end_input(&mut self, cx: &mut UpdateContext) {
        if self.drag.is_some() {
            cx.cancel_input();
        }
        self.drag = None;
        self.hover = None;
    }
    fn focused_entry(&self) -> Option<usize> {
        let id = self.legend_focus.as_ref()?;
        self.data.series().iter().position(|s| s.id() == id)
    }
    fn refresh_ids(&mut self) {
        let ids = self
            .data
            .series()
            .iter()
            .map(PlotSeries::id)
            .collect::<HashSet<_>>();
        if !self.has_legend()
            || self
                .legend_focus
                .as_ref()
                .is_some_and(|id| !ids.contains(id))
        {
            self.legend_focus = None;
        }
        self.hidden.retain(|id| ids.contains(id));
        self.slots.retain(|id, _| ids.contains(id));
        for s in self.data.series() {
            self.slots.entry(s.id().clone()).or_insert_with(|| {
                self.next_slot += 1;
                self.next_slot - 1
            });
        }
    }
}
impl Component for Plot {
    fn reconcile(&mut self, mut next: Self) -> Option<Invalidation> {
        if self.limits == next.limits {
            next.vertical = self.vertical;
        }
        if matches!((&self.x,&next.x),(PlotX::Local(a),PlotX::Local(b)) if a==b) {
            next.horizontal = self.horizontal;
            next.cursor = self.cursor;
        }
        if next.source.is_some() && validate(&self.data, next.x.limits(), next.limits).is_ok() {
            next.data = self.data.clone();
        }
        if self.limits == next.limits
            && self.x.limits() == next.x.limits()
            && matches!((&self.source,&next.source),(Some(a),Some(b)) if a.same_source(b))
        {
            next.refusal = self.refusal.take();
        }
        if next.data == self.data {
            next.summary = std::mem::take(&mut self.summary);
        }
        next.enabled = self.enabled;
        next.focused = self.focused;
        next.legend_focus = self.legend_focus.take();
        next.hidden = std::mem::take(&mut self.hidden);
        next.slots = std::mem::take(&mut self.slots);
        next.next_slot = self.next_slot;
        next.reset = self.reset || self.drag.is_some();
        next.drag = self.drag.take();
        next.refresh_ids();
        *self = next;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.focused = cx.focused();
        let Followed {
            enabled,
            link,
            data,
        } = match self.follows(cx) {
            Ok(followed) => followed,
            Err(error) => {
                // A drag does not go on with something that cannot be read.
                self.end_input(cx);
                return Err(error);
            }
        };
        self.enabled = enabled;
        let mut moved = false;
        if let Some((window, cursor)) = link {
            moved = window != self.horizontal;
            self.horizontal = window;
            self.cursor = cursor;
        }
        let next = data.filter(|data| data != &self.data);
        let refused =
            next.is_some() && self.refusal.as_ref().map(|(data, _)| data) == next.as_ref();
        let replaced = next.is_some() && !refused;
        if std::mem::take(&mut self.reset) || !enabled || moved || replaced {
            self.end_input(cx);
        }
        if refused {
            // Refused before. Its error is not repeated.
            return Ok(());
        }
        if let Some(next) = next {
            if let Err(e) = validate(&next, self.x.limits(), self.limits) {
                self.refusal = Some((next, e.clone()));
                return Err(ApplicationError::new(e).into());
            }
            self.data = next;
            self.summary.take();
            // It holds the replaced snapshot.
            self.cache.take();
            self.refresh_ids();
        }
        self.refusal = None;
        if self.slots.is_empty() && !self.data.series().is_empty() {
            self.refresh_ids();
        }
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let _font = cx.font(TextStyle::Body)?;
        let _size = cx.metric(TextStyle::Body.metric());
        self.cache.borrow_mut().take();
        Ok(Size::new(
            space.width().unwrap_or(480.),
            space.height().unwrap_or(280.),
        )?)
    }
    fn focusable(&self) -> bool {
        self.enabled
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.legend_focus = None;
        self.cancel_input(cx);
        Ok(())
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        if self.drag.take().is_some() {
            cx.release_pointer();
        }
        if self.hover.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn input_reset(&mut self) {
        self.drag = None;
        self.hover = None;
    }
    fn tab_navigation(
        &mut self,
        cx: &mut EventContext,
        direction: FocusDirection,
        _: KeyTransition,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled || !self.has_legend() || self.drag.is_some() || !cx.focused() {
            return Ok(InputOutcome::Ignored);
        }
        let series = self.data.series();
        let index = match (direction, self.focused_entry()) {
            (FocusDirection::Forward, None) if !series.is_empty() => Some(0),
            (FocusDirection::Forward, Some(i)) if i + 1 < series.len() => Some(i + 1),
            (FocusDirection::Forward, Some(_)) => {
                self.legend_focus = None;
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Ignored);
            }
            (FocusDirection::Backward, Some(i)) => i.checked_sub(1),
            _ => return Ok(InputOutcome::Ignored),
        };
        self.legend_focus = index.map(|i| series[i].id().clone());
        cx.invalidate(Invalidation::Paint);
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        self.key_event(cx, e, keys)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let result = self.pointer(cx, e);
        if result.is_err() {
            self.cancel_input(cx);
        }
        result
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.draw(p)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.validation.interactive = self.enabled;
        d.semantics = Some(Semantics::new(SemanticRole::Group).disabled(!self.enabled));
        for (name, axis) in [
            ("x", self.horizontal),
            ("y", self.vertical),
            ("x_limits", self.x.limits()),
            ("y_limits", self.limits),
        ] {
            let (lo, hi) = axis.bounds();
            d.properties.insert(
                name.into(),
                InspectValue::List(vec![
                    InspectValue::Number(lo),
                    InspectValue::Number(hi),
                    InspectValue::Text(format!("{:?}", axis.scale())),
                ]),
            );
        }
        if let Some(x) = self.cursor {
            d.properties
                .insert("cursor".into(), InspectValue::Number(x));
        }
        if let Some((_, e)) = &self.refusal {
            d.properties
                .insert("refusal".into(), InspectValue::Text(e.to_string()));
        }
        let summary = self
            .summary
            .get_or_init(|| inspection::summarize(&self.data));
        let series = self.data.series().iter().zip(summary).map(|(s, summary)| {
            let visible = !self.hidden.contains(s.id());
            let mut object = std::collections::BTreeMap::from([
                ("label".to_owned(), InspectValue::Text(self.label(s))),
                ("visible".to_owned(), InspectValue::Bool(visible)),
            ]);
            object.extend(summary.iter().cloned());
            InspectValue::Object(object)
        });
        d.properties
            .insert("series".into(), InspectValue::List(series.collect()));
        d
    }
}

#[cfg(test)]
mod tests;
