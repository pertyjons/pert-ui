//! A local interval edited as one value.
use pert_ui::*;
use std::cell::Cell;
use std::num::NonZeroU32;

/// A validated interval and its linear scale for [`RangeSlider`].
/// Both endpoints live in one UI signal so a write cannot expose half an edit.
/// Values are in application units. Continuous calculations use `f64` after
/// construction. Integer inputs and steps remain exact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderRange {
    min: f64,
    max: f64,
    start: f64,
    end: f64,
    step: Option<NonZeroU32>,
    gap: f64,
}
impl SliderRange {
    /// A continuous scale with zero minimum separation.
    ///
    /// # Errors
    /// Returns [`ParameterError::NonFinite`] for nonfinite input or span,
    /// [`ParameterError::InvalidRange`] for an empty or reversed scale
    /// or reversed selection, and [`ParameterError::OutOfRange`] outside the scale.
    pub fn continuous(min: f64, max: f64, start: f64, end: f64) -> Result<Self, ParameterError> {
        Self::checked(min, max, start, end, None)
    }

    /// An integer scale anchored at `min`, with zero minimum separation.
    ///
    /// # Errors
    /// Range errors as in [`Self::continuous`], [`ParameterError::InvalidStep`]
    /// if the step does not divide the span, or [`ParameterError::OffLattice`]
    /// for an endpoint between steps.
    pub fn stepped(
        min: i32,
        max: i32,
        start: i32,
        end: i32,
        step: NonZeroU32,
    ) -> Result<Self, ParameterError> {
        Self::checked(min.into(), max.into(), start.into(), end.into(), Some(step))
    }
    fn checked(
        min: f64,
        max: f64,
        start: f64,
        end: f64,
        step: Option<NonZeroU32>,
    ) -> Result<Self, ParameterError> {
        if !(max - min).is_finite() || !start.is_finite() || !end.is_finite() {
            return Err(ParameterError::NonFinite);
        }
        if max <= min || start > end {
            return Err(ParameterError::InvalidRange);
        }
        if start < min || end > max {
            return Err(ParameterError::OutOfRange);
        }
        if let Some(step) = step {
            let unit = f64::from(step.get());
            if (max - min) % unit != 0. {
                return Err(ParameterError::InvalidStep);
            }
            // Subtracting a large negative minimum can round a fractional
            // endpoint onto an integer step. Check integrality first.
            if [start, end]
                .into_iter()
                .any(|v| v.fract() != 0. || (v - min) % unit != 0.)
            {
                return Err(ParameterError::OffLattice);
            }
        }
        Ok(Self {
            min,
            max,
            start,
            end,
            step,
            gap: 0.,
        })
    }
    /// Returns a new selection on the same scale, preserving its step and
    /// minimum gap. Both values are in scale units and must fit exactly.
    /// No snapping, clamping or signal write occurs.
    ///
    /// # Errors
    /// Returns [`ParameterError::NonFinite`] for nonfinite endpoints,
    /// [`ParameterError::InvalidRange`] for reversed endpoints,
    /// [`ParameterError::OutOfRange`] outside the scale or below the minimum
    /// gap, and [`ParameterError::OffLattice`] between integer steps.
    ///
    /// ```
    /// use pert_ui::{ParameterError, Runtime};
    /// use pert_ui_extras::SliderRange;
    /// use std::num::NonZeroU32;
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let step = NonZeroU32::new(5).unwrap();
    /// let range = ui.signal(SliderRange::stepped(0, 100, 20, 60, step)?.with_minimum_gap(10.)?);
    /// range.set(range.get()?.with_endpoints(30., 70.)?)?;
    /// assert_eq!(range.get()?.with_endpoints(30., 35.), Err(ParameterError::OutOfRange));
    /// assert_eq!(range.get()?.end(), 70.);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_endpoints(self, start: f64, end: f64) -> Result<Self, ParameterError> {
        Self::checked(self.min, self.max, start, end, self.step)?.with_minimum_gap(self.gap)
    }

    /// Replaces the minimum separation in scale units.
    ///
    /// # Errors
    /// Returns [`ParameterError::NonFinite`] for nonfinite input,
    /// [`ParameterError::OutOfRange`] for a negative gap or one wider than
    /// the selection, or [`ParameterError::OffLattice`] between steps.
    pub fn with_minimum_gap(mut self, gap: f64) -> Result<Self, ParameterError> {
        if !gap.is_finite() {
            return Err(ParameterError::NonFinite);
        }
        if gap < 0. || gap > self.end - self.start {
            return Err(ParameterError::OutOfRange);
        }
        if self.step.is_some_and(|s| gap % f64::from(s.get()) != 0.) {
            return Err(ParameterError::OffLattice);
        }
        self.gap = gap;
        Ok(self)
    }
    /// Lower selected value in scale units.
    #[must_use]
    pub fn start(self) -> f64 {
        self.start
    }
    /// Upper selected value in scale units.
    #[must_use]
    pub fn end(self) -> f64 {
        self.end
    }
    fn span(self) -> f64 {
        self.max - self.min
    }
    fn readout(self) -> String {
        let compact = |v: f64| {
            if v == 0. {
                "0".to_owned()
            } else if self.step.is_some() {
                v.to_string()
            } else if (0.001..1e7).contains(&v.abs()) {
                format!("{v:.5}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            } else {
                format!("{v:.5e}")
            }
        };
        let (a, b) = (compact(self.start), compact(self.end));
        if a == b && self.start != self.end {
            format!("{} – {}", self.start, self.end)
        } else {
            format!("{a} – {b}")
        }
    }
    /// Moves a part by `delta`. A continuous scale rounds what moved to
    /// `decimals`, if any, and keeps the width of a moved band.
    fn shifted(self, part: Part, delta: f64, decimals: Option<usize>) -> Self {
        if delta == 0. {
            return self;
        }
        let delta = if let Some(step) = self.step {
            let unit = f64::from(step.get());
            (delta / unit).round() * unit
        } else {
            delta
        };
        let decimals = decimals.filter(|_| self.step.is_none());
        // A handle that reaches a limit is exactly there. Otherwise rounding must
        // not take it the other way from where it was.
        let near = self.span() * 1e-12;
        let place = |from: f64, first: f64, last: f64| {
            let target = from + delta;
            if target <= first + near {
                first
            } else if target >= last - near {
                last
            } else if delta > 0. {
                round(target, decimals).clamp(from, last)
            } else {
                round(target, decimals).clamp(first, from)
            }
        };
        let mut next = self;
        // The current selection is valid. Rounding the opposite endpoint
        // minus/plus the gap must never force a stationary handle backwards.
        match part {
            Part::Handle(Endpoint::Start) => {
                let last = (self.end - self.gap).max(self.start);
                next.start = place(self.start, self.min, last);
            }
            Part::Handle(Endpoint::End) => {
                let first = (self.start + self.gap).min(self.end);
                next.end = place(self.end, first, self.max);
            }
            Part::Band => {
                let (first, last) = (self.min - self.start, self.max - self.end);
                let start = place(self.start, self.start + first, self.start + last);
                let d = (start - self.start).clamp(first, last);
                // The decimals the ends had stay, and binary errors do not.
                let digits = decimals.map(|decimals| {
                    [self.start, self.end, self.min, self.max]
                        .map(fraction_digits)
                        .into_iter()
                        .fold(decimals, usize::max)
                });
                next.start = round(self.start + d, digits).max(self.min);
                next.end = round(self.end + d, digits).min(self.max);
            }
        }
        next.restore_gap(part);
        if next.start < self.min || next.end > self.max || next.end - next.start < self.gap {
            self
        } else {
            next
        }
    }
    /// Subtracting a decimal gap can land a single representable value inside
    /// the forbidden interval (e.g. 1.0 - 0.1). Moves an end of the `part` that
    /// moved out again by that value.
    fn restore_gap(&mut self, part: Part) {
        if self.end - self.start >= self.gap {
            return;
        }
        // The two ULPs can differ by orders of magnitude. For a band try either
        // endpoint, preserving the other and both scale limits.
        let lower = self.start.next_down();
        if part != Part::Handle(Endpoint::End) && lower >= self.min && self.end - lower >= self.gap
        {
            self.start = lower;
        } else if part != Part::Handle(Endpoint::Start) && self.end < self.max {
            self.end = self.end.next_up();
        }
    }
}

