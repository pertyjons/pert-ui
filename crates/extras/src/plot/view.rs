//! Shared presentation and interaction for fixed and reactive plots.
use super::{
    Kind, PlotAnnotation, PlotAxis, PlotAxisStyle, PlotData, PlotError, PlotLink, PlotMapping,
    PlotScale, PlotSeries, PlotSeriesId,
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
    fn point(&self, x: f64, y: f64) -> Result<Point, GeometryError> {
        Point::new(
            self.area.x() + self.x.pixel(x)? as f32,
            self.area.y() + self.area.height() - self.y.pixel(y)? as f32,
        )
    }
}

/// Interactive plot with independent y navigation and optional shared x.
/// Click to set the cursor, drag to pan, pinch or use primary-modifier
/// wheel to zoom. Arrows pan, plus/minus zoom, Home resets and Escape
/// ends a drag without rollback or clears an idle cursor. A new description
/// keeps compatible windows and visibility by series ID. A changed data
/// snapshot cancels pending gestures. Data and links belong to the UI thread.
///
/// ```
/// use pert_ui::{Runtime, prelude::*};
/// use pert_ui_extras::plot::{Plot,PlotAxis,PlotAnnotation,PlotSeries,PlotSeriesId};
/// let label = PlotAnnotation::at(2., 7.)?.label("Peak").value("7 V");
/// let line = PlotSeries::line(PlotSeriesId::new(), [(1., 2.), (2., 7.), (3., 5.)])?
///     .label("Voltage").annotate(label)?;
/// let chart = Plot::new(PlotAxis::linear(0., 4.)?, PlotAxis::linear(0., 10.)?, [line])?;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let _root = ui.mount_tree(chart.key("voltage"))?;
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Plot {
    x_style: PlotAxisStyle,
    y_style: PlotAxisStyle,
    cache: std::cell::RefCell<Option<paint::Cache>>,
    source: Option<ReadSignal<PlotData>>,
    data: PlotData,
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

fn validate(data: &PlotData, x: PlotAxis, y: PlotAxis) -> Result<(), PlotError> {
    if x.scale() == PlotScale::Linear && y.scale() == PlotScale::Linear {
        return Ok(());
    }
    for s in data.series() {
        let invalid = match &s.kind {
            Kind::Bars(_, bars)
                if x.scale() == PlotScale::Log && bars.first().is_some_and(|b| b.0 <= 0.) =>
            {
                true
            }
            Kind::Area(v) | Kind::Horizontal(v) | Kind::Bars(v, _) => {
                y.scale() == PlotScale::Log && *v <= 0.
            }
            Kind::Vertical(v) => x.scale() == PlotScale::Log && *v <= 0.,
            _ => false,
        };
        if invalid {
            return Err(PlotError::LogDomain(s.id().clone(), 0));
        }
        // All point-bearing layers have strictly increasing x across runs.
        if x.scale() == PlotScale::Log && s.runs().first().is_some_and(|run| run[0].0 <= 0.) {
            return Err(PlotError::LogDomain(s.id().clone(), 0));
        }
        if y.scale() == PlotScale::Log
            && let Some(i) = s.runs().iter().flatten().position(|&(_, b)| b <= 0.)
        {
            return Err(PlotError::LogDomain(s.id().clone(), i));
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
    fn axes(&self, size: Size) -> Result<Option<Axes>, GeometryError> {
        let left = self.y_style.margin();
        let area = Rect::new(
            left,
            52.,
            (size.width() - left - 52.).max(0.),
            (size.height() - 52. - self.x_style.margin()).max(0.),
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
        next.enabled = self.enabled;
        next.focused = self.focused;
        next.legend_focus = self.legend_focus.take();
        next.hidden = std::mem::take(&mut self.hidden);
        next.slots = std::mem::take(&mut self.slots);
        next.next_slot = self.next_slot;
        next.reset = self.reset || self.drag.is_some();
        next.refresh_ids();
        *self = next;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.enabled = self.permission.read_paint(cx)?;
        self.focused = cx.focused();
        let mut changed = false;
        if let PlotX::Linked(link) = &self.x {
            let x = cx.read_paint(&link.window())?;
            self.cursor = cx.read_paint(&link.cursor())?;
            changed = x != self.horizontal;
            self.horizontal = x;
        }
        let next = self
            .source
            .as_ref()
            .map(|s| cx.read_paint(s))
            .transpose()?
            .filter(|data| data != &self.data);
        if let (Some((rejected, _)), Some(candidate)) = (&self.refusal, &next)
            && rejected == candidate
        {
            if self.reset || changed || !self.enabled {
                self.reset = false;
                self.input_reset();
                cx.cancel_input();
            }
            return Ok(());
        }
        if self.reset || !self.enabled || changed || next.is_some() {
            if self.reset || self.drag.is_some() {
                cx.cancel_input();
            }
            self.input_reset();
            self.reset = false;
        }
        if let Some(next) = next {
            if let Err(e) = validate(&next, self.x.limits(), self.limits) {
                self.refusal = Some((next, e.clone()));
                return Err(ApplicationError::new(e).into());
            }
            self.data = next;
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
        let current = self
            .legend_focus
            .as_ref()
            .and_then(|id| series.iter().position(|s| s.id() == id));
        let index = match (direction, current) {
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
        d.semantics = Some(
            Semantics::new(SemanticRole::Group)
                .name("Interactive plot")
                .disabled(!self.enabled),
        );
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
        d.properties.insert(
            "series".into(),
            InspectValue::List(
                self.data
                    .series()
                    .iter()
                    .map(|s| {
                        InspectValue::Object(
                            [
                                ("label".into(), InspectValue::Text(self.label(s))),
                                (
                                    "visible".into(),
                                    InspectValue::Bool(!self.hidden.contains(s.id())),
                                ),
                            ]
                            .into(),
                        )
                    })
                    .collect(),
            ),
        );
        d
    }
}
