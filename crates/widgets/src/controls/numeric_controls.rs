//! Numeric parameter controls with shared edit sessions and readouts.
use crate::shared::adopt::{SameSource, adopt, adopt_source};
use crate::shared::support::leaf;
use crate::*;
use crate::{
    shared::{
        access::{Access, Mode},
        caption::fit_painted_line,
        chrome::{control_shape, focus_ring, mark_role, mark_thickness, text_role},
        control_binding::{parameter_now, read_parameter, set_parameter},
        hover::set_hovered,
        keys::{ValueKey, opens_text, plain_or_shift, value_key},
        support::{centered, invalidation, rect},
    },
    text::text_fields::{InlineField, text_key_outcome, text_pointer},
};
use std::cell::Cell;

/// A visual presentation for a [`DragControl`]. Implementations are local to
/// the UI thread. Keep configuration immutable and compare all visual inputs
/// in `PartialEq`. A changed face repaints, and a change to size or travel
/// also requests layout. Neither interrupts an edit. Dimensions and travel use the
/// active density preset and face configuration only. Built-in metric
/// overrides do not affect them. Use [`Painter::metric`] for details that
/// follow the application's individual theme overrides.
pub trait DragFace: PartialEq + 'static {
    /// Preferred width in logical pixels. By default this is also the height.
    fn side(&self, density: Density) -> Length;
    /// Return a preferred height in logical pixels to fill the rectangle left
    /// after the readout. The default `None` fits the largest square there,
    /// centered horizontally and aligned to the top. Either dimension may
    /// collapse to zero, in which case the face is neither hit nor painted.
    fn rectangular_height(&self, _density: Density) -> Option<Length> {
        None
    }
    /// Places a visible readout above the face instead of below it.
    /// Defaults to false. The readout never starts a pointer edit.
    fn readout_above(&self) -> bool {
        false
    }
    /// Vertical distance in logical pixels for full travel. Values below one
    /// use one pixel. Up increases the value.
    fn travel(&self, density: Density) -> Length;
    /// Whether a second primary click restores the default using
    /// [`ClickCounter`]. Off by default. A drag clears the click sequence.
    fn reset_on_double_click(&self) -> bool {
        false
    }
    /// Draw within the supplied bounds. The control adds the focus ring,
    /// readout and error border. Use the painter's theme and propagate errors.
    ///
    /// # Errors
    /// Return any geometry or drawing error encountered while painting.
    fn paint(&self, painter: &mut Painter, state: DragFaceState) -> Result<(), DrawError>;
}

/// Presentation snapshot for [`DragFace::paint`], valid for the current frame.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct DragFaceState {
    /// Allocated nonempty face in component-local logical pixels.
    pub bounds: Rect,
    /// Density used during arrangement.
    pub density: Density,
    /// Position in 0..=1 of the value shown, which is snapped or rounded and
    /// not always where the pointer is.
    pub position: f32,
    /// Read-only position of a distinct effective reading. Absent when
    /// unavailable, coincident with the editable position, outside the
    /// domain or between integer steps. Use [`Parameter::snapshot`] for
    /// the original value. Never use this position as an edit target.
    pub effective_position: Option<NormalizedValue>,
    /// Normalized default position, or zero before a specification is available.
    pub default_position: f32,
    /// Theme role for the current edit and availability state.
    pub accent: ColorRole,
    /// Whether user editing is currently allowed, including parameter authority.
    pub editable: bool,
    /// Whether an editable pointer drag is active, even outside the face.
    /// True from successful capture until release or cancellation.
    pub dragging: bool,
    /// Whether the editable face is under the pointer.
    pub hovered: bool,
}

// Linear controls have no relative face.
#[derive(PartialEq)]
enum Linear {}
impl DragFace for Linear {
    fn side(&self, _: Density) -> Length {
        match *self {}
    }
    fn travel(&self, _: Density) -> Length {
        match *self {}
    }
    fn paint(&self, _: &mut Painter, _: DragFaceState) -> Result<(), DrawError> {
        match *self {}
    }
}

/// Supported numeric parameter values for [`DragControl`]. Sealed to
/// `f32` (continuous) and `i64` (whole lattice steps).
pub trait DragValue: numeric::Numeric {}
impl DragValue for f32 {}
impl DragValue for i64 {}

/// What the numeric controls need from a value family. Private, which seals
/// [`DragValue`].
mod numeric {
    use crate::shared::{
        control_binding::rounded,
        keys::{VALUE_FINE_STEP, VALUE_STEP},
        number_format::{unsigned_zero, whole},
    };
    use crate::*;
    use std::fmt::Display;