/// Most decimals a value is rounded to.
const MOST_DECIMALS: usize = 15;

/// `value` with this many decimals, or as it is for `None` and more than
/// [`MOST_DECIMALS`].
fn round(value: f64, decimals: Option<usize>) -> f64 {
    let Some(decimals) = decimals.filter(|decimals| *decimals <= MOST_DECIMALS) else {
        return value;
    };
    // Adding zero turns -0 into 0.
    format!("{value:.decimals$}")
        .parse::<f64>()
        .map_or(value, |rounded| rounded + 0.)
}

/// Digits after the decimal point in the shortest text of `value`.
fn fraction_digits(value: f64) -> usize {
    let text = value.to_string();
    text.split_once('.').map_or(0, |(_, digits)| digits.len())
}

/// The decimals that tell a drag's neighboring pixels apart, `size` being the
/// distance between their values.
fn pointer_decimals(size: f64) -> Option<usize> {
    let decimals = (-size.log10() - 1e-6).ceil().max(0.);
    (size > 0. && decimals <= MOST_DECIMALS as f64).then_some(decimals as usize)
}

/// The decimals of a step: a digit more than its first, and up to two more if
/// they write it exactly.
fn step_decimals(size: f64) -> Option<usize> {
    let decimals = pointer_decimals(size / 10.)?;
    (decimals..=(decimals + 2).min(MOST_DECIMALS))
        .find(|decimals| (round(size, Some(*decimals)) - size).abs() <= size * 1e-9)
        .or(Some(decimals))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Endpoint {
    Start,
    End,
}
impl Endpoint {
    fn other(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
        }
    }
}
/// What a person moves: a handle, or both with the range between them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Handle(Endpoint),
    Band,
}
impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Handle(Endpoint::Start) => "start",
            Self::Handle(Endpoint::End) => "end",
            Self::Band => "range",
        }
    }
}
#[derive(Clone, Copy)]
struct Drag {
    part: Part,
    x: f32,
    span: f32,
    preview: SliderRange,
    tip_at: Point,
    refresh_tip: bool,
}

