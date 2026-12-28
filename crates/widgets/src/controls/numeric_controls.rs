//! Numeric parameter controls with shared edit sessions and readouts.
use crate::*;
use crate::{
    shared::{
        chrome::{focus_ring, rounded},
        support::rect,
    },
    text::text_fields::InlineField,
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
    /// Current position in 0..=1, snapped for stepped parameters.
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
    use crate::*;
    use std::fmt::Display;

    pub trait Numeric: ParameterValue + Copy + Default + PartialEq + Display + 'static {
        /// Whether values lie on a lattice, so the control paints the
        /// position of the value it reached rather than the pointer's.
        const STEPPED: bool;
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
        /// The value and position one key or wheel step reaches from
        /// `value`, which sits at `normalized`: forward or back, a page or
        /// a single step, Shift-fine or not.
        fn step(
            spec: &ParameterSpec<Self>,
            value: Self,
            normalized: f32,
            forward: bool,
            page: bool,
            fine: bool,
        ) -> Result<(Self, f32), RuntimeError>;
    }

    impl Numeric for f32 {
        const STEPPED: bool = false;
        fn bounds(spec: &ParameterSpec<Self>) -> (Self, Self) {
            (spec.minimum(), spec.maximum())
        }
        fn number(value: Self, places: u8) -> String {
            // A value rounded to zero has no negative sign, including canonical -0.
            crate::shared::number_format::unsigned_zero(format!(
                "{:.*}",
                usize::from(places),
                value
            ))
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
            InspectValue::Number(value.into())
        }
        fn semantic(value: Self) -> f64 {
            value.into()
        }
        fn step(
            spec: &ParameterSpec<Self>,
            _: Self,
            normalized: f32,
            forward: bool,
            page: bool,
            fine: bool,
        ) -> Result<(Self, f32), RuntimeError> {
            // The same arithmetic as before stepped values existed, so a
            // continuous control commits the same values bit for bit.
            let step = if fine {
                crate::shared::keys::VALUE_FINE_STEP
            } else {
                crate::shared::keys::VALUE_STEP
            };
            let size = if page { step * 10.0 } else { step };
            let n = (normalized + if forward { size } else { -size }).clamp(0.0, 1.0);
            Ok((spec.denormalize(NormalizedValue::try_from(n)?), n))
        }
    }

    impl Numeric for i64 {
        const STEPPED: bool = true;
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
        fn step(
            spec: &ParameterSpec<Self>,
            value: Self,
            _: f32,
            forward: bool,
            page: bool,
            _: bool,
        ) -> Result<(Self, f32), RuntimeError> {
            // Nothing is finer than one step, so Shift changes nothing.
            let count = if page {
                i64::try_from(spec.intervals() / 10)
                    .unwrap_or(i64::MAX)
                    .max(1)
            } else {
                1
            };
            let target = spec.offset(value, if forward { count } else { -count })?;
            Ok((target, spec.normalize(&target)?.get()))
        }
    }
}
struct Drag {
    position: Point,
    /// The pointer's unsnapped position in normalized travel, so movements
    /// smaller than a stepped value's step add up across events.
    normalized: f32,
    /// Whether the pointer has moved since the press, which ends a click
    /// series.
    moved: bool,
    /// Whether the drag has changed the value since the press.
    changed: bool,
}
struct NumericControl<T: DragValue = f32, F: DragFace = Linear> {
    field: InlineField<T>,
    parameter: Parameter<T>,
    spec: Option<ParameterSpec<T>>,
    value: T,
    effective_position: Option<NormalizedValue>,
    /// The value's position in normalized travel; during a drag the pointer's
    /// unsnapped position, which a stepped value paints rounded.
    normalized: f32,
    available: bool,
    /// A retained host delivery fault refuses edits until the host recovers.
    faulted: bool,
    authority_blocked: bool,
    /// The application's restriction of edits and focus; `enabled` holds its
    /// last read value.
    enablement: Permission,
    edit_permission: Permission,
    edit_allowed: bool,
    enabled: bool,
    focused: bool,
    hovered: bool,
    orientation: Orientation,
    face: Option<F>,
    density: Cell<Density>,
    value_style: TextStyle,
    /// Primary presses, for double-click reset.
    clicks: crate::ClickCounter,
    show_value: bool,
    decimal_places: u8,
    unit: String,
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
            available: false,
            faulted: false,
            authority_blocked: false,
            enablement: Permission::allowed(),
            edit_permission: Permission::allowed(),
            edit_allowed: true,
            enabled: true,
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
            decimal_places: 2,
            unit: String::new(),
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
                .begin_text(cx, self.value, self.value.to_string())
        {
            self.edit = None;
            return Err(error);
        }
        Ok(())
    }
    fn typed_begin(&mut self, cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        if !self.field.inline
            || self.field.editing
            || !self.editable()
            || self.busy()
            || !self.field.accepts_typed_start(text, true)
        {
            return Ok(());
        }
        if !self.field.validate_typed_text(cx, text)? {
            return Ok(());
        }
        if self.begin(cx)? {
            match self
                .field
                .begin_typed_text(cx, self.value, self.value.to_string(), text)
            {
                Ok(true) => {}
                Ok(false) => self.edit = None,
                Err(error) => {
                    self.edit = None;
                    return Err(error);
                }
            }
        }
        Ok(())
    }
    fn step_text(&mut self, cx: &mut EventContext, up: bool) -> Result<(), RuntimeError> {
        if !self.field.can_step_text() {
            return Ok(());
        }
        let parsed = self.field.parse(T::parse);
        if let (Ok(value), Some(spec)) = (parsed, &self.spec)
            && let Ok(normalized) = spec.normalize(&value)
        {
            let (value, _) = T::step(
                spec,
                value,
                normalized.get(),
                up,
                false,
                cx.modifiers().shift,
            )?;
            self.field.replace_value(cx, value, value.to_string())?;
            self.field.error = None;
        }
        Ok(())
    }
    fn commit_text(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let candidate = self.field.parse(T::parse);
        let value = match candidate {
            Ok(value) if T::finite(value) => value,
            Ok(_) => {
                self.field.error = Some(NumberInputError::NonFinite.into());
                cx.invalidate(Invalidation::Paint);
                return Ok(());
            }
            Err(error) => {
                self.field.error = Some(error.into());
                cx.invalidate(Invalidation::Paint);
                return Ok(());
            }
        };
        if self
            .spec
            .as_ref()
            .is_none_or(|s| s.validate(&value).is_err())
        {
            self.field.error = Some(NumberInputError::OutOfRange.into());
            cx.invalidate(Invalidation::Paint);
            return Ok(());
        }
        self.field.prepare_display(cx, value, self.number(value))?;
        if let Some(edit) = &self.edit {
            let result = edit.update(value);
            if self.result(result)?.is_some() {
                self.value = value;
                if let Some(spec) = &self.spec {
                    self.normalized = spec.normalize(&value)?.get();
                }
                self.finish(cx)?;
            }
        }
        self.field.stop_text();
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    fn scrub_value(&mut self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        if let Some(delta) = self.field.drag_delta(point) {
            if self.edit.is_none() && !self.begin(cx)? {
                return Ok(());
            }
            let fine = if cx.modifiers().shift { 0.1 } else { 1.0 };
            self.preview(cx, self.normalized + delta / 160.0 * fine)?;
        }
        Ok(())
    }
    fn number(&self, value: T) -> String {
        T::number(value, self.decimal_places)
    }
    fn columns(&self) -> usize {
        self.spec.as_ref().map_or(1, |spec| {
            let (minimum, maximum) = T::bounds(spec);
            self.number(minimum).len().max(self.number(maximum).len())
        })
    }
    /// The position the control paints and reports: a stepped value's own
    /// position, so the indicator moves in whole steps while the pointer's
    /// unsnapped position accumulates.
    fn position(&self) -> f32 {
        if T::STEPPED
            && let Some(spec) = &self.spec
            && let Ok(position) = spec.normalize(&self.value)
        {
            return position.get();
        }
        self.normalized
    }
    /// Inspection keeps the fixed-decimal value padded to the wider endpoint.
    fn value_text(&self, padded: bool) -> String {
        if let Some(format) = &self.field.format {
            return format.display_with_unit(self.value, &self.unit);
        }
        let width = if padded { self.columns() } else { 0 };
        let mut text = format!("{:>width$}", self.number(self.value));
        if !self.unit.is_empty() {
            text.push(' ');
            text.push_str(&self.unit);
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
        if !self.unit.is_empty() {
            let suffix = cx
                .text(&format!(" {}", self.unit), None, self.value_style)?
                .size();
            width += suffix.width();
            height = height.max(suffix.height());
        }
        self.fixed_cell_slot.set(fixed_cells.then_some(width));
        Ok(Size::new(width, height)?)
    }
    fn paint_value(&self, p: &mut Painter, enabled: bool) -> Result<(), DrawError> {
        if let Some(rect) = self.readout.get() {
            // Keep the shaped digits on the same raster phase when the font
            // has invisible, digit-width spaces and the full slot fits.
            let fixed = self.field.format.is_none()
                && self
                    .fixed_cell_slot
                    .get()
                    .is_some_and(|width| rect.width() >= width);
            let text = crate::shared::caption::fit_painted_line(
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
            let color = p.color(if enabled {
                ColorRole::OnSurface
            } else {
                ColorRole::Muted
            });
            p.with_clip(rect, |p| text.paint(p, Point::new(x, rect.y())?, color))?;
        }
        Ok(())
    }
    fn reachable(&self) -> bool {
        self.enabled
            && self.available
            && !self.faulted
            && !self.authority_blocked
            && self.spec.is_some()
    }
    fn editable(&self) -> bool {
        self.reachable()
            && self.edit_allowed
            && self.spec.as_ref().is_some_and(ParameterSpec::is_editable)
    }
    fn shows_read_only(&self) -> bool {
        self.reachable() && !self.editable()
    }
    /// The role of the filled track, the thumb and the relative control: the
    /// accent only while the value can be edited.
    fn accent(&self) -> ColorRole {
        if self.editable() {
            ColorRole::Primary
        } else if self.shows_read_only() {
            ColorRole::OnSurface
        } else {
            ColorRole::Muted
        }
    }
    /// A binding refusal is reported by the control; any other runtime error
    /// is the component's failure.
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
                self.edit = None;
                self.drag = None;
                self.key = None;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    fn begin(&mut self, cx: &mut EventContext) -> Result<bool, RuntimeError> {
        let snapshot = self.parameter.snapshot().get()?;
        let authority = self
            .parameter
            .authority_status()
            .map(|status| status.get())
            .transpose()?;
        self.authority_blocked =
            !crate::shared::control_binding::authority_allows_edit(authority.as_ref());
        self.spec = Some(self.parameter.spec()?);
        self.available = snapshot.available;
        if !self.editable() {
            return Ok(false);
        }
        self.value = snapshot.preview.unwrap_or(snapshot.base);
        if let Some(spec) = &self.spec {
            self.normalized = spec.normalize(&self.value)?.get();
        }
        self.error = None;
        self.outcome = None;
        self.edit = self.result(self.parameter.begin_edit(cx, snapshot.revision))?;
        cx.invalidate(Invalidation::Paint);
        Ok(self.edit.is_some())
    }
    /// Whether a wheel step changes the current value, before any edit
    /// begins.
    fn wheel_changes(&self, forward: bool, fine: bool) -> Result<bool, RuntimeError> {
        let snapshot = self.parameter.snapshot().get()?;
        let spec = self.parameter.spec()?;
        let value = snapshot.preview.unwrap_or(snapshot.base);
        let (target, _) = T::step(
            &spec,
            value,
            spec.normalize(&value)?.get(),
            forward,
            false,
            fine,
        )?;
        Ok(target != value)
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
            let (value, normalized) =
                T::step(spec, self.value, self.normalized, forward, page, fine)?;
            self.preview_value(cx, value, normalized)?;
        }
        Ok(())
    }
    fn preview(&mut self, cx: &mut EventContext, normalized: f32) -> Result<(), RuntimeError> {
        // Candidate derives from finite geometry; this explicit control limit is the only clamp.
        let normalized = normalized.clamp(0.0, 1.0);
        let position = NormalizedValue::try_from(normalized)?;
        if let Some(spec) = &self.spec {
            self.preview_value(cx, spec.denormalize(position), normalized)?;
        }
        Ok(())
    }
    fn preview_value(
        &mut self,
        cx: &mut EventContext,
        value: T,
        normalized: f32,
    ) -> Result<(), RuntimeError> {
        if let Some(edit) = &self.edit {
            let result = edit.update(value);
            if self.result(result)?.is_some() {
                self.normalized = normalized;
                self.value = value;
            }
        }
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    fn finish(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(edit) = self.edit.take() {
            let result = edit.commit(self.value);
            self.outcome = self.result(result)?;
        }
        self.drag = None;
        self.key = None;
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
        if self.face.is_some() || !self.field.inline && self.orientation == Orientation::Vertical {
            -point.y()
        } else {
            point.x()
        }
    }
    fn apply_pointer(&mut self, cx: &mut EventContext, point: Point) -> Result<(), RuntimeError> {
        let Some(drag) = &self.drag else {
            return Ok(());
        };
        let fine = if !T::STEPPED && cx.modifiers().shift {
            0.1
        } else {
            1.0
        };
        // Pointer positions are in the window; the track extent is local.
        let distance = (self.coordinate(point) - self.coordinate(drag.position)) / cx.view_scale();
        if distance == 0.0 {
            // No movement previews nothing, so a press and release without a
            // drag commit the starting value exactly rather than its
            // normalized round trip.
            return Ok(());
        }
        let normalized = drag.normalized + distance / self.extent.get().max(1.0) * fine;
        let before = self.value;
        // A stepped drag that stays within one step reaches the value the
        // control already shows: only the pointer's position advances, so
        // the host sees no repeated preview.
        let within_step = T::STEPPED
            && self.edit.is_some()
            && self.spec.as_ref().is_some_and(|spec| {
                NormalizedValue::try_from(normalized.clamp(0.0, 1.0))
                    .is_ok_and(|position| spec.denormalize(position) == self.value)
            });
        if within_step {
            self.normalized = normalized.clamp(0.0, 1.0);
        } else {
            // Incremental baseline avoids jumps when Shift changes during a drag.
            self.preview(cx, normalized)?;
        }
        let changed = self.value != before;
        // A press that moved a continuous value, or changed a stepped one,
        // was a drag, not half a double-click.
        if changed || !T::STEPPED {
            self.clicks.reset();
        }
        if let Some(drag) = &mut self.drag {
            drag.position = point;
            drag.normalized = self.normalized;
            drag.moved = true;
            drag.changed |= changed;
        }
        Ok(())
    }
}
impl<T: DragValue, F: DragFace> NumericControl<T, F> {
    /// Ends every pending gesture, edit and typed draft without committing.
    ///
    /// Dropping the session cancels unfinished work through the parameter's
    /// own terminal path, so the host sees a cancellation rather than a
    /// silently abandoned edit. Needs no context, for reconciliation.
    fn abandon(&mut self) {
        self.field.stop_text();
        self.edit = None;
        self.drag = None;
        self.key = None;
    }
    fn preview_default(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(spec) = &self.spec {
            let value = spec.default_value();
            self.preview_value(cx, value, spec.normalize(&value)?.get())?;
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
                    accent: self.accent(),
                    editable: enabled,
                    dragging: enabled && self.drag.is_some(),
                    hovered: enabled && self.hovered,
                },
            )?;
        }
        self.paint_value(p, enabled || self.shows_read_only())?;
        self.paint_outline(p, control)
    }

    fn paint_outline(&self, p: &mut Painter, rect: Rect) -> Result<(), DrawError> {
        if rect.is_empty() {
            return Ok(());
        }
        if self.error.is_some() || matches!(self.outcome, Some(EditOutcome::Rejected(_))) {
            p.stroke_shape(
                rect,
                rounded(p.metric(MetricRole::CornerRadius))?,
                Length::new(p.metric(if self.focused {
                    MetricRole::FocusWidth
                } else {
                    MetricRole::BorderWidth
                }))?,
                p.color(ColorRole::Error),
            )?;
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
        if command == TextCommand::BeginEdit && self.field.inline {
            return self.begin_command(cx);
        }
        if command == TextCommand::DiscardDraft && self.field.inline {
            return Ok(self.discard_command(cx));
        }
        self.field.command(cx, command)
    }
    /// [`TextCommand::DiscardDraft`]: cancels an open text mode and its edit
    /// as Escape does, whether or not the row's editor holds focus; one that
    /// holds focus returns it to the row. A resting row has no draft.
    fn discard_command(&mut self, cx: &mut EventContext) -> TextCommandOutcome {
        if !self.field.editing {
            return TextCommandOutcome::Unavailable;
        }
        let refocus = self.field.drafting() && self.field.focused;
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
        if self.field.editing || self.busy() {
            return Ok(TextCommandOutcome::Unavailable);
        }
        self.begin_text(cx)?;
        Ok(if self.field.editing {
            TextCommandOutcome::Handled
        } else {
            TextCommandOutcome::Unavailable
        })
    }
}
impl<T: DragValue, F: DragFace> Component for NumericControl<T, F> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            field,
            parameter,
            enablement,
            edit_permission,
            edit_allowed: _,
            enabled,
            orientation,
            show_value,
            decimal_places,
            unit,
            face,
            density: _,
            value_style,
            clicks: _,
            spec: _,
            value: _,
            normalized: _,
            effective_position: _,
            available: _,
            faulted: _,
            authority_blocked: _,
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
        let mut invalidation = None;
        if !parameter.snapshot().same_source(&self.parameter.snapshot()) {
            // Cancel the old parameter's edit before rebinding, so no pending
            // gesture or typed value can commit to either parameter.
            if self.busy() {
                self.cancel_pending = true;
            }
            self.abandon();
            // A click on the old parameter is not half of a double-click on
            // the new one.
            self.clicks.reset();
            self.error = None;
            self.outcome = None;
            self.parameter = parameter;
            self.spec = None;
            invalidation = Some(Invalidation::Layout);
        }
        if !self.edit_permission.same_as(&edit_permission) {
            self.edit_permission = edit_permission;
            if let Some(allowed) = self.edit_permission.fixed() {
                if !allowed {
                    self.cancel_pending |= self.busy();
                    self.abandon();
                    self.clicks.reset();
                }
                self.edit_allowed = allowed;
            }
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if !self.enablement.same_as(&enablement) {
            self.enablement = enablement;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if let Some(enabled) = self.enablement.fixed().filter(|_| enabled != self.enabled) {
            // A fixed denial applies at once; a binding is read at update.
            if !enabled {
                if self.busy() {
                    self.cancel_pending = true;
                }
                self.abandon();
            }
            self.enabled = enabled;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if value_style != self.value_style {
            self.value_style = value_style;
            if self.field.inline {
                self.field.set_style(value_style);
            }
            if self.field.inline || show_value {
                invalidation = Some(Invalidation::Layout);
            }
        }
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
            let kind = if self.face.as_ref().map(geometry) != face.as_ref().map(geometry) {
                Invalidation::Layout
            } else {
                Invalidation::Paint
            };
            if self.face.as_ref().is_some_and(F::reset_on_double_click)
                != face.as_ref().is_some_and(F::reset_on_double_click)
            {
                self.clicks.reset();
            }
            self.face = face;
            invalidation = invalidation.max(Some(kind));
        }
        let caption_changed = self.field.caption.reconcile(field.caption);
        if caption_changed
            || orientation != self.orientation
            || show_value != self.show_value
            || decimal_places != self.decimal_places
            || unit != self.unit
            || field.unit != self.field.unit
            || !NumberFormat::same_optional(&field.format, &self.field.format)
        {
            // Cloned formats share identity; new callbacks or metadata remeasure.
            self.orientation = orientation;
            self.show_value = show_value;
            self.decimal_places = decimal_places;
            self.unit = unit;
            self.field.unit = field.unit;
            self.field.format = field.format;
            invalidation = Some(Invalidation::Layout);
        }
        invalidation
    }
    fn focusable(&self) -> bool {
        // In text mode focus belongs to the row's child editor.
        self.reachable() && !self.field.drafting()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let enabled = self.enablement.read_paint(cx)?;
        let edit_allowed = self.edit_permission.read_paint(cx)?;
        if self.edit_allowed && !edit_allowed {
            self.clicks.reset();
        }
        if std::mem::take(&mut self.cancel_pending) || ((!enabled || !edit_allowed) && self.busy())
        {
            // Revocation or reconciliation rebind/denial ends any gesture, held
            // key or pointer capture without committing.
            self.input_reset();
            cx.cancel_input();
        }
        self.enabled = enabled;
        self.edit_allowed = edit_allowed;
        let snapshot = cx.read_paint(&self.parameter.snapshot())?;
        self.faulted = cx.read_paint(&self.parameter.delivery_status())? == DeliveryStatus::Faulted;
        let authority = self
            .parameter
            .authority_status()
            .map(|status| cx.read_paint(&status))
            .transpose()?;
        self.authority_blocked =
            !crate::shared::control_binding::authority_allows_edit(authority.as_ref());
        self.spec = Some(self.parameter.spec()?);
        // An installed format reserves its own width hint, so only the
        // default fixed-decimal presentation follows the endpoints' digits.
        if self.field.format.is_none()
            && (self.field.inline || self.show_value)
            && self.columns() != self.reserved_columns.get()
        {
            cx.request_layout();
        }
        self.available = snapshot.available;
        self.value = snapshot.preview.unwrap_or(snapshot.base);
        if let Some(spec) = &self.spec {
            self.normalized = spec.normalize(&self.value)?.get();
            self.effective_position =
                if self.face.is_some() && self.available && snapshot.effective != self.value {
                    spec.normalize(&snapshot.effective)
                        .ok()
                        .filter(|n| n.get() != self.normalized)
                } else {
                    None
                };
        }
        if let Some(edit) = &self.edit
            && let Some(outcome) = edit.outcome()?
        {
            self.outcome = Some(outcome);
            self.field.stop_text();
            self.edit = None;
            self.drag = None;
            self.key = None;
            cx.cancel_input();
        }
        self.focused = cx.focused();
        if self.field.inline {
            if self.edit.is_none() && self.field.editing {
                self.field.stop_text();
            }
            // A read-only value keeps the text's contrast; the control gates
            // every gesture on editability itself.
            self.field.enabled(self.reachable());
            if !self.editable() && self.field.pressed() {
                // A press armed before the parameter stopped being editable.
                self.input_reset();
                cx.cancel_input();
            }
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
        if self.field.inline {
            return self.field.measure(cx, available, &self.inline_hint(), true);
        }
        let short = cx.metric(MetricRole::ControlHeight);
        let long = cx.metric(MetricRole::ControlWidth) * 3.0;
        let gap = cx.metric(MetricRole::IconGap);
        let value = self.value_size(cx)?;
        if let Some(face) = &self.face {
            let width = face.side(cx.density());
            let height = face.rectangular_height(cx.density()).unwrap_or(width);
            return Ok(Size::new(
                width.get().max(value.width()),
                height.get()
                    + if self.show_value {
                        gap + value.height()
                    } else {
                        0.0
                    },
            )?);
        }
        Ok(if self.orientation == Orientation::Vertical {
            Size::new(
                short.max(value.width()),
                long + if self.show_value {
                    gap + value.height()
                } else {
                    0.0
                },
            )?
        } else {
            Size::new(
                long + if self.show_value {
                    gap + value.width()
                } else {
                    0.0
                },
                short.max(value.height()),
            )?
        })
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if self.field.inline {
            self.field
                .arrange(cx.measurement(), size, &self.inline_hint(), true)?;
            self.field.place(cx)?;
        } else if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        let cx = cx.measurement();
        if self.field.inline {
            self.reserved_columns.set(self.columns());
            self.control.set(self.field.track.get());
            if let Some(rect) = self.control.get() {
                let [_, _, w, h] = rect.values();
                let inset = cx.metric(MetricRole::IconSize).min(w).min(h) / 2.0;
                self.inset.set(inset);
                self.extent.set((w - 2.0 * inset).max(1.0));
            }
            return Ok(());
        }
        let value_size = self.value_size(cx)?;
        let gap = cx.metric(MetricRole::IconGap);
        let (w, h) = (size.width(), size.height());
        if let Some(face) = &self.face {
            self.density.set(cx.density());
            let above = face.readout_above();
            let slot = if self.show_value {
                (value_size.height() + gap).min(h)
            } else {
                0.0
            };
            let remaining = h - slot;
            let (face_width, face_height) = if face.rectangular_height(cx.density()).is_some() {
                (w, remaining)
            } else {
                let side = remaining.min(w);
                (side, side)
            };
            self.control.set(Some(rect(
                (w - face_width) / 2.0,
                if above { slot } else { 0.0 },
                face_width,
                face_height,
            )?));
            let width = value_size.width().min(w);
            let y = if above { 0.0 } else { (remaining + gap).min(h) };
            self.readout.set(self.show_value.then_some(rect(
                (w - width) / 2.0,
                y,
                width,
                (h - y).min(value_size.height()),
            )?));
            if self.show_value {
                self.reserved_columns.set(self.columns());
            }
            self.inset.set(0.0);
            self.extent
                .set(face.travel(self.density.get()).get().max(1.0));
            return Ok(());
        }
        let (control, value_rect) = if self.orientation == Orientation::Vertical {
            // The readout sits centered below the track.
            let remaining = (h - if self.show_value {
                value_size.height() + gap
            } else {
                0.0
            })
            .max(0.0);
            let y = (remaining + gap).min(h);
            let width = value_size.width().min(w);
            (
                rect(0.0, 0.0, w, remaining)?,
                rect(
                    (w - width) / 2.0,
                    y,
                    width,
                    (h - y).min(value_size.height()),
                )?,
            )
        } else {
            // The readout sits at the right of the track.
            let remaining = (w - if self.show_value {
                value_size.width() + gap
            } else {
                0.0
            })
            .max(0.0);
            let x = (remaining + gap).min(w);
            let height = value_size.height().min(h);
            (
                rect(0.0, 0.0, remaining, h)?,
                rect(
                    x,
                    (h - height) / 2.0,
                    (w - x).min(value_size.width()),
                    height,
                )?,
            )
        };
        self.readout.set(self.show_value.then_some(value_rect));
        if self.show_value {
            self.reserved_columns.set(self.columns());
        }
        self.control.set(Some(control));
        let [_, _, width, height] = control.values();
        let inset = cx.metric(MetricRole::IconSize).min(width).min(height) / 2.0;
        self.inset.set(inset);
        self.extent
            .set(if self.orientation == Orientation::Vertical {
                (height - 2.0 * inset).max(1.0)
            } else {
                (width - 2.0 * inset).max(1.0)
            });
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(e.kind(), PointerKind::Move | PointerKind::Leave) {
            let over = e.kind() == PointerKind::Move && !e.is_outside() && cx.pointer_inside();
            let track = over && self.hit_control(cx, e.position());
            if self.hovered != track {
                self.hovered = track;
                cx.invalidate(Invalidation::Paint);
            }
            if self.field.inline {
                self.field.set_hover(
                    cx,
                    over && (track || self.field.hit_value(cx, e.position())),
                );
            }
        }
        if self.field.inline {
            if self.field.editing {
                if let PointerKind::Scroll(delta) = e.kind()
                    && delta.y() != 0.0
                    && (cx.focused() || self.field.focused)
                    && self.field.hit_value(cx, e.position())
                {
                    self.step_text(cx, delta.y() < 0.0)?;
                    return Ok(InputOutcome::Handled);
                }
                return self.field.text_pointer(cx, e);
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
                return Ok(InputOutcome::Handled);
            }
            if self.editable()
                && self.edit.is_none()
                && self.field.hit_value(cx, e.position())
                && e.kind() == PointerKind::Press(PointerButton::Primary)
            {
                self.field.press(cx, e.position())?;
                return Ok(InputOutcome::Handled);
            }
        }
        match e.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.edit.is_none() && self.key.is_none() =>
            {
                if !self.editable() || !self.hit_control(cx, e.position()) {
                    return Ok(InputOutcome::Ignored);
                }
                if self.face.as_ref().is_some_and(F::reset_on_double_click) {
                    let double = self
                        .clicks
                        .press(cx.now(), e.position(), PointerButton::Primary)
                        > 1;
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
                if self.face.is_none()
                    && !cx.modifiers().shift
                    && let Some(local) = cx.to_local(e.position())
                    && let Some(control) = self.control.get()
                {
                    let [left, top, _, h] = control.values();
                    let value = if !self.field.inline && self.orientation == Orientation::Vertical {
                        (top + h - self.inset.get() - local.y()) / self.extent.get()
                    } else {
                        (local.x() - left - self.inset.get()) / self.extent.get()
                    };
                    self.preview(cx, value)?;
                }
                if self.edit.is_some() {
                    self.drag = Some(Drag {
                        position: e.position(),
                        normalized: self.normalized,
                        moved: false,
                        changed: false,
                    });
                }
            }
            PointerKind::Scroll(delta) if delta.y() != 0.0 && cx.focused() && self.editable() => {
                if !self.hit_control(cx, e.position())
                    && !(self.field.inline && self.field.hit_value(cx, e.position()))
                {
                    return Ok(InputOutcome::Ignored);
                }
                // A wheel event is one complete edit. Never steal an existing
                // pointer/key gesture or leave a session waiting for a release.
                let fine = cx.modifiers().shift;
                let forward = delta.y() < 0.0;
                // A step that would leave the value as it is, as at an endpoint,
                // starts no edit, so the host records nothing for it.
                if self.edit.is_none() && self.wheel_changes(forward, fine)? && self.begin(cx)? {
                    self.preview_step(cx, forward, false, fine)?;
                    self.finish(cx)?;
                }
            }
            PointerKind::Move if self.drag.is_some() => self.apply_pointer(cx, e.position())?,
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                if !e.is_outside() {
                    self.apply_pointer(cx, e.position())?;
                }
                if self.face.is_some()
                    && self
                        .drag
                        .as_ref()
                        .is_some_and(|d| !if T::STEPPED { d.changed } else { d.moved })
                {
                    // A relative control press that did not move a continuous value, or
                    // did not change a stepped one, records no edit: the
                    // edit is cancelled, so a click alone, a stepped drag
                    // that stayed within one step and a double-click's first
                    // press leave the host's history as it was.
                    self.edit = None;
                    self.drag = None;
                    cx.release_pointer();
                    cx.invalidate(Invalidation::Paint);
                } else {
                    self.finish(cx)?;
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
        k: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = k.control_key(e);
        // A read-only control is focused to be read; its keys stay with the
        // enclosing commands.
        if self.shows_read_only() {
            return Ok(InputOutcome::Ignored);
        }
        if self.field.inline && self.field.editing {
            let drafting = self.field.drafting();
            if control == KeyCode::Escape && e.transition == KeyTransition::Pressed {
                self.input_reset();
                cx.release_pointer();
                if drafting {
                    cx.request_focus();
                }
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Handled);
            }
            if control == KeyCode::Enter
                && e.transition == KeyTransition::Pressed
                && !self.field.composing()
            {
                self.commit_text(cx)?;
                if drafting && !self.field.editing {
                    cx.request_focus();
                }
                return Ok(InputOutcome::Handled);
            }
            if matches!(control, KeyCode::ArrowUp | KeyCode::ArrowDown)
                && matches!(
                    e.transition,
                    KeyTransition::Pressed | KeyTransition::Repeated
                )
            {
                if !crate::shared::keys::steps_with(k.chord_modifiers(e)) {
                    return Ok(InputOutcome::Ignored);
                }
                self.step_text(cx, control == KeyCode::ArrowUp)?;
                return Ok(InputOutcome::Handled);
            }
            return self.field.key(cx, KeyEvent { code: control, ..e });
        }
        if self.field.inline
            && !self.field.pressed()
            && k.chord_modifiers(e) == Modifiers::default()
            && matches!(control, KeyCode::Enter | KeyCode::F2)
            && e.transition == KeyTransition::Pressed
        {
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
        if !matches!(
            control,
            KeyCode::ArrowLeft
                | KeyCode::ArrowRight
                | KeyCode::ArrowUp
                | KeyCode::ArrowDown
                | KeyCode::PageUp
                | KeyCode::PageDown
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::Backspace
        ) {
            return Ok(InputOutcome::Ignored);
        }
        if self.drag.is_some() {
            return Ok(InputOutcome::Handled);
        }
        match e.transition {
            // Control, Alt and Super chords are left to command bindings.
            KeyTransition::Pressed
                if self.key.is_none() && !crate::shared::keys::steps_with(k.modifiers()) =>
            {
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
        match control {
            KeyCode::Home => self.preview(cx, 0.0)?,
            KeyCode::End => self.preview(cx, 1.0)?,
            KeyCode::Backspace => self.preview_default(cx)?,
            KeyCode::PageUp => self.preview_step(cx, true, true, fine)?,
            KeyCode::PageDown => self.preview_step(cx, false, true, fine)?,
            KeyCode::ArrowLeft | KeyCode::ArrowDown => self.preview_step(cx, false, false, fine)?,
            _ => self.preview_step(cx, true, false, fine)?,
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
        self.edit = None;
        self.drag = None;
        self.key = None;
        self.focused = false;
        self.hovered = false;
        self.clicks.reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let enabled = self.editable();
        if self.field.inline {
            // Permission can change without another pointer event.
            self.field.paint_with_hover(p, enabled)?;
        }
        let active = p.color(self.accent());
        let neutral = p.color(ColorRole::Outline);
        let n = self.position();
        let Some(control) = self.control.get() else {
            return Ok(());
        };
        if self.face.is_some() {
            return self.paint_face(p, control, enabled);
        }
        let [x, y, width, height] = control.values();
        let vertical = !self.field.inline && self.orientation == Orientation::Vertical;
        let (short, long) = if vertical {
            (width, height)
        } else {
            (height, width)
        };
        let diameter = p.metric(MetricRole::IconSize).min(short).min(long);
        if enabled && self.hovered && !self.field.inline {
            let hover = if vertical {
                Rect::new(x + (width - diameter) / 2.0, y, diameter, height)?
            } else {
                Rect::new(x, y + (height - diameter) / 2.0, width, diameter)?
            };
            p.fill_shape(
                hover,
                rounded(p.metric(MetricRole::CornerRadius))?,
                p.color(ColorRole::SurfaceHover),
            )?;
        }
        let inset = diameter / 2.0;
        let extent = (long - diameter).max(0.0);
        let pos = inset + extent * if vertical { 1.0 - n } else { n };
        let thickness = (p.metric(MetricRole::BorderWidth) * 2.0).min(short);
        let rect = if vertical {
            Rect::new(x + (short - thickness) / 2.0, y + inset, thickness, extent)?
        } else {
            Rect::new(x + inset, y + (short - thickness) / 2.0, extent, thickness)?
        };
        let shape = rounded(p.metric(MetricRole::CornerRadius))?;
        p.fill_shape(rect, shape, neutral)?;
        let fill = if vertical {
            Rect::new(
                x + (short - thickness) / 2.0,
                y + pos,
                thickness,
                extent * n,
            )?
        } else {
            Rect::new(
                x + inset,
                y + (short - thickness) / 2.0,
                extent * n,
                thickness,
            )?
        };
        p.fill_shape(fill, shape, active)?;
        let breadth = diameter * 0.65;
        // Keep the full drag span and the same thumb center at both endpoints.
        // Reserve the outline even at rest. Tiny tracks keep half the thumb.
        let focus = p.metric(MetricRole::FocusWidth);
        let clearance = if focus > 0.0 {
            focus + Painter::FOCUS_CONTRAST_WIDTH
        } else {
            0.0
        };
        let radius = (inset - clearance).max(inset * 0.5);
        let thumb = if vertical {
            Rect::new(
                x + (short - breadth) / 2.0,
                y + pos - radius,
                breadth,
                2.0 * radius,
            )?
        } else {
            Rect::new(
                x + pos - radius,
                y + (short - breadth) / 2.0,
                2.0 * radius,
                breadth,
            )?
        };
        p.fill_shape(thumb, shape, active)?;
        self.paint_value(p, enabled || self.shows_read_only())?;
        // A separate readout is outside the slider's pointer target. Keep
        // both focus and validation strokes off its text, as for drag faces.
        let rect = if self.field.inline {
            Rect::from_size(size)
        } else {
            control
        };
        self.paint_outline(p, rect)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        if self.field.inline {
            self.field.inspect(&mut d);
        }
        d.validation.interactive = self.editable();
        d.properties.insert("value".into(), T::inspect(self.value));
        d.properties.insert(
            "normalized".into(),
            InspectValue::Number(self.position().into()),
        );
        if !self.field.inline && self.show_value {
            d.properties
                .insert("readout".into(), InspectValue::Text(self.value_text(true)));
        }
        d.properties
            .insert("editing".into(), InspectValue::Bool(self.edit.is_some()));
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.reachable()));
        d.properties
            .insert("editable".into(), InspectValue::Bool(self.editable()));
        d.properties.insert(
            "read_only".into(),
            InspectValue::Bool(self.shows_read_only()),
        );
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
        d.semantics = Some(
            Semantics::new(SemanticRole::Slider)
                .name(name)
                .value(SemanticValue::Number {
                    value: T::semantic(self.value),
                    minimum: self
                        .spec
                        .as_ref()
                        .map(|spec| T::semantic(T::bounds(spec).0)),
                    maximum: self
                        .spec
                        .as_ref()
                        .map(|spec| T::semantic(T::bounds(spec).1)),
                })
                .invalid(
                    self.error.is_some()
                        || (self.field.inline && self.field.error.is_some())
                        || matches!(self.outcome, Some(EditOutcome::Rejected(_))),
                )
                .read_only(self.shows_read_only())
                .disabled(!self.reachable())
                .actions(self.editable().then_some(()).into_iter().flat_map(|()| {
                    [
                        SemanticAction::SetValue,
                        SemanticAction::Increment,
                        SemanticAction::Decrement,
                    ]
                })),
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
        /// Control, Alt and Super chords of these keys, including Up/Down while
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
            /// Displays editable preview/base; remote proposals remain visible with
            /// input disabled while authority is pending, unknown or disconnected.
            /// Effective overlays are separate read-only data for custom displays.
            pub fn new(parameter: Parameter<$value> $(, $face:$f)?) -> Self {
                Self(NumericControl::new(parameter, $inline, $shape))
            }
            /// Sets an optional literal unit, empty by default, without changing
            /// canonical values or the parameter mapping. Sliders append it to an
            /// enabled readout; inline rows show it after the value.
            /// For a separate readout use `show_value(true)`.
            pub fn unit(mut self, unit: impl Into<String>) -> Self {
                let unit = unit.into();
                self.0.field.unit = unit.clone();
                self.0.unit = unit;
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
                self.0.edit_permission = self.0.edit_permission.and(permission);
                if let Some(allowed) = self.0.edit_permission.fixed() {
                    self.0.edit_allowed = allowed;
                }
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
                self.0.enablement = self.0.enablement.clone().and(permission);
                if let Some(enabled) = self.0.enablement.fixed() {
                    self.0.enabled = enabled;
                }
                self
            }
        }
        impl $(<$t: DragValue,$f:DragFace>)? Component for $name $(<$t,$f>)? {
            fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
                self.0.reconcile(next.0)
            }
            fn cursor(&self, point: Point) -> Option<CursorIcon> {
                if self.0.field.drafting() {
                    return None;
                }
                if self.0.face.is_some()
                    && self.0.editable()
                    && self.0.control.get().is_none_or(|c| c.contains(point))
                {
                    return Some(CursorIcon::ResizeVertical);
                }
                if self.0.field.inline && self.0.editable() && self.0.field.local_value(point) {
                    Some(if self.0.field.editing {
                        CursorIcon::Text
                    } else {
                        CursorIcon::ResizeHorizontal
                    })
                } else {
                    None
                }
            }
            fn text_input_state(&self) -> Option<TextInputState> {
                self.0.field.input_state()
            }
            fn text_input(
                &mut self,
                cx: &mut EventContext,
                text: &str,
            ) -> Result<(), RuntimeError> {
                if self.0.field.inline && !self.0.field.editing {
                    return self.0.typed_begin(cx, text);
                }
                self.0.field.text(cx, text)
            }
            fn text_preedit(
                &mut self,
                cx: &mut EventContext,
                text: &TextPreedit,
            ) -> Result<(), RuntimeError> {
                self.0.field.preedit(cx, text)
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
                if self.0.field.drafting() {
                    // The keys the row's editor leaves to it, answered in the
                    // text phase so capture bindings never take them.
                    let handled = self
                        .0
                        .keyboard_event(cx, input.editing_event(transition), k)?
                        == InputOutcome::Handled;
                    return Ok(if handled {
                        TextKeyOutcome::Handled
                    } else {
                        TextKeyOutcome::Ignored
                    });
                }
                if !self.0.field.editing {
                    return Ok(TextKeyOutcome::NotAnEditor);
                }
                let handled = self
                    .0
                    .keyboard_event(cx, input.editing_event(transition), k)?
                    == InputOutcome::Handled;
                Ok(self.0.field.text_key(cx, input, transition, handled))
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
                if self.0.field.drafting() {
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
                if !within && self.0.field.drafting() {
                    self.cancel_input(cx);
                }
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                self.0.paint(p)
            }
            fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
                if !hovered {
                    if self.0.hovered {
                        self.0.hovered = false;
                        cx.invalidate(Invalidation::Paint);
                    }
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
            /// Sets fixed fractional digits, from 0 through
            /// [`NumberInputError::MAX_PRECISION`](crate::NumberInputError::MAX_PRECISION);
            /// the default is 2. Rounding affects presentation only; negative zero
            /// displays as zero. The number inputs take the same setting under
            /// the same name and limit. A stepped control shows whole numbers and
            /// has no such setting.
            ///
            /// # Errors
            /// Returns [`NumberInputError::InvalidPrecision`](crate::NumberInputError::InvalidPrecision)
            /// above the limit.
            pub fn decimal_places(mut self, places: u8) -> Result<Self, crate::NumberInputError> {
                if places > crate::NumberInputError::MAX_PRECISION {
                    return Err(crate::NumberInputError::InvalidPrecision(places));
                }
                self.0.decimal_places = places;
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
            /// right edge. [`decimal_places`](Self::decimal_places) is ignored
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
numeric_widget!(DragControl<T,F>,T,false,Some(face); face,"A parameter edited by relative vertical dragging on a custom face.\nA primary press starts an edit without jumping. An unmoved release cancels\nit. Shift divides continuous drag sensitivity by ten. For stepped integers\nmovement accumulates across events, and release cancels if the value never\nchanged. Arrows and wheel move one step, Page keys a tenth of the steps\n(at least one), and Shift has no effect on integers. Double-click reset is\nopt-in through [`DragFace::reset_on_double_click`].\n\n```\n# use pert_ui_widgets as pert_ui;\nuse pert_ui::{ColorRole, Density, DragControl, DragFace, DragFaceState,\n    DrawError, Element, Length, Painter, ParameterId, ParameterSpec, Rect,\n    Runtime, Viewport};\n\n#[derive(PartialEq)]\nstruct Fill;\nimpl DragFace for Fill {\n    fn side(&self, _: Density) -> Length { Length::from(32) }\n    fn travel(&self, _: Density) -> Length { Length::from(150) }\n    fn paint(&self, p: &mut Painter, s: DragFaceState) -> Result<(), DrawError> {\n        let r = s.bounds;\n        p.fill_rect(r, p.color(ColorRole::SurfaceContainer));\n        p.fill_rect(Rect::new(r.x(), r.y(), r.width() * s.position, r.height())?,\n                    p.color(s.accent));\n        Ok(())\n    }\n}\nlet mut ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());\nui.set_viewport(Viewport::new(120.0, 100.0, 1.0)?)?;\nlet (amount, _host) = ui.parameter(ParameterId::new(1, 1, \"amount\")?,\n    ParameterSpec::new(\"Amount\", 0.0, 1.0, 0.5)?)?;\nui.mount_tree(Element::new(\"amount\", DragControl::new(amount, Fill)))?;\nui.flush(std::time::Duration::ZERO)?;\nui.paint()?;\nassert_eq!(ui.inspect().components[0].key, \"amount\");\n# Ok::<(), Box<dyn std::error::Error>>(())\n```\n");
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