    pub trait Numeric: ParameterValue + Copy + Default + PartialOrd + Display + 'static {
        /// Whether Shift moves in finer parts; nothing is finer than one step
        /// of a lattice.
        const FINE: bool;
        /// The inclusive bounds of the specification.
        fn bounds(spec: &ParameterSpec<Self>) -> (Self, Self);
        /// The default presentation of a value.
        fn number(value: Self, places: u8) -> String;
        /// Parses typed text, without checking the domain.
        fn parse(text: &str) -> Result<Self, NumberInputError>;
        /// Whether a parsed value may be proposed at all.
        fn finite(value: Self) -> bool;
        /// The value as an inspection property; exact for integers.
        fn inspect(value: Self) -> InspectValue;
        /// The value as a semantic number.
        fn semantic(value: Self) -> f64;
        /// The value for a semantic number; `None` for one outside the range or
        /// between whole numbers, or with more decimals than the parameter keeps
        /// unless it is its `base` already.
        fn from_semantic(spec: &ParameterSpec<Self>, number: f64, base: Self) -> Option<Self>;
        /// The decimals the specification asks for.
        fn decimals(spec: &ParameterSpec<Self>) -> Option<u8>;
        /// The value a typed number is saved as.
        fn typed(spec: &ParameterSpec<Self>, value: Self) -> Self;
        /// The value a pointer sets at `position`, when it can tell positions
        /// `resolution` apart.
        fn at(spec: &ParameterSpec<Self>, position: NormalizedValue, resolution: f32) -> Self;
        /// The value one key or wheel step reaches from `value`: forward or
        /// back, a page or a single step, Shift-fine or not.
        fn step(
            spec: &ParameterSpec<Self>,
            value: Self,
            forward: bool,
            page: bool,
            fine: bool,
        ) -> Result<Self, ParameterError>;
    }

    impl Numeric for f32 {
        const FINE: bool = true;
        fn bounds(spec: &ParameterSpec<Self>) -> (Self, Self) {
            (spec.minimum(), spec.maximum())
        }
        fn number(value: Self, places: u8) -> String {
            // A value rounded to zero has no negative sign, including canonical -0.
            unsigned_zero(format!("{:.*}", usize::from(places), Self::semantic(value)))
        }
        fn parse(text: &str) -> Result<Self, NumberInputError> {
            text.trim()
                .replace(',', ".")
                .parse::<f32>()
                .map_err(|_| NumberInputError::InvalidNumber)
        }
        fn finite(value: Self) -> bool {
            value.is_finite()
        }
        fn inspect(value: Self) -> InspectValue {
            InspectValue::Number(Self::semantic(value))
        }
        fn semantic(value: Self) -> f64 {
            InspectValue::decimal(value)
        }
        fn from_semantic(spec: &ParameterSpec<Self>, number: f64, base: Self) -> Option<Self> {
            rounded(spec, number, base)
        }
        fn decimals(spec: &ParameterSpec<Self>) -> Option<u8> {
            spec.decimals()
        }
        fn typed(spec: &ParameterSpec<Self>, value: Self) -> Self {
            spec.round(value)
        }
        fn at(spec: &ParameterSpec<Self>, position: NormalizedValue, resolution: f32) -> Self {
            spec.value_at(position, resolution)
        }
        fn step(
            spec: &ParameterSpec<Self>,
            value: Self,
            forward: bool,
            page: bool,
            fine: bool,
        ) -> Result<Self, ParameterError> {
            let step = if fine { VALUE_FINE_STEP } else { VALUE_STEP };
            let size = if page { step * 10.0 } else { step };
            spec.offset(value, if forward { size } else { -size })
        }
    }

    impl Numeric for i64 {
        const FINE: bool = false;
        fn bounds(spec: &ParameterSpec<Self>) -> (Self, Self) {
            (spec.minimum(), spec.maximum())
        }
        fn number(value: Self, _: u8) -> String {
            value.to_string()
        }
        fn parse(text: &str) -> Result<Self, NumberInputError> {
            text.trim()
                .parse::<i64>()
                .map_err(|_| NumberInputError::InvalidNumber)
        }
        fn finite(_: Self) -> bool {
            true
        }
        fn inspect(value: Self) -> InspectValue {
            // Text keeps every i64 exact; a number would round above 2^53.
            InspectValue::Text(value.to_string())
        }
        #[allow(
            clippy::cast_precision_loss,
            reason = "semantic values are f64 by contract"
        )]
        fn semantic(value: Self) -> f64 {
            value as f64
        }
        fn from_semantic(_: &ParameterSpec<Self>, number: f64, _: Self) -> Option<Self> {
            whole(number)
        }
        fn decimals(_: &ParameterSpec<Self>) -> Option<u8> {
            None
        }
        fn typed(_: &ParameterSpec<Self>, value: Self) -> Self {
            value
        }
        fn at(spec: &ParameterSpec<Self>, position: NormalizedValue, _: f32) -> Self {
            spec.denormalize(position)
        }
        fn step(
            spec: &ParameterSpec<Self>,
            value: Self,
            forward: bool,
            page: bool,
            _: bool,
        ) -> Result<Self, ParameterError> {
            let count = if page {
                i64::try_from(spec.intervals() / 10)
                    .unwrap_or(i64::MAX)
                    .max(1)
            } else {
                1
            };
            spec.offset(value, if forward { count } else { -count })
        }
    }
}
struct Drag {
    position: Point,
    /// Whether the drag has changed the value since the press.
    changed: bool,
}
struct NumericControl<T: DragValue = f32, F: DragFace = Linear> {
    field: InlineField<T>,
    parameter: Parameter<T>,
    spec: Option<ParameterSpec<T>>,
    value: T,
    effective_position: Option<NormalizedValue>,
    /// The value's position in normalized travel. A drag adds its movements
    /// here before the value is rounded or snapped, so that small ones add up.
    normalized: f32,
    /// Unavailable until the parameter's specification is read.
    access: Access,
    focused: bool,
    hovered: bool,
    orientation: Orientation,
    face: Option<F>,
    density: Cell<Density>,
    value_style: TextStyle,
    /// Primary presses, for double-click reset.
    clicks: crate::ClickCounter,
    show_value: bool,
    /// The decimals to show; `None` follows the parameter, and shows two if it
    /// has none.
    decimals: Option<u8>,
    control: Cell<Option<Rect>>,
    readout: Cell<Option<Rect>>,
    reserved_columns: Cell<usize>,
    fixed_cell_slot: Cell<Option<f32>>,
    extent: Cell<f32>,
    inset: Cell<f32>,
    edit: Option<EditSession<T>>,
    drag: Option<Drag>,
    key: Option<KeyCode>,
    cancel_pending: bool,
    error: Option<String>,
    outcome: Option<EditOutcome<T>>,
}
impl<T: DragValue, F: DragFace> NumericControl<T, F> {
    fn new(parameter: Parameter<T>, inline: bool, face: Option<F>) -> Self {
        Self {
            field: InlineField::new(inline),
            parameter,
            spec: None,
            // The parameter's value replaces this in the first update.
            value: T::default(),
            effective_position: None,
            normalized: 0.0,
            access: Access::default(),
            focused: false,
            hovered: false,
            orientation: Orientation::Horizontal,
            density: Cell::new(Density::Standard),
            value_style: if inline {
                TextStyle::Monospace
            } else if face.is_some() {
                TextStyle::MonospaceMicro
            } else {
                TextStyle::MonospaceCaption
            },
            face,
            clicks: crate::ClickCounter::new(),
            show_value: false,
            decimals: None,
            control: Cell::new(None),
            readout: Cell::new(None),
            reserved_columns: Cell::new(0),
            fixed_cell_slot: Cell::new(None),
            extent: Cell::new(0.0),
            inset: Cell::new(0.0),
            edit: None,
            drag: None,
            key: None,
            cancel_pending: false,
            error: None,
            outcome: None,
        }
    }
    fn inline_hint(&self) -> String {
        self.field.hint(&"0".repeat(self.columns()))
    }
    fn begin_text(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if self.edit.is_none()
            && self.begin(cx)?
            && let Err(error) = self
                .field
                .begin_text(cx, self.value, self.edit_text(self.value))
        {
            self.edit = None;
            return Err(error);
        }
        Ok(())
    }
    fn typed_begin(&mut self, cx: &mut EventContext, typed: &str) -> Result<(), RuntimeError> {
        if !self.field.at_rest()
            || !self.editable()
            || self.busy()
            || !self.field.accepts_typed_start(typed, true)
            || !self.field.validate_typed_text(cx, typed)?
        {
            return Ok(());
        }
        if self.begin(cx)? {
            let text = self.edit_text(self.value);
            let begun = self.field.begin_typed_text(cx, self.value, text, typed);
            if !matches!(begun, Ok(true)) {
                self.edit = None;
            }
            begun?;
        }
        Ok(())
    }
    fn step_text(&mut self, cx: &mut EventContext, up: bool) -> Result<(), RuntimeError> {
        if !self.field.can_step_text() {
            return Ok(());
        }
        let parsed = self.field.parse(T::parse);
        if let (Ok(value), Some(spec)) = (parsed, &self.spec)
            && spec.validate(&value).is_ok()
        {
            let value = T::step(spec, value, up, false, cx.modifiers().shift)?;
            self.field.replace_value(cx, value, self.edit_text(value))?;
            self.field.error = None;
        }
        Ok(())
    }
    /// The typed number, checked against the specification and rounded to its
    /// decimals. Text nobody changed stands for the exact value it was made of.
    fn typed(&self) -> Result<T, NumberInputError> {
        let value = self.field.parse(T::parse)?;
        if !T::finite(value) {
            return Err(NumberInputError::NonFinite);
        }
        match &self.spec {
            Some(spec) if spec.validate(&value).is_ok() => {
                Ok(self.field.payload().unwrap_or(T::typed(spec, value)))
            }
            _ => Err(NumberInputError::OutOfRange),
        }
    }
    fn commit_text(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let value = match self.typed() {
            Ok(value) => value,
            Err(error) => {
                self.field.error = Some(error.into());
                cx.invalidate(Invalidation::Paint);
                return Ok(());
            }
        };
        self.field.prepare_display(cx, value, self.number(value))?;
        if let Some(edit) = &self.edit {
            let result = edit.update(value);
            if self.result(result)?.is_some() {
                self.value = value;
                self.finish(cx)?;
            }
        }
        self.field.stop_text();
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    fn scrub_value(&mut self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        // Without movement, Shift alone would round the value anew.
        if let Some(delta) = self.field.drag_delta(point).filter(|delta| *delta != 0.0) {
            if self.edit.is_none() && !self.begin(cx)? {
                return Ok(());
            }
            let fine = if cx.modifiers().shift { 0.1 } else { 1.0 };
            let pixel = fine / 160.0;
            self.move_by(cx, delta, pixel)?;
        }
        Ok(())
    }
    /// The value as the control shows it.
    fn number(&self, value: T) -> String {
        T::number(value, self.decimals.or(self.saved_decimals()).unwrap_or(2))
    }
    /// The value as text mode opens with it: the decimals the parameter keeps,
    /// or every digit.
    fn edit_text(&self, value: T) -> String {
        self.saved_decimals()
            .map_or_else(|| value.to_string(), |decimals| T::number(value, decimals))
    }
    fn saved_decimals(&self) -> Option<u8> {
        self.spec.as_ref().and_then(T::decimals)
    }
    fn columns(&self) -> usize {
        self.spec.as_ref().map_or(1, |spec| {
            let (minimum, maximum) = T::bounds(spec);
            self.number(minimum).len().max(self.number(maximum).len())
        })
    }
    /// The position the control paints and reports: that of the value it has
    /// reached, not of the pointer that moves it.
    fn position(&self) -> f32 {
        self.spec
            .as_ref()
            .and_then(|spec| spec.normalize(&self.value).ok())
            .map_or(self.normalized, NormalizedValue::get)
    }
    /// Inspection keeps the fixed-decimal value padded to the wider endpoint.
    fn value_text(&self, padded: bool) -> String {
        if let Some(format) = &self.field.format {
            return format.display_with_unit(self.value, &self.field.unit);
        }
        let width = if padded { self.columns() } else { 0 };
        let mut text = format!("{:>width$}", self.number(self.value));
        if !self.field.unit.is_empty() {
            text.push(' ');
            text.push_str(&self.field.unit);
        }
        text
    }
    fn value_size(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        if !self.show_value {
            return Ok(Size::ZERO);
        }
        if let Some(format) = &self.field.format {
            return Ok(cx.text(&format.hint, None, self.value_style)?.size());
        }
        // The role may resolve to a proportional font. Reserve each column
        // for the widest character that a fixed-decimal value can contain.
        // Single-character layouts are shared across controls, even when they
        // have different ranges, precisions or units.
        let space = cx.text(" ", None, self.value_style)?.blank_advance();
        let mut fixed_cells = true;
        let mut advance = 0.0_f32;
        let mut overhang = 0.0_f32;
        let mut height = 0.0_f32;
        for ch in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "-"] {
            let glyph = cx.text(ch, None, self.value_style)?;
            let width = glyph.advance_width();
            fixed_cells &= space == Some(width);
            advance = advance.max(width);
            overhang = overhang.max(glyph.size().width() - width);
            height = height.max(glyph.size().height());
        }
        let mut width = advance * self.columns() as f32 + overhang;
        if !self.field.unit.is_empty() {
            let suffix = cx
                .text(&format!(" {}", self.field.unit), None, self.value_style)?
                .size();
            width += suffix.width();
            height = height.max(suffix.height());
        }
        self.fixed_cell_slot.set(fixed_cells.then_some(width));
        Ok(Size::new(width, height)?)
    }
    /// Whether the track runs from bottom to top.
    fn is_vertical(&self) -> bool {
        !self.field.inline() && self.orientation == Orientation::Vertical
    }
    /// Whether the readout stands beside a horizontal track, rather than above
    /// or below the control.
    fn is_level(&self) -> bool {
        self.face.is_none() && !self.is_vertical()
    }
    /// The areas of the control and its readout. The readout gets its natural
    /// size and the control what is left.
    fn areas(&self, cx: &MeasureContext<'_>, size: Size) -> Result<(Rect, Rect), RuntimeError> {
        let value = self.value_size(cx)?;
        let (w, h) = (size.width(), size.height());
        let (value_w, value_h) = (value.width().min(w), value.height().min(h));
        let gap = cx.metric(MetricRole::IconGap);
        let taken = |extent: f32| if self.show_value { extent + gap } else { 0.0 };
        if self.is_level() {
            let left = (w - taken(value.width())).max(0.0);
            let x = (left + gap).min(w);
            return Ok((
                rect(0.0, 0.0, left, h)?,
                rect(x, centered(h, value_h), (w - x).min(value.width()), value_h)?,
            ));
        }
        let left = (h - taken(value.height())).max(0.0);
        // A square face is centered in what is left.
        let square = self
            .face
            .as_ref()
            .is_some_and(|face| face.rectangular_height(cx.density()).is_none());
        let (width, height) = if square {
            (left.min(w), left.min(w))
        } else {
            (w, left)
        };
        let (top, y) = if self.face.as_ref().is_some_and(F::readout_above) {
            (h - left, 0.0)
        } else {
            (0.0, (left + gap).min(h))
        };
        Ok((
            rect((w - width) / 2.0, top, width, height)?,
            rect((w - value_w) / 2.0, y, value_w, (h - y).min(value.height()))?,
        ))
    }
    fn paint_value(&self, p: &mut Painter) -> Result<(), DrawError> {
        if let Some(rect) = self.readout.get() {
            // Keep the shaped digits on the same raster phase when the font
            // has invisible, digit-width spaces and the full slot fits.
            let fixed = self.field.format.is_none()
                && self
                    .fixed_cell_slot
                    .get()
                    .is_some_and(|width| rect.width() >= width);
            let text = fit_painted_line(
                p,
                &RichText::from(self.value_text(fixed)),
                rect.width(),
                self.value_style,
            )?;
            let x = if fixed {
                rect.x()
            } else {
                rect.x() + (rect.width() - text.size().width()).max(0.0)
            };
            let color = p.color(text_role(self.mode()));
            p.with_clip(rect, |p| text.paint(p, Point::new(x, rect.y())?, color))?;
        }
        Ok(())
    }
    fn mode(&self) -> Mode {
        if self.spec.is_some() {
            self.access.mode()
        } else {
            Mode::Unavailable
        }
    }
    fn editable(&self) -> bool {
        self.mode().is_editable()
    }
    fn result<R>(&mut self, result: Result<R, RuntimeError>) -> Result<Option<R>, RuntimeError> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error @ RuntimeError::Binding(_)) => {
                self.error = Some(error.to_string());
                if let Some(edit) = &self.edit {
                    self.outcome = edit.outcome()?;
                    if self.outcome.is_some() {
                        self.error = None;
                    }
                }
                self.end_gesture();
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    /// Begins an edit, unless the parameter takes none now. A parameter that
    /// stopped taking edits since the last update, such as one whose delivery
    /// failed, leaves the control as that update will show it, without an edit
    /// that is refused.
    fn begin(&mut self, cx: &mut EventContext) -> Result<bool, RuntimeError> {
        let (snapshot, spec, binding) = parameter_now(&self.parameter)?;
        self.access.bind(binding);
        self.spec = Some(spec);
        if !self.editable() {
            return Ok(false);
        }
        self.value = *snapshot.preview_or_base();
        if let Some(spec) = &self.spec {
            self.normalized = spec.normalize(&self.value)?.get();
        }
        self.error = None;
        self.outcome = None;
        self.edit = self.result(self.parameter.begin_edit(cx, snapshot.revision))?;
        cx.invalidate(Invalidation::Paint);
        Ok(self.edit.is_some())
    }
    /// One complete edit to `number`, from what the parameter is now.
    fn set_number(
        &mut self,
        cx: &mut EventContext,
        number: f64,
    ) -> Result<SetNumberOutcome, RuntimeError> {
        if self.busy() || self.field.editing() || !self.editable() {
            return Ok(SetNumberOutcome::Unavailable);
        }
        let candidate = |spec: &ParameterSpec<T>, base| T::from_semantic(spec, number, base);
        let (outcome, ended) = set_parameter(&self.parameter, cx, candidate)?;
        if outcome == SetNumberOutcome::Set && ended.is_some() {
            self.error = None;
            self.outcome = ended;
            cx.invalidate(Invalidation::Paint);
        }
        Ok(outcome)
    }
    /// Whether a wheel step changes the current value, before any edit
    /// begins.
    fn wheel_changes(&self, forward: bool, fine: bool) -> Result<bool, RuntimeError> {
        let snapshot = self.parameter.snapshot().get()?;
        let spec = self.parameter.spec()?;
        let value = *snapshot.preview_or_base();
        Ok(T::step(&spec, value, forward, false, fine)? != value)
    }
    /// Previews the value one key or wheel step reaches from the current one.
    fn preview_step(
        &mut self,
        cx: &mut EventContext,
        forward: bool,
        page: bool,
        fine: bool,
    ) -> Result<(), RuntimeError> {
        if let Some(spec) = &self.spec {
            let value = T::step(spec, self.value, forward, page, fine)?;
            self.preview_value(cx, value)?;
        }
        Ok(())
    }
    /// Moves the edit by a pointer's distance in pixels, each `pixel` of the
    /// travel. Movements too small to reach another value add up, and the host
    /// sees no repeated preview of the value it has. Rounding never takes the
    /// value the other way, as it could from a value with more decimals than the
    /// drag gives, or when Shift changes them.
    fn move_by(
        &mut self,
        cx: &mut EventContext,
        distance: f32,
        pixel: f32,
    ) -> Result<(), RuntimeError> {
        let normalized = (self.normalized + distance * pixel).clamp(0.0, 1.0);
        let Some(value) = self.value_at(normalized, pixel)? else {
            return Ok(());
        };
        let advances = if distance > 0.0 {
            value > self.value
        } else {
            value < self.value
        };
        if self.edit.is_some() && !advances {
            self.normalized = normalized;
            return Ok(());
        }
        self.preview_at(cx, normalized, pixel)
    }
    /// The value at a position, for a pointer whose pixels are each `pixel` of
    /// the travel.
    fn value_at(&self, normalized: f32, pixel: f32) -> Result<Option<T>, RuntimeError> {
        let position = NormalizedValue::try_from(normalized)?;
        Ok(self.spec.as_ref().map(|spec| T::at(spec, position, pixel)))
    }
    /// Previews the value at a position, and keeps the position itself.
    fn preview_at(
        &mut self,
        cx: &mut EventContext,
        normalized: f32,
        pixel: f32,
    ) -> Result<(), RuntimeError> {
        // Candidate derives from finite geometry; this explicit control limit is the only clamp.
        let normalized = normalized.clamp(0.0, 1.0);
        if let Some(value) = self.value_at(normalized, pixel)? {
            self.preview_value(cx, value)?;
            if self.edit.is_some() {
                self.normalized = normalized;
            }
        }
        Ok(())
    }
    fn preview_value(&mut self, cx: &mut EventContext, value: T) -> Result<(), RuntimeError> {
        if let Some(edit) = &self.edit {
            let result = edit.update(value);
            if self.result(result)?.is_some() {
                self.value = value;
                self.normalized = self.position();
            }
        }
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    /// Previews the first or the last value of the range.
    fn preview_bound(&mut self, cx: &mut EventContext, last: bool) -> Result<(), RuntimeError> {
        if let Some((first, end)) = self.spec.as_ref().map(T::bounds) {
            self.preview_value(cx, if last { end } else { first })?;
        }
        Ok(())
    }
    fn finish(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(edit) = self.edit.take() {
            let result = edit.commit(self.value);
            self.outcome = self.result(result)?;
        }
        self.end_gesture();
        cx.release_pointer();
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    // An unarranged control has no track geometry to miss, so every position hits.
    fn hit_control(&self, cx: &EventContext, point: Point) -> bool {
        match (cx.to_local(point), self.control.get()) {
            (Some(local), Some(control)) => control.contains(local),
            _ => true,
        }
    }
    fn coordinate(&self, point: Point) -> f32 {
        if self.face.is_some() || self.is_vertical() {
            -point.y()
        } else {
            point.x()
        }
    }
    fn apply_pointer(&mut self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        let Some(drag) = &self.drag else {
            return Ok(());
        };
        // Pointer positions are in the window; the track extent is local.
        let distance = self.coordinate(point) - self.coordinate(drag.position);
        if distance == 0.0 {
            // No movement previews nothing, so a press and release without a
            // drag commit the starting value exactly, whatever its decimals.
            return Ok(());
        }
        let fine = if T::FINE && cx.modifiers().shift {
            0.1
        } else {
            1.0
        };
        let pixel = self.pixel(cx) * fine;
        let before = self.value;
        // Incremental baseline avoids jumps when Shift changes during a drag.
        self.move_by(cx, distance, pixel)?;
        let changed = self.value != before;
        // A press that changed the value was a drag, not half a double-click.
        if changed {
            self.clicks.reset();
        }
        if let Some(drag) = &mut self.drag {
            drag.position = point;
            drag.changed |= changed;
        }
        Ok(())
    }
    /// The share of the travel that one logical pixel in the window covers.
    fn pixel(&self, cx: &EventContext) -> f32 {
        1.0 / (cx.view_scale() * self.extent.get().max(1.0))
    }
    /// Ends every pending gesture, edit and typed draft without committing.
    ///
    /// Dropping the session cancels unfinished work through the parameter's
    /// own terminal path, so the host sees a cancellation rather than a
    /// silently abandoned edit. Needs no context, for reconciliation.
    fn abandon(&mut self) {
        self.field.stop_text();
        self.end_gesture();
    }
    /// Forgets the edit and the drag or held key that made it.
    fn end_gesture(&mut self) {
        self.edit = None;
        self.drag = None;
        self.key = None;
    }
    /// Whether the last edit failed or the host refused it.
    fn is_refused(&self) -> bool {
        self.error.is_some() || matches!(self.outcome, Some(EditOutcome::Rejected(_)))
    }
    fn preview_default(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(spec) = &self.spec {
            let value = spec.default_value();
            self.preview_value(cx, value)?;
        }
        Ok(())
    }
    /// Paints the selected face, its readout and interaction outlines.
    fn paint_face(&self, p: &mut Painter, control: Rect, enabled: bool) -> Result<(), DrawError> {
        if let Some(face) = &self.face
            && !control.is_empty()
        {
            face.paint(
                p,
                DragFaceState {
                    bounds: control,
                    density: self.density.get(),
                    position: self.position(),
                    effective_position: self.effective_position,
                    default_position: self
                        .spec
                        .as_ref()
                        .and_then(|s| s.normalize(&s.default_value()).ok())
                        .map_or(0.0, NormalizedValue::get),
                    accent: mark_role(self.mode(), true),
                    editable: enabled,
                    dragging: enabled && self.drag.is_some(),
                    hovered: enabled && self.hovered,
                },
            )?;
        }
        self.paint_value(p)?;
        self.paint_outline(p, control)
    }

    fn paint_outline(&self, p: &mut Painter, rect: Rect) -> Result<(), DrawError> {
        if rect.is_empty() {
            return Ok(());
        }
        if self.is_refused() {
            let width_role = if self.focused {
                MetricRole::FocusWidth
            } else {
                MetricRole::BorderWidth
            };
            p.with_part(PaintPart::Frame, |p| {
                p.stroke_shape(
                    rect,
                    control_shape(p)?,
                    Length::new(p.metric(width_role))?,
                    p.color(ColorRole::Error),
                )
            })?;
        } else if self.focused {
            focus_ring(p, rect)?;
        }
        Ok(())
    }
    /// Whether Escape has anything to cancel.
    fn busy(&self) -> bool {
        self.edit.is_some() || self.drag.is_some() || self.key.is_some() || self.field.pressed()
    }
    /// A text command on the typed value. A resting inline row answers
    /// [`TextCommand::BeginEdit`] as Enter and F2 do; outside text mode every
    /// other command finds no editor.
    fn text_command(
        &mut self,
        cx: &mut EventContext,
        command: TextCommand,
    ) -> Result<TextCommandOutcome, RuntimeError> {
        match command {
            TextCommand::BeginEdit if self.field.inline() => self.begin_command(cx),
            TextCommand::DiscardDraft if self.field.inline() => Ok(self.discard_command(cx)),
            // The row's editor answers the others in text mode.
            _ => Ok(TextCommandOutcome::NotAnEditor),
        }
    }
    /// [`TextCommand::DiscardDraft`]: cancels an open text mode and its edit
    /// as Escape does, whether or not the row's editor holds focus; one that
    /// holds focus returns it to the row. A resting row has no draft.
    fn discard_command(&mut self, cx: &mut EventContext) -> TextCommandOutcome {
        if !self.field.editing() {
            return TextCommandOutcome::Unavailable;
        }
        let refocus = self.field.focused;
        self.input_reset();
        cx.release_pointer();
        if refocus {
            cx.request_focus();
        }
        cx.invalidate(Invalidation::Paint);
        TextCommandOutcome::Handled
    }
    /// [`TextCommand::BeginEdit`]: text mode begins exactly where Enter and F2
    /// begin it. They do nothing during a gesture (a pressed value, a drag or
    /// a held step key, each holding the row's edit) and when the parameter
    /// takes no edit, so the command answers `Unavailable` there, as it does
    /// in text mode.
    fn begin_command(&mut self, cx: &mut EventContext) -> Result<TextCommandOutcome, RuntimeError> {
        if self.field.editing() || self.busy() {
            return Ok(TextCommandOutcome::Unavailable);
        }
        self.begin_text(cx)?;
        Ok(if self.field.editing() {
            TextCommandOutcome::Handled
        } else {
            TextCommandOutcome::Unavailable
        })
    }
    fn follow_hover(&mut self, cx: &mut EventContext, e: PointerEvent) {
        let over = e.kind() == PointerKind::Move && !e.is_outside() && cx.pointer_inside();
        let track = over && self.hit_control(cx, e.position());
        set_hovered(cx, &mut self.hovered, track);
        if self.field.inline() {
            self.field.set_hover(
                cx,
                over && (track || self.field.hit_value(cx, e.position())),
            );
        }
    }
    /// Answers the pointer on an inline row's value, or `None` where the event
    /// is the track's.
    fn value_pointer(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<Option<InputOutcome>, RuntimeError> {
        if self.field.editing() {
            if let PointerKind::Scroll(delta) = e.kind()
                && delta.y() != 0.0
                && (cx.focused() || self.field.focused)
                && self.field.hit_value(cx, e.position())
            {
                self.step_text(cx, delta.y() < 0.0)?;
                return Ok(Some(InputOutcome::Handled));
            }
            return Ok(Some(text_pointer(e)));
        }
        if self.field.pressed() {
            match e.kind() {
                PointerKind::Move => self.scrub_value(cx, e.position())?,
                PointerKind::Release(PointerButton::Primary) => {
                    if !e.is_outside() {
                        self.scrub_value(cx, e.position())?;
                    }
                    let click = self.field.release(cx);
                    if click && self.field.hit_value(cx, e.position()) {
                        self.begin_text(cx)?;
                    } else if self.edit.is_some() {
                        self.finish(cx)?;
                    }
                }
                _ => {}
            }
            return Ok(Some(InputOutcome::Handled));
        }
        if self.editable()
            && self.edit.is_none()
            && self.field.hit_value(cx, e.position())
            && e.kind() == PointerKind::Press(PointerButton::Primary)
        {
            self.field.press(cx, e.position())?;
            return Ok(Some(InputOutcome::Handled));
        }
        Ok(None)
    }
    /// Begins a drag on the control, or resets a face on a double-click.
    fn press(&mut self, cx: &mut EventContext, point: Point) -> Result<InputOutcome, RuntimeError> {
        if !self.editable() || !self.hit_control(cx, point) {
            return Ok(InputOutcome::Ignored);
        }
        if self.face.as_ref().is_some_and(F::reset_on_double_click) {
            let double = self.clicks.press(cx.now(), point, PointerButton::Primary) > 1;
            if double {
                self.clicks.reset();
                // A double-click is one complete edit to the default.
                if self.begin(cx)? {
                    self.preview_default(cx)?;
                    self.finish(cx)?;
                }
                return Ok(InputOutcome::Handled);
            }
        }
        if !self.begin(cx)? {
            // Only a press that began an edit can start a double-click.
            self.clicks.reset();
            return Ok(InputOutcome::Handled);
        }
        cx.capture_pointer()?;
        // A relative control moves relative to the press; only a slider jumps to it.
        if self.face.is_none() && !cx.modifiers().shift {
            self.jump(cx, point)?;
        }
        if self.edit.is_some() {
            self.drag = Some(Drag {
                position: point,
                changed: false,
            });
        }
        Ok(InputOutcome::Handled)
    }
    /// Moves a slider's thumb to `point`.
    fn jump(&mut self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        let (Some(local), Some(control)) = (cx.to_local(point), self.control.get()) else {
            return Ok(());
        };
        let [left, top, _, h] = control.values();
        let value = if self.is_vertical() {
            (top + h - self.inset.get() - local.y()) / self.extent.get()
        } else {
            (local.x() - left - self.inset.get()) / self.extent.get()
        };
        let pixel = self.pixel(cx);
        let inside = value > 0.0 && value < 1.0;
        if inside && (value - self.normalized).abs() < pixel / 2.0 {
            // On the thumb's center: the value is there already, with
            // whatever decimals it has. The ends are always the bounds.
            self.preview_value(cx, self.value)?;
        } else {
            self.preview_at(cx, value, pixel)?;
        }
        Ok(())
    }
    /// Steps the value once from a wheel at `point`.
    fn wheel(
        &mut self,
        cx: &mut EventContext,
        point: Point,
        forward: bool,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.hit_control(cx, point) && !(self.field.inline() && self.field.hit_value(cx, point))
        {
            return Ok(InputOutcome::Ignored);
        }
        // A wheel event is one complete edit. Never steal an existing
        // pointer/key gesture or leave a session waiting for a release.
        let fine = cx.modifiers().shift;
        // A step that would leave the value as it is, as at an endpoint,
        // starts no edit, so the host records nothing for it.
        if self.edit.is_none() && self.wheel_changes(forward, fine)? && self.begin(cx)? {
            self.preview_step(cx, forward, false, fine)?;
            self.finish(cx)?;
        }
        Ok(InputOutcome::Handled)
    }
    /// Ends a drag.
    fn release(&mut self, cx: &mut EventContext, e: PointerEvent) -> Result<(), RuntimeError> {
        if !e.is_outside() {
            self.apply_pointer(cx, e.position())?;
        }
        if self.face.is_some() && self.drag.as_ref().is_some_and(|drag| !drag.changed) {
            // A relative control press that did not change the value
            // records no edit: the edit is cancelled, so a click alone,
            // a drag too short to reach another value and a
            // double-click's first press leave the host's history as it
            // was.
            self.edit = None;
            self.drag = None;
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        } else {
            self.finish(cx)?;
        }
        Ok(())
    }
    /// Answers a key in text mode; the others are the row's editor's.
    fn text_key(
        &mut self,
        cx: &mut EventContext,
        control: KeyCode,
        e: KeyEvent,
        k: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if control == KeyCode::Escape && e.transition == KeyTransition::Pressed {
            self.input_reset();
            cx.release_pointer();
            cx.request_focus();
            cx.invalidate(Invalidation::Paint);
            return Ok(InputOutcome::Handled);
        }
        if control == KeyCode::Enter && e.transition == KeyTransition::Pressed {
            self.commit_text(cx)?;
            if !self.field.editing() {
                cx.request_focus();
            }
            return Ok(InputOutcome::Handled);
        }
        if matches!(control, KeyCode::ArrowUp | KeyCode::ArrowDown) && e.transition.is_down() {
            if !plain_or_shift(k.chord_modifiers(e)) {
                return Ok(InputOutcome::Ignored);
            }
            self.step_text(cx, control == KeyCode::ArrowUp)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
}
impl<T: DragValue, F: DragFace> Component for NumericControl<T, F> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            field,
            parameter,
            access,
            orientation,
            show_value,
            decimals,
            face,
            density: _,
            value_style,
            clicks: _,
            spec: _,
            value: _,
            normalized: _,
            effective_position: _,
            focused: _,
            control: _,
            readout: _,
            reserved_columns: _,
            fixed_cell_slot: _,
            extent: _,
            inset: _,
            edit: _,
            drag: _,
            key: _,
            cancel_pending: _,
            error: _,
            outcome: _,
            hovered: _,
        } = next;
        let rebound = !self.parameter.is_same(&parameter);
        let access_changed = self.access.reconcile(access);
        if rebound || (access_changed && !self.editable()) {
            // Cancel the edit here, so no pending gesture or typed value can
            // commit to either parameter; the update releases its pointer. A
            // click before the change is not half of a double-click after it.
            self.cancel_pending |= self.busy();
            self.abandon();
            self.clicks.reset();
        }
        if rebound {
            self.error = None;
            self.outcome = None;
            self.parameter = parameter;
            self.spec = None;
        }
        // An equal clone of a format keeps its identity; another one, or new
        // metadata, is measured again.
        let mut layout = rebound
            | adopt(&mut self.orientation, orientation)
            | adopt(&mut self.show_value, show_value)
            | adopt(&mut self.decimals, decimals)
            | adopt(&mut self.field.unit, field.unit)
            | adopt_source(&mut self.field.format, field.format)
            | self.field.caption.reconcile(field.caption);
        if adopt(&mut self.value_style, value_style) {
            if self.field.inline() {
                self.field.set_style(value_style);
            }
            layout |= self.field.inline() || self.show_value;
        }
        let mut paint = access_changed;
        if self.face != face {
            let density = self.density.get();
            let geometry = |f: &F| {
                (
                    f.side(density),
                    f.rectangular_height(density),
                    f.readout_above(),
                    f.travel(density),
                )
            };
            layout |= self.face.as_ref().map(geometry) != face.as_ref().map(geometry);
            paint = true;
            if self.face.as_ref().is_some_and(F::reset_on_double_click)
                != face.as_ref().is_some_and(F::reset_on_double_click)
            {
                self.clicks.reset();
            }
            self.face = face;
        }
        invalidation(layout, paint)
    }
    fn focusable(&self) -> bool {
        // In text mode focus belongs to the row's child editor.
        self.mode().is_available() && !self.field.editing()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // Released before anything is read, so a parameter that cannot be read
        // does not keep the capture of the edit it replaced.
        if std::mem::take(&mut self.cancel_pending) {
            self.input_reset();
            cx.cancel_input();
        }
        let was_editable = self.editable();
        let (snapshot, spec, binding) = read_parameter(&self.parameter, cx)?;
        self.access.read_with(cx, binding)?;
        self.spec = Some(spec);
        if was_editable && !self.editable() {
            self.clicks.reset();
        }
        if !self.editable() && self.busy() {
            // Whatever refuses edits now ends any gesture, held key or pointer
            // capture without committing.
            self.input_reset();
            cx.cancel_input();
        }
        // An installed format reserves its own width hint, so only the
        // default fixed-decimal presentation follows the endpoints' digits.
        if self.field.format.is_none()
            && (self.field.inline() || self.show_value)
            && self.columns() != self.reserved_columns.get()
        {
            cx.request_layout();
        }
        let value = *snapshot.preview_or_base();
        if let Some(spec) = &self.spec {
            let position = spec.normalize(&value)?.get();
            // The value a drag has previewed says less than where the drag is.
            if self.edit.is_none() || value != self.value {
                self.normalized = position;
            }
            self.effective_position =
                if self.face.is_some() && snapshot.available && snapshot.effective != value {
                    spec.normalize(&snapshot.effective)
                        .ok()
                        .filter(|n| n.get() != position)
                } else {
                    None
                };
        }
        self.value = value;
        if let Some(edit) = &self.edit
            && let Some(outcome) = edit.outcome()?
        {
            self.outcome = Some(outcome);
            self.abandon();
            cx.cancel_input();
        }
        self.focused = cx.focused();
        if self.field.inline() {
            if self.edit.is_none() && self.field.editing() {
                self.field.stop_text();
            }
            // A read-only value keeps the text's contrast; the control gates
            // every gesture on editability itself.
            self.field.enabled(self.mode().is_available());
            self.field
                .display_value(self.value, self.number(self.value))?;
            self.field.update(cx)?;
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if self.field.inline() {
            return self.field.measure(cx, available, &self.inline_hint(), true);
        }
        let short = cx.metric(MetricRole::ControlHeight);
        let long = cx.metric(MetricRole::ControlWidth) * 3.0;
        let gap = cx.metric(MetricRole::IconGap);
        let value = self.value_size(cx)?;
        let beside = |extent: f32| if self.show_value { gap + extent } else { 0.0 };
        if self.is_level() {
            return Ok(Size::new(
                long + beside(value.width()),
                short.max(value.height()),
            )?);
        }
        let (width, height) = match &self.face {
            Some(face) => {
                let side = face.side(cx.density());
                let height = face.rectangular_height(cx.density()).unwrap_or(side);
                (side.get(), height.get())
            }
            None => (short, long),
        };
        Ok(Size::new(
            width.max(value.width()),
            height + beside(value.height()),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if self.field.inline() {
            self.field
                .arrange(cx.measurement(), size, &self.inline_hint(), true)?;
            self.field.place(cx)?;
        } else {
            leaf(cx)?;
        }
        let cx = cx.measurement();
        if self.field.inline() || self.show_value {
            self.reserved_columns.set(self.columns());
        }
        let control = if self.field.inline() {
            self.control.set(self.field.track.get());
            let Some(track) = self.field.track.get() else {
                return Ok(());
            };
            track
        } else {
            let (control, readout) = self.areas(cx, size)?;
            self.control.set(Some(control));
            self.readout.set(self.show_value.then_some(readout));
            control
        };
        if let Some(face) = &self.face {
            self.density.set(cx.density());
            self.inset.set(0.0);
            self.extent.set(face.travel(cx.density()).get().max(1.0));
            return Ok(());
        }
        let (width, height) = (control.width(), control.height());
        let inset = cx.metric(MetricRole::IconSize).min(width).min(height) / 2.0;
        let long = if self.is_vertical() { height } else { width };
        self.inset.set(inset);
        self.extent.set((long - 2.0 * inset).max(1.0));
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(e.kind(), PointerKind::Move | PointerKind::Leave) {
            self.follow_hover(cx, e);
        }
        if self.field.inline()
            && let Some(outcome) = self.value_pointer(cx, e)?
        {
            return Ok(outcome);
        }
        match e.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.edit.is_none() && self.key.is_none() =>
            {
                self.press(cx, e.position())
            }
            PointerKind::Scroll(delta) if delta.y() != 0.0 && cx.focused() && self.editable() => {
                self.wheel(cx, e.position(), delta.y() < 0.0)
            }
            PointerKind::Move if self.drag.is_some() => {
                self.apply_pointer(cx, e.position())?;
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.release(cx, e)?;
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        k: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = k.control_key(e);
        // A read-only control is focused to be read; its keys stay with the
        // enclosing commands.
        if self.mode().is_read_only() {
            return Ok(InputOutcome::Ignored);
        }
        if self.field.editing() {
            return self.text_key(cx, control, e, k);
        }
        if self.field.inline() && !self.field.pressed() && opens_text(k, e) {
            self.begin_text(cx)?;
            return Ok(InputOutcome::Handled);
        }
        if self.field.pressed() && control != KeyCode::Escape {
            return Ok(InputOutcome::Handled);
        }
        if control == KeyCode::Escape {
            // An idle control leaves Escape to View, Window and Application commands.
            if !self.busy() {
                return Ok(InputOutcome::Ignored);
            }
            self.input_reset();
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
            return Ok(InputOutcome::Handled);
        }
        let action = value_key(control);
        if action.is_none() && control != KeyCode::Backspace {
            return Ok(InputOutcome::Ignored);
        }
        if self.drag.is_some() {
            return Ok(InputOutcome::Handled);
        }
        match e.transition {
            // Control, Alt and Super chords are left to command bindings.
            KeyTransition::Pressed if self.key.is_none() && !plain_or_shift(k.modifiers()) => {
                return Ok(InputOutcome::Ignored);
            }
            KeyTransition::Pressed if self.key.is_none() => {
                if !self.begin(cx)? {
                    return Ok(InputOutcome::Handled);
                }
                self.key = Some(e.code);
            }
            KeyTransition::Repeated if self.key == Some(e.code) => {}
            KeyTransition::Released if self.key == Some(e.code) => {
                self.finish(cx)?;
                return Ok(InputOutcome::Handled);
            }
            _ => return Ok(InputOutcome::Handled),
        }
        let fine = k.modifiers().shift;
        match action {
            Some(ValueKey::Step { forward }) => self.preview_step(cx, forward, false, fine)?,
            Some(ValueKey::Page { forward }) => self.preview_step(cx, forward, true, fine)?,
            Some(ValueKey::Start) => self.preview_bound(cx, false)?,
            Some(ValueKey::End) => self.preview_bound(cx, true)?,
            None => self.preview_default(cx)?,
        }
        Ok(InputOutcome::Handled)
    }
    fn input_reset(&mut self) {
        self.field.stop_text();
        if let Some(edit) = &self.edit {
            // Cancel explicitly, so the terminal outcome is recorded here even
            // when no lost context cancelled the session first, as when focus
            // leaves the row's editor. Outside a writable phase the retained
            // outcome is read instead, and dropping the session cancels it.
            match edit.cancel() {
                Ok(outcome) => self.outcome = Some(outcome),
                Err(_) => match edit.outcome() {
                    Ok(outcome) => self.outcome = outcome,
                    Err(error) => self.error = Some(error.to_string()),
                },
            }
        }
        self.end_gesture();
        self.focused = false;
        self.clicks.reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let enabled = self.editable();
        if self.field.inline() {
            // Permission can change without another pointer event.
            self.field.paint_with_hover(p, enabled)?;
        }
        let active = p.color(mark_role(self.mode(), true));
        let neutral = p.color(ColorRole::Outline);
        let n = self.position();
        let Some(control) = self.control.get() else {
            return Ok(());
        };
        if self.face.is_some() {
            return self.paint_face(p, control, enabled);
        }
        let [x, y, width, height] = control.values();
        let vertical = self.is_vertical();
        let (short, long) = if vertical {
            (width, height)
        } else {
            (height, width)
        };
        // A part of the track: from `start` along it, and centered across it.
        let part = |start: f32, length: f32, breadth: f32| {
            if vertical {
                Rect::new(x + (width - breadth) / 2.0, y + start, breadth, length)
            } else {
                Rect::new(x + start, y + (height - breadth) / 2.0, length, breadth)
            }
        };
        let shape = control_shape(p)?;
        let diameter = p.metric(MetricRole::IconSize).min(short).min(long);
        if enabled && self.hovered && !self.field.inline() {
            let hover = part(0.0, long, diameter)?;
            p.fill_shape(hover, shape, p.color(ColorRole::SurfaceHover))?;
        }
        let inset = diameter / 2.0;
        let extent = (long - diameter).max(0.0);
        let pos = inset + extent * if vertical { 1.0 - n } else { n };
        let thickness = mark_thickness(p, 2.0).min(short);
        let track = part(inset, extent, thickness)?;
        p.with_part(PaintPart::Track, |p| p.fill_shape(track, shape, neutral))?;
        let low = if vertical { pos } else { inset };
        let fill = part(low, extent * n, thickness)?;
        p.with_part(PaintPart::Fill, |p| p.fill_shape(fill, shape, active))?;
        // Keep the full drag span and the same thumb center at both endpoints.
        // Reserve the outline even at rest. Tiny tracks keep half the thumb.
        let focus = p.metric(MetricRole::FocusWidth);
        let clearance = if focus > 0.0 {
            focus + Painter::FOCUS_CONTRAST_WIDTH
        } else {
            0.0
        };
        let radius = (inset - clearance).max(inset * 0.5);
        let thumb = part(pos - radius, 2.0 * radius, diameter * 0.65)?;
        p.with_part(PaintPart::Handle, |p| p.fill_shape(thumb, shape, active))?;
        self.paint_value(p)?;
        // A separate readout is outside the slider's pointer target. Keep
        // both focus and validation strokes off its text, as for drag faces.
        let rect = if self.field.inline() {
            Rect::from_size(size)
        } else {
            control
        };
        self.paint_outline(p, rect)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        if self.field.inline() {
            self.field.inspect(&mut d);
        }
        let mode = self.mode();
        mode.report(&mut d);
        d.properties.insert("value".into(), T::inspect(self.value));
        d.properties
            .insert("normalized".into(), InspectValue::from(self.position()));
        if !self.field.inline() && self.show_value {
            d.properties
                .insert("readout".into(), InspectValue::Text(self.value_text(true)));
        }
        d.properties
            .insert("editing".into(), InspectValue::Bool(self.edit.is_some()));
        d.properties
            .insert("editable".into(), InspectValue::Bool(mode.is_editable()));
        if let Some(error) = &self.error {
            d.properties
                .insert("edit_error".into(), InspectValue::Text(error.clone()));
        }
        if let Some(outcome) = &self.outcome {
            d.properties.insert(
                "edit_outcome".into(),
                InspectValue::Text(format!("{outcome:?}")),
            );
        }
        // The inline caption is the row's own name; otherwise the parameter's.
        let name = if self.field.label().is_empty() {
            self.spec.as_ref().map_or("", |spec| spec.name())
        } else {
            self.field.label()
        };
        let bounds = self.spec.as_ref().map(T::bounds);
        let actions: &[SemanticAction] = if mode.is_editable() {
            &[
                SemanticAction::SetValue,
                SemanticAction::Increment,
                SemanticAction::Decrement,
            ]
        } else {
            &[]
        };
        d.semantics = Some(
            Semantics::new(SemanticRole::Slider)
                .name(name)
                .value(SemanticValue::Number {
                    value: T::semantic(self.value),
                    minimum: bounds.map(|(minimum, _)| T::semantic(minimum)),
                    maximum: bounds.map(|(_, maximum)| T::semantic(maximum)),
                })
                .invalid(self.is_refused() || (self.field.inline() && self.field.error.is_some()))
                .read_only(mode.is_read_only())
                .disabled(!mode.is_available())
                .actions(actions.iter().copied()),
        );
        self.field.name_editor(&mut d);
        d
    }
}
macro_rules! numeric_widget {
    ($name:ident $(<$t:ident,$f:ident>)?, $value:ty, $inline:expr, $shape:expr $(; $face:ident)?, $doc:literal) => {
        #[doc=$doc]
        ///
        /// Uses the parameter's linear/logarithmic mapping without domain-specific
        /// units. Pointer/key press begins one edit, moves/repeats preview, and
        /// matched release commits once. Escape, focus loss, hiding or removal
        /// cancel. External base writes/metadata changes win over an active edit.
        /// Arrows step 1% of normalized travel; Page keys step 10%; Shift reduces
        /// either by ten. Home/End reach endpoints; Backspace restores the exact typed default for every mapping.
        ///
        /// What a gesture or a typed number saves has the decimals of
        /// [`ParameterSpec::with_decimals`]. Without them a typed number is saved
        /// as it is, a drag keeps the decimals that tell one pixel from the next
        /// ([`ParameterSpec::value_at`]), and a key or wheel step those that write
        /// it ([`ParameterSpec::offset`]). Values the application writes, the
        /// bounds and the default are never rounded, and a gesture that does not
        /// change the value leaves it exactly as it was.
        ///
        /// Control, Alt and Super chords of the keys above, including Up/Down while
        /// a typed value is edited, are left to command bindings.
        /// While focused, each nonzero vertical wheel event over the control steps
        /// 1% (0.1% with Shift; one lattice step on a stepped control), upward
        /// increasing, clamped to endpoints. Magnitude
        /// is not a multiplier. Each wheel event begins, previews and commits one
        /// edit immediately; a step that would not change the value, as at an
        /// endpoint, starts no edit. Wheel events during a pointer/key gesture are consumed
        /// without changing it. Unfocused, disabled/read-only/unavailable controls,
        /// slider readouts and horizontal-only input preserve normal scrolling.
        /// Only one pointer or physical key owns a gesture; unrelated releases
        /// cannot commit it. Read-only/unavailable parameters cannot start edits.
        /// Admission rejections appear as an error outline and owned inspection
        /// properties; runtime failures propagate. Effective telemetry is never edited.
        /// Values repaint only dependent controls, including cached text inside
        /// fixed readout slots. Range changes request layout only if the reserved
        /// digit count of the default presentation changes; an installed format
        /// reserves its own width hint. No timer or layout is scheduled for ordinary edits.
        /// Escape is consumed only while it cancels a gesture or typed value;
        /// otherwise it reaches View, Window and Application commands.
        /// Re-describing the control under the same key with another parameter
        /// cancels a pending edit of the old one, which reports its terminal
        /// outcome, before binding the new one; other properties apply in place.
        #[must_use]
        pub struct $name $(<$t: DragValue, $f: DragFace>)? (NumericControl<$value $(,$f)?>);
        impl $(<$t: DragValue,$f:DragFace>)? ::std::fmt::Debug for $name $(<$t,$f>)? {
            /// Shows only the type. A description's content, bindings and
            /// callbacks are not formatted; where the description is mounted as an
            /// [`Element`](crate::Element), that element's `Debug` shows its key.
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
        impl $(<$t: DragValue,$f:DragFace>)? $name $(<$t,$f>)? {
            /// Creates an enabled control sharing the parameter and its edit protocol.
            /// Keep the separate host alive for as long as editing is available.
            /// Displays editable preview/base; remote proposals remain visible.
            /// Until the authority answers one, the control keeps the focus and
            /// is read-only; it is disabled while authority is unknown or
            /// disconnected.
            /// Effective overlays are separate read-only data for custom displays.
            pub fn new(parameter: Parameter<$value> $(, $face:$f)?) -> Self {
                Self(NumericControl::new(parameter, $inline, $shape))
            }
            /// Sets an optional literal unit, empty by default, without changing
            /// canonical values or the parameter mapping. Sliders append it to an
            /// enabled readout; inline rows show it after the value.
            /// For a separate readout use `show_value(true)`.
            pub fn unit(mut self, unit: impl Into<String>) -> Self {
                self.0.field.unit = unit.into();
                self
            }
            /// Keeps a reachable control focusable at full text contrast but
            /// denies edits by this view. Equivalent to [`Self::editable`] with
            /// `false`. Other views can still edit the shared parameter.
            pub fn read_only(self) -> Self {
                self.editable(false)
            }
            /// Restricts editing by this view, allowed by default. Calls combine
            /// with AND and cannot grant authority or override a read-only
            /// specification. Disabled or unavailable controls still skip focus.
            /// Same-key redescription replaces this permission. Fixed denial
            /// cancels this view's gesture or draft immediately, bound denial
            /// at update, without committing. A foreign binding fails update
            /// with [`RuntimeError::ForeignRuntime`].
            pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
                self.0.access.permit_editing(permission);
                self
            }
            /// Disables user editing and automatic focus; incoming values still
            /// repaint. Equivalent to `enabled(false)`; a later permission cannot
            /// lift the denial.
            pub fn disabled(self) -> Self {
                self.enabled(false)
            }
            /// Restricts edits and focus with a fixed or reactive permission;
            /// allowed by default. Repeated calls combine restrictions; every
            /// condition must allow. The parameter's own editability remains an
            /// additional restriction. Same-key redescription replaces the
            /// permission with the new description's.
            ///
            /// The control reads a bound permission in its update. Revoking it
            /// while the user drags, holds a key or types a value cancels that
            /// gesture without committing it, as Escape does: a parameter
            /// gesture reports its cancelled outcome and never commits. The
            /// control then stops being focusable, so focus moves away.
            /// Granting it again replays nothing. A binding from another
            /// runtime fails the update with [`RuntimeError::ForeignRuntime`].
            pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
                self.0.access.enable(permission);
                self
            }
        }
        impl $(<$t: DragValue,$f:DragFace>)? Component for $name $(<$t,$f>)? {
            fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
                self.0.reconcile(next.0)
            }
            fn cursor(&self, point: Point) -> Option<CursorIcon> {
                let control = &self.0;
                if control.field.editing() || !control.editable() {
                    None
                } else if control.face.is_some() {
                    let face = control.control.get();
                    face.is_none_or(|face| face.contains(point))
                        .then_some(CursorIcon::ResizeVertical)
                } else {
                    (control.field.inline() && control.field.local_value(point))
                        .then_some(CursorIcon::ResizeHorizontal)
                }
            }
            fn text_input(
                &mut self,
                cx: &mut EventContext,
                text: &str,
            ) -> Result<(), RuntimeError> {
                // In text mode the row's editor receives it.
                self.0.typed_begin(cx, text)
            }
            fn set_number(
                &mut self,
                cx: &mut EventContext,
                number: f64,
            ) -> Result<SetNumberOutcome, RuntimeError> {
                self.0.set_number(cx, number)
            }
            fn focusable(&self) -> bool {
                self.0.focusable()
            }
            fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
                self.0.update(cx)
            }
            fn measure(
                &self,
                cx: &MeasureContext<'_>,
                a: Constraints,
            ) -> Result<Size, RuntimeError> {
                self.0.measure(cx, a)
            }
            fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
                self.0.arrange(cx, s)
            }
            fn pointer_input(
                &mut self,
                cx: &mut EventContext,
                e: PointerEvent,
            ) -> Result<InputOutcome, RuntimeError> {
                self.0.pointer_input(cx, e)
            }
            fn keyboard_event(
                &mut self,
                cx: &mut EventContext,
                e: KeyEvent,
                k: &KeyboardState,
            ) -> Result<InputOutcome, RuntimeError> {
                self.0.keyboard_event(cx, e, k)
            }
            fn text_key_event(
                &mut self,
                cx: &mut EventContext,
                input: CommandKeyInput,
                transition: KeyTransition,
                k: &KeyboardState,
            ) -> Result<TextKeyOutcome, RuntimeError> {
                // Only a typed value is text; the track and value gestures keep
                // the ordinary command routing.
                if !self.0.field.editing() {
                    return Ok(TextKeyOutcome::NotAnEditor);
                }
                // The keys the row's editor leaves to it, answered in the
                // text phase so capture bindings never take them.
                let event = input.editing_event(transition);
                Ok(text_key_outcome(self.0.keyboard_event(cx, event, k)?))
            }
            fn text_command(
                &mut self,
                cx: &mut EventContext,
                command: TextCommand,
            ) -> Result<TextCommandOutcome, RuntimeError> {
                self.0.text_command(cx, command)
            }
            fn input_reset(&mut self) {
                self.0.input_reset();
            }
            fn child_visible(&self, key: &str) -> bool {
                self.0.field.child_visible(key)
            }
            fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
                if self.0.field.editing() {
                    // Focus moved into the row's own editor.
                    return Ok(());
                }
                self.cancel_input(cx);
                Ok(())
            }
            fn focus_within_changed(
                &mut self,
                cx: &mut EventContext,
                within: bool,
            ) -> Result<(), RuntimeError> {
                // Focus left the row while typing: a parameter's typed value
                // is cancelled, as on any focus loss.
                if !within && self.0.field.editing() {
                    self.cancel_input(cx);
                }
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                self.0.paint(p)
            }
            fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
                if !hovered {
                    set_hovered(cx, &mut self.0.hovered, false);
                    self.0.field.set_hover(cx, false);
                }
            }
            fn inspect(&self) -> ComponentDetails {
                self.0.inspect()
            }
        }
    };
}
macro_rules! decimal_api {
    ($ty:ty $(,$f:ident)?) => {
        impl $(<$f:DragFace>)? $ty {
            /// Sets the decimals this control shows, from 0 through
            /// [`NumberInputError::MAX_PRECISION`](crate::NumberInputError::MAX_PRECISION).
            /// The default is the parameter's own
            /// ([`ParameterSpec::with_decimals`](crate::ParameterSpec::with_decimals)),
            /// and two if it has none. It affects presentation only, not what is
            /// saved; negative zero displays as zero. The number inputs take the
            /// same setting under the same name and limit. A stepped control shows
            /// whole numbers and has no such setting.
            ///
            /// # Errors
            /// Returns [`NumberInputError::InvalidPrecision`](crate::NumberInputError::InvalidPrecision)
            /// above the limit.
            pub fn decimals(mut self, places: u8) -> Result<Self, crate::NumberInputError> {
                if places > crate::NumberInputError::MAX_PRECISION {
                    return Err(crate::NumberInputError::InvalidPrecision(places));
                }
                self.0.decimals = Some(places);
                Ok(self)
            }
        }
    };
}
macro_rules! readout_api {
    ($name:ident $(<$t:ident,$f:ident>)?, $value:ty) => {
        impl $(<$t: DragValue,$f:DragFace>)? $name $(<$t,$f>)? {
            /// Selects the optional readout typography without enabling it.
            /// DragControl defaults to MonospaceMicro and Slider to MonospaceCaption.
            pub fn style(mut self, style: TextStyle) -> Self {
                self.0.value_style = style;
                self
            }
            /// Shows or hides the numeric readout, off by default. It sits at
            /// the right for horizontal sliders and centered below vertical controls
            /// unless a custom face requests placement above.
            /// Fixed decimal places reserve columns for the larger of
            /// both formatted endpoints, including the sign and rounding carry;
            /// an installed [`format`](Self::format) reserves its width hint instead.
            /// Ordinary value changes preserve track length and
            /// the slot edge. Decimal alignment depends on the font.
            /// Metadata, format or theme changes may resize it.
            /// Constrained allocations end the text in an ellipsis without wrapping it
            /// or overlapping the control. Separate readouts stay outside the focus outline.
            /// Slider readouts do not start gestures.
            pub fn show_value(mut self, visible: bool) -> Self {
                self.0.show_value = visible;
                self
            }
            /// Installs an application format for the readout, replacing the
            /// fixed-decimal display: the readout shows the format's display
            /// text followed by its unit callback's text or, without one, the
            /// literal [`unit`](Self::unit). The format's width hint reserves
            /// the whole slot, so ordinary value changes keep the track length
            /// and the readout's position; formatted text ends at the slot's
            /// right edge. [`decimals`](Self::decimals) is ignored
            /// while a format is installed, and a range change no longer
            /// requests layout. This control never parses text, so the
            /// format's edit and parse callbacks are unused; formatting never
            /// quantizes the parameter. Describing the control again with an
            /// unchanged clone of the format retains its layout; a new format
            /// or changed metadata remeasures. The readout stays hidden until
            /// [`show_value`](Self::show_value) enables it.
            ///
            /// A slider using this readout contract
            ///
            /// ```
            /// # use pert_ui_widgets as pert_ui;
            /// use pert_ui::prelude::*;
            /// use pert_ui::parameter::*;
            /// use pert_ui::{InspectValue, Viewport};
            /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
            /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
            /// let (amount, _host) = ui.parameter(
            ///     ParameterId::new(1, 1, "amount")?,
            ///     ParameterSpec::new("Amount", 0.0, 1.0, 0.5)?,
            /// )?;
            /// // The percentage is presentation, not a library mapping.
            /// let percentage = NumberFormat::new(
            ///     "100.0 %",
            ///     |v: f32| format!("{:.1}", 100.0 * v),
            ///     |s| s.parse().map_err(|_| NumberInputError::InvalidNumber),
            /// )
            /// .unit(|_| "%".into());
            /// let control = Slider::new(amount).show_value(true).format(percentage);
            /// ui.mount_tree(Element::new("amount", control))?;
            /// ui.flush(std::time::Duration::ZERO)?;
            /// let readout = &ui.inspect().components[0].details.properties["readout"];
            /// assert_eq!(*readout, InspectValue::Text("50.0 %".into()));
            /// # Ok::<(), Box<dyn std::error::Error>>(())
            /// ```
            pub fn format(mut self, format: NumberFormat<$value>) -> Self {
                self.0.field.format = Some(format);
                self
            }
        }
    };
}
numeric_widget!(
    Slider,
    f32,
    false,
    None,
    r#"A linear parameter slider, horizontal by default. Primary press sets a position; Shift-drag makes relative fine adjustments. The track and slim thumb use the button theme's corner radius; the thumb spans 65% of IconSize across its travel, within the full control hit area. An editable track shows SurfaceHover under the pointer without changing its size.

```
use pert_ui_widgets::{Column, Element, ParameterId, ParameterSpec, Runtime, Slider, Viewport};
let mut ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());
ui.set_viewport(Viewport::new(360., 120., 1.)?)?;
let (gain, _host) = ui.parameter(ParameterId::new(1, 1, "gain")?,
    ParameterSpec::new("Gain", 0., 1., 0.5)?)?;
let allowed = ui.signal(true);
ui.mount_tree(Element::new("pair", Column::new([
    Element::new("editor", Slider::new(gain.clone()).editable(allowed.read_only())),
    Element::new("monitor", Slider::new(gain).read_only()),
])))?;
ui.flush(ui.now())?;
# Ok::<(), Box<dyn std::error::Error>>(())
```"#
);
numeric_widget!(
    InlineSlider,
    f32,
    true,
    None,
    "A one-line parameter row with a caption, a short track, an editable value and a unit, sharing one Tab stop. Inline controls fit toolbars, channel strips and status bars at ControlHeight and follow the ordinary theme metrics for density and zoom. The secondary caption uses `TextStyle::Caption`; the value and unit default to `TextStyle::Monospace` on one baseline. Click the value, press Enter/F2, or type an unclaimed numeric starter (digit, sign, or decimal separator) while focused and editable to enter text mode with the resting value replaced (undo restores the resting value); command bindings still take priority at rest while the row is not an active text editor. Horizontal value dragging begins after four logical pixels and uses 160 logical pixels for full travel, with Shift dividing sensitivity by ten. Track, key and wheel gestures keep the normal parameter edit protocol. Enter confirms typed values; Escape or loss of context cancels, and invalid text stays editable without changing the base. While typing, keys reach the value before application key commands, as in `TextField`, and `Runtime::text_command` acts on the typed text as the clipboard chords do; outside text mode the row is not a text editor, except that `TextCommand::BeginEdit` begins text mode as Enter/F2 does, requesting focus for it, and answers `Handled`. `BeginEdit` answers `Unavailable` where Enter/F2 does nothing: while the parameter takes no edit (disabled, unavailable, without edit authority or not editable), during a gesture that holds the row's edit (a pressed value, a track drag or a held step key, which then ends on its release as before), and in text mode. Inspection reports text mode as the `text_editing` property. Resting focus schedules no caret work. The caption and unit are literal presentation text outside selection, clipboard text and IME composition. Editable track and value hover uses SurfaceHover without changing row geometry."
);
numeric_widget!(DragControl<T,F>,T,false,Some(face); face,"A parameter edited by relative vertical dragging on a custom face.\nA primary press starts an edit without jumping. A release cancels it if\nthe value never changed. Shift divides continuous drag sensitivity by ten. Movements\ntoo small for another value add up. Arrows and wheel move one step, Page keys a tenth of the steps\n(at least one), and Shift has no effect on integers. Double-click reset is\nopt-in through [`DragFace::reset_on_double_click`].\n\n```\n# use pert_ui_widgets as pert_ui;\nuse pert_ui::{ColorRole, Density, DragControl, DragFace, DragFaceState,\n    DrawError, Element, Length, Painter, ParameterId, ParameterSpec, Rect,\n    Runtime, Viewport};\n\n#[derive(PartialEq)]\nstruct Fill;\nimpl DragFace for Fill {\n    fn side(&self, _: Density) -> Length { Length::from(32) }\n    fn travel(&self, _: Density) -> Length { Length::from(150) }\n    fn paint(&self, p: &mut Painter, s: DragFaceState) -> Result<(), DrawError> {\n        let r = s.bounds;\n        p.fill_rect(r, p.color(ColorRole::SurfaceContainer));\n        p.fill_rect(Rect::new(r.x(), r.y(), r.width() * s.position, r.height())?,\n                    p.color(s.accent));\n        Ok(())\n    }\n}\nlet mut ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());\nui.set_viewport(Viewport::new(120.0, 100.0, 1.0)?)?;\nlet (amount, _host) = ui.parameter(ParameterId::new(1, 1, \"amount\")?,\n    ParameterSpec::new(\"Amount\", 0.0, 1.0, 0.5)?)?;\nui.mount_tree(Element::new(\"amount\", DragControl::new(amount, Fill)))?;\nui.flush(std::time::Duration::ZERO)?;\nui.paint()?;\nassert_eq!(ui.inspect().components[0].key, \"amount\");\n# Ok::<(), Box<dyn std::error::Error>>(())\n```\n");
readout_api!(Slider, f32);
readout_api!(DragControl<T,F>, T);
decimal_api!(Slider);
decimal_api!(InlineSlider);
decimal_api!(DragControl<f32,F>,F);
impl Slider {
    /// Selects travel direction; vertical values increase upward. Preferred long
    /// extent is three themed ControlWidths, with one ControlHeight across it.
    ///
    /// The track spans the whole allocation the slider is given, such as the
    /// height of a row with [`Align::Stretch`](crate::Align::Stretch). A shown
    /// readout keeps its own extent below a vertical track (or right of a
    /// horizontal one); when the allocation cannot hold both, the readout is cut
    /// to what fits and the track takes the rest, down to nothing.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.0.orientation = orientation;
        self
    }
}