/// What an update reads for the slider.
struct Followed {
    enabled: bool,
    editable: bool,
    value: SliderRange,
    /// The name, where it is bound.
    name: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct Track {
    left: f32,
    span: f32,
    diameter: f32,
}
impl Track {
    fn new(size: Size, icon: f32) -> Self {
        let diameter = icon.min(size.height()).min(size.width() * 0.5);
        Self {
            left: diameter * 0.5,
            span: size.width() - diameter,
            diameter,
        }
    }
    fn positions(&self, r: SliderRange) -> [f32; 2] {
        [r.start, r.end].map(|v| self.left + self.span * ((v - r.min) / r.span()) as f32)
    }
    fn pick(&self, r: SliderRange, x: f32) -> Part {
        let [a, b] = self.positions(r);
        let radius = self.diameter * 0.5;
        let mid = (a + b) * 0.5;
        if x > a + radius && x < b - radius {
            Part::Band
        } else if x < mid || (x == mid && r.start == r.max) {
            Part::Handle(Endpoint::Start)
        } else {
            Part::Handle(Endpoint::End)
        }
    }
}

type RangeChange = Box<dyn FnMut(&mut EventContext, SliderRange) -> Result<(), RuntimeError>>;
type RangeFormat = Box<dyn Fn(&SliderRange) -> String>;

/// A horizontal two-handle slider for one local [`SliderRange`] signal.
///
/// Drag a handle horizontally or drag the space between them to translate
/// the interval. Pressing outside selects the nearer handle without a jump.
/// When handles overlap, press to the left of their midpoint for the start
/// and to its right for the end. The midpoint selects the end unless
/// both handles are at the maximum. Shift-drag anywhere to move the band.
/// The press fixes the travel and initial values. Only release writes to
/// the signal. Re-describing the same binding retains its tooltip and drag.
/// Escape, capture loss, hiding, a new value or binding and
/// permission revocation discard the preview. Another button dismisses
/// only the readout for this gesture.
///
/// Tab focuses the pair. Space switches the active endpoint. Arrows move
/// it by one step or 1% of continuous travel. Hold Shift to move the band.
/// Home and End take the chosen part to its limits. Each key step commits
/// immediately, including repeats. Movement stops at the scale or minimum gap.
///
/// On a continuous scale a drag saves the decimals that tell one pixel from
/// the next, and a key those that write its step. A moved band keeps its
/// width. An endpoint that did not move keeps every digit it had.
///
/// By default the tooltip and semantic value abbreviate continuous values unless
/// rounding would merge the endpoints. Inspection properties retain both
/// exact endpoints and the active part.
///
/// ```
/// use pert_ui::{Element, Runtime};
/// use pert_ui_extras::{RangeSlider, SliderRange};
/// use std::num::NonZeroU32;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let price = ui.signal(SliderRange::stepped(0,100,20,60,NonZeroU32::MIN)?
///     .with_minimum_gap(5.)?);
/// let filter = RangeSlider::new(&ui, price.clone(), "Price")?;
/// ui.mount_tree(Element::new("price", filter))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// assert_eq!(price.get()?.start(),20.);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct RangeSlider {
    source: Signal<SliderRange>,
    name: TextSource,
    /// The name as last read.
    shown_name: String,
    permission: Permission,
    enabled: bool,
    editability: Permission,
    editable: bool,
    focused: bool,
    hovered: bool,
    track: Cell<Track>,
    revision: u64,
    value: Option<SliderRange>,
    active: Endpoint,
    drag: Option<Drag>,
    tip: DragTooltip,
    format: Option<RangeFormat>,
    on_change: Option<RangeChange>,
    /// The next update cancels a drag begun before: its binding was replaced
    /// or a description denied it.
    rebound: bool,
}
impl std::fmt::Debug for RangeSlider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeSlider")
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}
impl RangeSlider {
    /// Binds an interval on the mounting UI runtime. The name describes
    /// the pair: fixed text, a binding it follows or a string-table role. It
    /// is not drawn. The lower endpoint starts active. The owner and its
    /// tooltip must use this same runtime. An update or event context
    /// on that runtime can also create the slider.
    ///
    /// # Errors
    /// Returns [`LayoutError::BlankLabel`] for a fixed whitespace-only name. A
    /// bound one that reads blank keeps the last name and fails the update with
    /// the same error.
    /// A foreign binding reports [`RuntimeError::ForeignRuntime`] on update.
    pub fn new(
        ui: &impl StateOwner,
        source: impl Into<Signal<SliderRange>>,
        name: impl Into<TextSource>,
    ) -> Result<Self, LayoutError> {
        let name = name.into();
        let shown_name = name.initial_content().plain_text();
        if !name.is_bound() && shown_name.trim().is_empty() {
            return Err(LayoutError::BlankLabel);
        }
        Ok(Self {
            source: source.into(),
            name,
            shown_name,
            permission: Permission::allowed(),
            enabled: true,
            editability: Permission::allowed(),
            editable: true,
            focused: false,
            hovered: false,
            track: Cell::default(),
            revision: 0,
            value: None,
            active: Endpoint::Start,
            drag: None,
            tip: DragTooltip::new(ui),
            format: None,
            on_change: None,
            rebound: false,
        })
    }
    /// Replaces the compact default text for the drag tooltip and semantic
    /// value. The callback receives the whole interval, including the preview
    /// during a drag. Include any units in the returned single line. Use
    /// [`NumberFormat::display_text`] to reuse a numeric editor's format for
    /// each endpoint. A format change updates a visible tooltip in the
    /// settling flush without interrupting the drag. A tooltip that cannot
    /// prepare the text clears it, as for [`DragTooltip::show`].
    /// The signal and the exact `start` and `end` inspection properties do
    /// not depend on formatting.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    /// The UI thread may call this repeatedly during input, refresh and
    /// inspection. Keep it deterministic, bounded and free of side effects.
    ///
    /// ```
    /// use pert_ui::prelude::*;
    /// use pert_ui_extras::{RangeSlider, SliderRange};
    /// fn duration(r: &SliderRange) -> String {
    ///     format!("{:.1} – {:.1} s", r.start(), r.end())
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let time = ui.signal(SliderRange::continuous(0., 10., 1.25, 4.)?);
    /// let label = time.map(duration)?;
    /// assert_eq!(label.get()?, "1.2 – 4.0 s");
    /// let slider = RangeSlider::new(&ui, time.clone(), "Duration")?.format(duration);
    /// ui.mount_tree(Column::new([slider.key("time"), Label::new(label).key("saved")]).key("pair"))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(time.get()?.start(), 1.25);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn format(mut self, format: impl Fn(&SliderRange) -> String + 'static) -> Self {
        self.format = Some(Box::new(format));
        self
    }
    /// Reports each changed interval written by the user. By default there is
    /// no handler. A new handler replaces the previous one. A same-key
    /// description without a handler removes it.
    ///
    /// Runs [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input)
    /// on the UI thread after release or each key step, including repeats.
    /// Previews, cancellations, unchanged values and application writes are
    /// silent. The handler may replace the bound value. Errors propagate
    /// from the input call without rolling back or replaying the write.
    ///
    /// ```
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime, Viewport};
    /// use pert_ui_extras::{RangeSlider, SliderRange};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(240., 48., 1.)?)?;
    /// let range = ui.signal(SliderRange::continuous(0., 100., 20., 60.)?);
    /// let saved = ui.signal(None);
    /// let output = saved.clone();
    /// let slider = RangeSlider::new(&ui, range.clone(), "Price")?
    ///     .on_change(move |_, written| output.set(Some(written)));
    /// let id = ui.mount_tree(Element::new("price", slider))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    /// assert_eq!(saved.get()?, Some(range.get()?));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_change(
        mut self,
        handler: impl FnMut(&mut EventContext, SliderRange) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    fn readout(&self, value: SliderRange) -> String {
        self.format
            .as_ref()
            .map_or_else(|| value.readout(), |format| format(&value))
    }

    /// Restricts editing and focus. Repeated restrictions compose with AND.
    /// A replacement description supplies its own permission.
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.permission = self.permission.and(permission);
        self
    }
    /// Denies focus and interaction.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Shows the interval without letting the user change it. Equivalent to
    /// `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission; allowed by
    /// default. Repeated calls combine with AND, and a replacement description
    /// supplies its own permission.
    ///
    /// While editing is denied the slider is read-only: it stays a Tab stop,
    /// shows the interval without the accent, takes no hover, refuses every
    /// edit, leaves its keys to the enclosing commands and reports `read_only`
    /// rather than `disabled`. Revoking it cancels a drag without writing.
    /// Revoked [`Self::enabled`] still makes the slider unavailable. A binding
    /// from another runtime fails the update with
    /// [`RuntimeError::ForeignRuntime`].
    ///
    /// ```
    /// use pert_ui::{Element, KeyAction, KeyCode, Runtime};
    /// use pert_ui_extras::{RangeSlider, SliderRange};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let range = ui.signal(SliderRange::continuous(0., 100., 20., 60.)?);
    /// let slider = RangeSlider::new(&ui, &range, "Price")?.read_only();
    /// let id = ui.mount_tree(Element::new("price", slider))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    /// assert_eq!(range.get()?.start(), 20.);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.editability = self.editability.and(permission);
        self
    }
    fn interactive(&self) -> bool {
        self.enabled && self.editable
    }
    fn shown(&self) -> Option<SliderRange> {
        self.drag.map(|d| d.preview).or(self.value)
    }
    fn stop(&mut self, cx: &EventContext) {
        if self.drag.take().is_some() {
            self.tip.finish(cx);
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn commit(&mut self, cx: &mut EventContext, next: SliderRange) -> Result<(), RuntimeError> {
        if self.value != Some(next) {
            self.source.set(next)?;
            self.value = Some(next);
            self.revision = self.source.revision();
            if let Some(handler) = &mut self.on_change {
                handler(cx, next)?;
            }
        }
        Ok(())
    }
    fn current(&self) -> Result<bool, RuntimeError> {
        Ok(self.enabled
            && self.permission.get()?
            && self.editability.get()?
            && self.source.revision() == self.revision
            && !self.rebound)
    }
    /// What the slider follows, read in one go.
    fn follows(&self, cx: &mut UpdateContext) -> Result<Followed, RuntimeError> {
        let name = if self.name.is_bound() {
            Some(self.name.read_paint(cx)?.plain_text())
        } else {
            None
        };
        Ok(Followed {
            enabled: self.permission.read_paint(cx)?,
            editable: self.editability.read_paint(cx)?,
            value: cx.read_paint(&self.source.read_only())?,
            name,
        })
    }
    fn cancel_drag(&mut self, cx: &mut UpdateContext) {
        if self.drag.is_some() {
            self.input_reset();
            cx.cancel_input();
            cx.request_layout();
        }
    }
}
impl Component for RangeSlider {
    fn retain_initial_children(&self) -> bool {
        true
    }
    fn take_children(&mut self) -> Vec<Element> {
        vec![self.tip.panel()]
    }
    fn child_visible(&self, _: &str) -> bool {
        self.tip.is_visible()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "drag-tip").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        why: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        if why == SurfaceDismissal::Escape {
            self.stop(cx)
        } else {
            self.tip.dismiss(cx)
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let rebound = !self
            .source
            .read_only()
            .same_source(&next.source.read_only());
        let renamed = !self.name.same_as(&next.name);
        let refresh = self.tip.is_visible() && (self.format.is_some() || next.format.is_some());
        self.format = next.format;
        self.on_change = next.on_change;
        if refresh && let Some(drag) = &mut self.drag {
            drag.refresh_tip = true;
        }
        if !refresh
            && !rebound
            && !renamed
            && self.permission.same_as(&next.permission)
            && self.editability.same_as(&next.editability)
        {
            return None;
        }
        // A fixed denial ends a drag for good, even if another description
        // allows edits again before the next update.
        let denied = [&next.permission, &next.editability]
            .iter()
            .any(|permission| permission.fixed() == Some(false));
        self.rebound |= rebound || denied;
        self.source = next.source;
        if renamed {
            // A binding shows nothing before its first read, so the last name stays.
            if !next.shown_name.trim().is_empty() {
                self.shown_name = next.shown_name;
            }
            self.name = next.name;
        }
        self.permission = next.permission;
        self.editability = next.editability;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let followed = self.follows(cx);
        let revision = self.source.revision();
        // A drag does not go on with something that cannot be read.
        let goes_on = followed
            .as_ref()
            .is_ok_and(|next| next.enabled && next.editable && revision == self.revision);
        if std::mem::take(&mut self.rebound) || !goes_on {
            self.cancel_drag(cx);
        }
        let Followed {
            enabled,
            editable,
            value,
            name,
        } = followed?;
        // After the cancellation, which a refused name must not postpone.
        if let Some(name) = name {
            if name.trim().is_empty() {
                return Err(LayoutError::BlankLabel.into());
            }
            self.shown_name = name;
        }
        if let Some(drag) = &mut self.drag
            && std::mem::take(&mut drag.refresh_tip)
        {
            // DragTooltip publishes its label through a signal in the event phase.
            cx.notifier().request();
        }
        self.value = Some(value);
        self.revision = revision;
        self.enabled = enabled;
        self.editable = editable;
        self.focused = cx.focused();
        self.hovered = cx.hovered();
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(drag) = self.drag
            && self.tip.is_visible()
            && self.current()?
        {
            self.tip.show(cx, drag.tip_at, self.readout(drag.preview))?;
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let h = cx.metric(MetricRole::ControlHeight);
        let w = 3. * cx.metric(MetricRole::ControlWidth);
        Ok(Size::new(
            available.width().map_or(w, |limit| limit.min(w)),
            available.height().unwrap_or(h).min(h),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.track.set(Track::new(
            size,
            cx.measurement().metric(MetricRole::IconSize),
        ));
        self.tip.arrange(cx, 0, size)
    }
    fn focusable(&self) -> bool {
        self.enabled
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.stop(cx);
        Ok(())
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.stop(cx)
    }
    fn input_reset(&mut self) {
        self.drag = None;
        self.tip.reset();
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(value) = self.value else {
            return Ok(InputOutcome::Ignored);
        };
        if !self.current()? {
            self.stop(cx);
            return Ok(InputOutcome::Ignored);
        }
        let Some(p) = cx.to_local(e.position()) else {
            self.stop(cx);
            return Ok(InputOutcome::Ignored);
        };
        match (e.kind(), self.drag) {
            (PointerKind::Press(PointerButton::Primary), None) => {
                let t = self.track.get();
                if t.span == 0. || t.diameter == 0. {
                    return Ok(InputOutcome::Ignored);
                }
                let part = if cx.modifiers().shift {
                    Part::Band
                } else {
                    t.pick(value, p.x())
                };
                cx.capture_pointer()?;
                cx.request_focus();
                if let Part::Handle(endpoint) = part {
                    self.active = endpoint;
                }
                self.drag = Some(Drag {
                    part,
                    x: p.x(),
                    span: t.span,
                    preview: value,
                    tip_at: p,
                    refresh_tip: false,
                });
                cx.invalidate(Invalidation::Paint);
            }
            (PointerKind::Move | PointerKind::Release(PointerButton::Primary), Some(mut drag)) => {
                let pixel = value.span() / f64::from(drag.span);
                let delta = (f64::from(p.x()) - f64::from(drag.x)) * pixel;
                let shown = pixel / f64::from(cx.view_scale());
                let next = value.shifted(drag.part, delta, pointer_decimals(shown));
                if matches!(e.kind(), PointerKind::Release(_)) {
                    self.stop(cx);
                    self.commit(cx, next)?;
                } else if !e.is_refresh()
                    && (self.tip.is_visible() || next != drag.preview || p.x() != drag.x)
                {
                    self.tip.show(cx, p, self.readout(next))?;
                    if next != drag.preview {
                        cx.invalidate(Invalidation::Paint);
                    }
                    drag.refresh_tip = false;
                    drag.tip_at = p;
                    drag.preview = next;
                    self.drag = Some(drag);
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let key = keys.control_key(e);
        let mods = keys.chord_modifiers(e);
        if mods.control || mods.super_key || mods.alt || !e.transition.is_down() {
            return Ok(InputOutcome::Ignored);
        }
        if self.drag.is_some() {
            if key == KeyCode::Escape {
                self.stop(cx);
                return Ok(InputOutcome::Handled);
            }
            return Ok(InputOutcome::Ignored);
        }
        let Some(value) = self.value else {
            return Ok(InputOutcome::Ignored);
        };
        if !self.current()? {
            return Ok(InputOutcome::Ignored);
        }
        if key == KeyCode::Space {
            if e.transition == KeyTransition::Pressed {
                self.active = self.active.other();
                cx.invalidate(Invalidation::Paint);
            }
            return Ok(InputOutcome::Handled);
        }
        let step = value
            .step
            .map_or(value.span() / 100., |s| f64::from(s.get()));
        let delta = match key {
            KeyCode::ArrowLeft | KeyCode::ArrowDown => -step,
            KeyCode::ArrowRight | KeyCode::ArrowUp => step,
            KeyCode::Home => -value.span(),
            KeyCode::End => value.span(),
            _ => return Ok(InputOutcome::Ignored),
        };
        let part = if mods.shift {
            Part::Band
        } else {
            Part::Handle(self.active)
        };
        self.commit(cx, value.shifted(part, delta, step_decimals(step)))?;
        Ok(InputOutcome::Handled)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some(value) = self.shown() else {
            return Ok(());
        };
        let size = p.size();
        let t = self.track.get();
        if t.diameter <= 0. {
            return Ok(());
        }
        let [a, b] = t.positions(value);
        let y = size.height() / 2.;
        let breadth = t.diameter * 0.65;
        // Visible also in a theme without borders.
        let h = (2. * p.metric(MetricRole::BorderWidth))
            .max(1.)
            .min(breadth);
        let shape = Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?);
        if self.interactive() && (self.hovered || self.drag.is_some()) {
            p.fill_shape(
                Rect::new(0., y - t.left, size.width(), t.diameter)?,
                shape,
                p.color(ColorRole::SurfaceHover),
            )?;
        }
        let (ink, mark) = if !self.enabled {
            (ColorRole::Muted, ColorRole::OnPrimary)
        } else if self.editable {
            (ColorRole::Primary, ColorRole::OnPrimary)
        } else {
            // A read-only interval keeps the text's contrast without the accent.
            (ColorRole::OnSurface, ColorRole::Surface)
        };
        let ink = p.color(ink);
        let track_rect = Rect::new(t.left, y - h / 2., t.span, h)?;
        p.with_part(PaintPart::Track, |p| {
            p.fill_shape(track_rect, shape, p.color(ColorRole::Outline))
        })?;
        if b > a {
            let fill_rect = Rect::new(a, y - h / 2., b - a, h)?;
            p.with_part(PaintPart::Fill, |p| p.fill_shape(fill_rect, shape, ink))?;
        }
        for endpoint in [self.active.other(), self.active] {
            let x = match endpoint {
                Endpoint::Start => a,
                Endpoint::End => b,
            };
            // The picking radius and travel stay fixed as focus changes.
            let r = t.diameter / 2.;
            let thumb = (r - crate::focus_clearance(p)).max(r * 0.5);
            let thumb_rect = Rect::new(x - thumb, y - breadth / 2., 2. * thumb, breadth)?;
            p.with_part(PaintPart::Handle, |p| p.fill_shape(thumb_rect, shape, ink))?;
            if self.focused
                && (endpoint == self.active || self.drag.is_some_and(|d| d.part == Part::Band))
            {
                p.fill_ellipse(Rect::new(x - r / 2., y - r / 2., r, r)?, p.color(mark))?;
            }
        }
        if self.focused {
            p.focus_ring(Rect::from_size(size), shape)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.validation.interactive = self.interactive();
        let read_only = self.enabled && !self.editable;
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.enabled));
        d.properties
            .insert("read_only".into(), InspectValue::Bool(read_only));
        if let Some(value) = self.shown() {
            let part = self
                .drag
                .map_or(Part::Handle(self.active), |drag| drag.part);
            let part = part.name();
            d.properties
                .insert("start".into(), InspectValue::Number(value.start));
            d.properties
                .insert("end".into(), InspectValue::Number(value.end));
            d.properties
                .insert("active".into(), InspectValue::Text(part.into()));
            d.semantics = Some(
                Semantics::new(SemanticRole::Slider)
                    .name(self.shown_name.clone())
                    .disabled(!self.enabled)
                    .read_only(read_only)
                    .value(SemanticValue::Text(self.readout(value))),
            );
        }
        d
    }
}

#[cfg(test)]
mod tests;