impl InlineSlider {
    /// Selects value, unit and draft typography. Defaults to Monospace.
    /// The leading caption keeps its own style.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.0.value_style = style;
        self.0.field.set_style(style);
        self
    }

    /// Sets the row's leading caption, empty by default. Without a caption
    /// the row's accessible name is the parameter's name.
    ///
    /// The caption is a [`TextSource`]: fixed plain or rich text, or a
    /// binding the row follows. A binding is read in the row's update and
    /// remeasures the row when it changes; describing the row again with the
    /// same binding keeps the text already read.
    pub fn label(mut self, label: impl Into<TextSource>) -> Self {
        self.0.field.caption = Caption::new(label);
        self
    }
    /// Installs typed display/edit/parse callbacks with a width example that
    /// reserves value and unit together. Parsed values must be finite and within
    /// the current parameter domain; formatting never quantizes the parameter.
    pub fn format(mut self, format: NumberFormat<f32>) -> Self {
        self.0.field.format = Some(format);
        self
    }
}
impl<T: DragValue, F: DragFace> DragControl<T, F> {
    /// Edits the face of this description before mounting or redescription.
    /// The new face is compared with the mounted one during reconciliation.
    pub fn map_face(mut self, change: impl FnOnce(&mut F)) -> Self {
        if let Some(face) = &mut self.0.face {
            change(face);
        }
        self
    }
}
