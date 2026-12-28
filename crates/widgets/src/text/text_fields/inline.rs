//! Shared inline numeric presentation and an embedded, retained text editor.
use super::draft::DraftSlot;
use super::{
    draft::DraftAlign,
    editor::{Editor, check_text},
    keys::unhandled_text_key,
    normalize::EntryError,
};
use crate::shared::caption::offered_width;
use crate::shared::chrome::control_shape;
use crate::shared::{chrome::field_frame, support::rect};
use crate::*;
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy)]
struct Press {
    start: Point,
    last: Point,
    dragged: bool,
}
/// What an arrangement placed the value and its unit for.
struct Settled {
    display: String,
    unit: String,
    editing: bool,
}
/// The value and its unit, ready to paint at their places.
struct Placed {
    unit: Option<(TextLayout, Point)>,
    value: Option<(TextLayout, Point, Rect)>,
}
pub(crate) struct InlineField<T> {
    /// The resting draft store, and for a plain field its framed editor.
    pub(super) editor: Editor<Option<T>>,
    /// An inline row's text mode: a child `DraftEditor`, mounted through the
    /// public contract. Absent for a plain field.
    draft_slot: Option<DraftSlot<T>>,
    pub(crate) inline: bool,
    pub(crate) editing: bool,
    /// The caption before the value, from the owner's `label` builder.
    pub(crate) caption: crate::Caption,
    pub(crate) unit: String,
    pub(crate) format: Option<NumberFormat<T>>,
    pub(crate) display: String,
    pub(crate) suffix: String,
    pub(crate) focused: bool,
    pub(crate) error: Option<EntryError>,
    slot: Cell<Option<Rect>>,
    /// Where the value shows at rest, which is more than its slot for a long
    /// one.
    value_area: Cell<Option<Rect>>,
    /// What the value shows when it was shortened.
    value_shown: RefCell<Option<String>>,
    /// The texts the last arrangement placed, absent before the first.
    settled: RefCell<Option<Settled>>,
    label_area: Cell<Option<Rect>>,
    /// The caption as arranged, shortened when its area is too narrow.
    label_text: RefCell<Option<TextLayout>>,
    baseline: Cell<f32>,
    pub(crate) track: Cell<Option<Rect>>,
    press: Option<Press>,
    pub(crate) stepper: bool,
    buttons: Cell<Option<(Rect, Rect)>>,
    pub(crate) pressed_button: Option<bool>,
    hovered: bool,
    hovered_button: Option<bool>,
}
impl<T: Copy + PartialEq + 'static> InlineField<T> {
    pub(crate) fn set_hover(&mut self, cx: &mut EventContext, hovered: bool) {
        let hovered = hovered && self.editor.enabled;
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.invalidate(Invalidation::Paint);
        }
        if !hovered {
            self.set_button_hover(cx, None);
        }
    }
    pub(crate) fn set_button_hover(&mut self, cx: &mut EventContext, button: Option<bool>) {
        if self.hovered_button != button {
            self.hovered_button = button;
            cx.invalidate(Invalidation::Paint);
        }
    }
    /// Creates the shared field. An inline field embeds its editor in the
    /// value slot and rests without an active caret; a plain field keeps the
    /// ordinary framed editor.
    pub(crate) fn new(inline: bool) -> Self {
        let mut editor = Editor::new(None, false);
        if inline {
            editor.embedded = true;
            editor.active = false;
            editor.style = TextStyle::Monospace;
        }
        Self {
            editor,
            draft_slot: inline.then(|| DraftSlot::new(TextStyle::Monospace, DraftAlign::End)),
            inline,
            editing: false,
            caption: crate::Caption::new(""),
            unit: String::new(),
            format: None,
            display: String::new(),
            suffix: String::new(),
            focused: false,
            error: None,
            slot: Cell::new(None),
            value_area: Cell::new(None),
            value_shown: RefCell::default(),
            settled: RefCell::default(),
            label_area: Cell::new(None),
            label_text: RefCell::new(None),
            baseline: Cell::new(0.0),
            track: Cell::new(None),
            press: None,
            stepper: false,
            buttons: Cell::new(None),
            pressed_button: None,
            hovered: false,
            hovered_button: None,
        }
    }
    /// Trailing space reserved for the step buttons, including the gap between
    /// them and the one before them.
    fn stepper_width(&self, cx: &MeasureContext<'_>) -> f32 {
        if self.stepper {
            2.0 * (cx.metric(MetricRole::IconSize) + cx.metric(MetricRole::IconGap))
        } else {
            0.0
        }
    }
    /// Makes text mode read-only: selection and copy stay available.
    pub(crate) fn set_read_only(&mut self) {
        self.editor.read_only = true;
    }
    /// Makes an open text mode read-only, or editable again, without ending
    /// it, as its owner's effective editability changes: the draft,
    /// selection and undo history stay. Without text mode it does nothing.
    pub(crate) fn set_text_read_only(&self, read_only: bool) {
        if let Some(slot) = &self.draft_slot {
            slot.draft.set_read_only(read_only);
        }
    }
    /// Overrides the value typography.
    pub(crate) fn set_style(&mut self, style: TextStyle) {
        self.editor.style = style;
        if let Some(slot) = &mut self.draft_slot {
            slot.set_style(style);
        }
    }
    /// Whether text mode runs in the child editor right now.
    pub(crate) fn drafting(&self) -> bool {
        self.editing && self.draft_slot.is_some()
    }
    /// The exact value the current draft stands for, if it still does.
    pub(crate) fn payload(&self) -> Option<T> {
        match &self.draft_slot {
            Some(slot) if self.editing => slot.draft.payload(),
            _ => self.editor.payload,
        }
    }
    /// The current draft text: the child editor's in text mode, otherwise the
    /// resting store's.
    pub(crate) fn draft_text(&self) -> String {
        match &self.draft_slot {
            Some(slot) if self.editing => slot.draft.text(),
            _ => self.editor.text.clone(),
        }
    }
    /// Whether the child editor, mounted under `key`, is shown.
    pub(crate) fn child_visible(&self, key: &str) -> bool {
        self.draft_slot
            .as_ref()
            .is_none_or(|slot| slot.child_visible(key))
    }
    /// Places the child editor in the value slot the last arrangement chose.
    pub(crate) fn place(&self, cx: &mut ArrangeContext<'_>) -> Result<(), RuntimeError> {
        match (&self.draft_slot, self.editor.area.get()) {
            (Some(slot), Some(area)) => slot.arrange(cx, area),
            _ => Ok(()),
        }
    }
    /// Which step button contains a window-coordinate point: `Some(true)` for
    /// plus, `Some(false)` for minus.
    pub(crate) fn hit_button(&self, cx: &EventContext, point: Point) -> Option<bool> {
        let (minus, plus) = self.buttons.get()?;
        let local = cx.to_local(point).unwrap_or(point);
        if plus.contains(local) {
            Some(true)
        } else if minus.contains(local) {
            Some(false)
        } else {
            None
        }
    }
    /// Checks a text and unit the field would show without a format, without
    /// changing anything: the check [`Self::display_value`] applies. It is
    /// pure, so an owner can refuse text before it commits it, and a
    /// reconcile can refuse fixed text at adoption.
    pub(crate) fn check_display(&self, display: &str, unit: &str) -> Result<(), TextEditError> {
        check_text(display, self.editor.multi)?;
        check_text(unit, self.editor.multi)
    }
    pub(crate) fn display_value(&mut self, value: T, fallback: String) -> Result<(), RuntimeError> {
        let (display, unit) = self
            .format
            .as_ref()
            .map_or((fallback, None), |f| f.display_parts(value));
        let suffix = unit.unwrap_or_else(|| self.unit.clone());
        self.editor.validate(&display)?;
        self.editor.validate(&suffix)?;
        if let Some(unit) = self.format.as_ref().and_then(|f| f.edit_unit.as_ref()) {
            self.editor.validate(unit)?;
        }
        self.display = display;
        self.suffix = suffix;
        Ok(())
    }
    fn unit_text(&self) -> &str {
        if self.editing
            && let Some(unit) = self.format.as_ref().and_then(|f| f.edit_unit.as_deref())
        {
            return unit;
        }
        &self.suffix
    }
    pub(crate) fn editing_text(&self, value: T, fallback: String) -> String {
        self.format.as_ref().map_or(fallback, |f| (f.edit)(value))
    }
    pub(crate) fn parse(
        &self,
        fallback: impl FnOnce(&str) -> Result<T, NumberInputError>,
    ) -> Result<T, NumberInputError> {
        if let Some(value) = self.payload() {
            return Ok(value);
        }
        let text = self.draft_text();
        self.format
            .as_ref()
            .map_or_else(|| fallback(&text), |f| (f.parse)(&text))
    }
    pub(crate) fn accepts_typed_start(&self, text: &str, decimal: bool) -> bool {
        let Some(first) = text.chars().next() else {
            return false;
        };
        if first.is_ascii_digit() || matches!(first, '+' | '-') {
            return true;
        }
        if let Some(format) = &self.format {
            if format.unicode_minus && first == '\u{2212}' {
                return true;
            }
            if decimal && format.decimal_separator == Some(first) {
                return true;
            }
        }
        decimal && matches!(first, '.' | ',')
    }
    pub(crate) fn validate_typed_text(
        &self,
        cx: &EventContext,
        typed: &str,
    ) -> Result<bool, RuntimeError> {
        if typed.is_empty() || self.editor.validate(typed).is_err() {
            return Ok(false);
        }
        match cx.text(typed, None, self.editor.style) {
            Ok(_) => Ok(true),
            Err(RuntimeError::Text(TextError::TooLarge(_))) => Ok(false),
            Err(error) => Err(error),
        }
    }
    pub(crate) fn begin_typed_text(
        &mut self,
        cx: &mut EventContext,
        value: T,
        fallback: String,
        typed: &str,
    ) -> Result<bool, RuntimeError> {
        if !self.validate_typed_text(cx, typed)? {
            return Ok(false);
        }
        self.begin_text(cx, value, fallback)?;
        let result = if let Some(slot) = &self.draft_slot {
            slot.draft.replace(cx, typed, None).map(|_| ())
        } else {
            self.editor.insert(cx, typed).map(|_| ())
        };
        if let Err(error) = result {
            self.stop_text();
            return Err(error);
        }
        Ok(true)
    }
    pub(crate) fn begin_text(
        &mut self,
        cx: &mut EventContext,
        value: T,
        fallback: String,
    ) -> Result<(), RuntimeError> {
        let text = self.editing_text(value, fallback);
        self.editor.validate(&text)?;
        let layout = cx.text(&text, None, self.editor.style)?;
        let edit_unit = self
            .format
            .as_ref()
            .and_then(|f| f.edit_unit.as_deref())
            .unwrap_or(&self.suffix);
        self.editor.validate(edit_unit)?;
        cx.text(edit_unit, None, self.editor.style)?;
        if let Some(slot) = &self.draft_slot {
            slot.begin(cx, &text, Some(value), self.editor.read_only)?;
            self.editing = true;
            self.error = None;
            self.press = None;
            return Ok(());
        }
        self.editor.sync_text(text);
        self.editor.payload = Some(value);
        self.editor
            .selection
            .set(TextSelection::snapped(&layout, 0, self.editor.text.len()));
        self.editor.active = true;
        self.editor.focused = cx.focused();
        self.editing = true;
        self.error = None;
        self.press = None;
        self.editor.changed(cx);
        Ok(())
    }
    pub(crate) fn stop_text(&mut self) {
        if let Some(slot) = &self.draft_slot {
            slot.end(None);
        }
        self.editing = false;
        self.editor.active = !self.inline;
        self.editor.reset();
        self.press = None;
        self.error = None;
    }
    /// The caption's plain text, empty without one.
    pub(crate) fn label(&self) -> &str {
        self.caption.text()
    }
    pub(crate) fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // A bound caption is read here and subscribes the owner to it.
        if self.caption.update(cx)? {
            cx.request_layout();
        }
        if let Some(slot) = &mut self.draft_slot {
            slot.update(cx);
            // The session can end inside the editor, such as on unmount.
            if self.editing && !slot.is_active() {
                self.editing = false;
            }
            self.focused = cx.focus_within();
            if self.outdated() {
                cx.request_layout();
            }
            return Ok(());
        }
        self.focused = cx.focused();
        self.editor.update(cx)
    }
    /// Whether the texts need another arrangement. A value in which only digits
    /// changed keeps its place, as digits share one width, so a live value does
    /// not lay out again.
    fn outdated(&self) -> bool {
        let digits_only = |a: &str, b: &str| {
            a.len() == b.len()
                && a.bytes()
                    .zip(b.bytes())
                    .all(|(a, b)| a == b || (a.is_ascii_digit() && b.is_ascii_digit()))
        };
        self.settled.borrow().as_ref().is_some_and(|settled| {
            !digits_only(&settled.display, &self.display)
                || settled.unit != self.unit_text()
                || settled.editing != self.editing
        })
    }
    pub(crate) fn enabled(&mut self, enabled: bool) {
        self.editor.enabled = enabled;
    }
    pub(crate) fn input_state(&self) -> Option<TextInputState> {
        if self.draft_slot.is_some() {
            return None;
        }
        self.editor.input_state()
    }
    pub(crate) fn text(&mut self, cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        if self.editing && self.draft_slot.is_none() {
            self.editor.insert(cx, text)?;
        }
        Ok(())
    }
    pub(crate) fn preedit(
        &mut self,
        cx: &mut EventContext,
        text: &TextPreedit,
    ) -> Result<(), RuntimeError> {
        if self.editing && self.draft_slot.is_none() {
            self.editor.compose(cx, text)?;
        }
        Ok(())
    }
    pub(crate) fn can_step_text(&self) -> bool {
        match &self.draft_slot {
            // A wheel step must not replace a composition or a selection drag.
            Some(slot) => !slot.draft.busy(),
            None => self.editor.preedit.is_none() && !self.editor.dragging,
        }
    }
    pub(crate) fn replace_value(
        &mut self,
        cx: &mut EventContext,
        value: T,
        fallback: String,
    ) -> Result<(), RuntimeError> {
        if let Some(slot) = self.draft_slot.as_ref().filter(|_| self.editing) {
            let text = self.editing_text(value, fallback);
            return slot.draft.replace(cx, &text, Some(value)).map(|_| ());
        }
        self.editor
            .replace_with_payload(
                cx,
                0..self.editor.text.len(),
                &self.editing_text(value, fallback),
                true,
                Some(value),
            )
            .map(|_| ())
    }
    pub(crate) fn prepare_display(
        &mut self,
        cx: &EventContext,
        value: T,
        fallback: String,
    ) -> Result<(), RuntimeError> {
        self.display_value(value, fallback)?;
        cx.text(&self.display, None, self.editor.style)?;
        cx.text(&self.suffix, None, self.editor.style)?;
        Ok(())
    }
    pub(crate) fn composing(&self) -> bool {
        self.draft_slot.is_none() && self.editor.preedit.is_some()
    }
    pub(crate) fn key(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.draft_slot.is_some() {
            return Ok(InputOutcome::Ignored);
        }
        self.editor.key(cx, e)
    }
    /// A clipboard command on the text-mode draft; outside text mode the field
    /// is not an editor.
    pub(crate) fn command(
        &mut self,
        cx: &mut EventContext,
        command: TextCommand,
    ) -> Result<TextCommandOutcome, RuntimeError> {
        // The child editor answers for itself; the runtime passes a command
        // sent to the row on to it while it holds focus.
        if !self.editing || self.draft_slot.is_some() {
            return Ok(TextCommandOutcome::NotAnEditor);
        }
        self.editor.command(cx, command)
    }
    /// Answers a text-phase key while in text mode, as the standard editors
    /// do: `handled` is whether the row consumed the key, and an unconsumed
    /// character key without a command modifier is left for text insertion.
    /// Outside text mode the field is not an editor.
    pub(crate) fn text_key(
        &self,
        cx: &EventContext,
        input: CommandKeyInput,
        transition: KeyTransition,
        handled: bool,
    ) -> TextKeyOutcome {
        if handled {
            return TextKeyOutcome::Handled;
        }
        unhandled_text_key(cx, input, transition)
    }
    pub(crate) fn text_pointer(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.draft_slot.is_some() {
            // The child editor takes presses on the value itself; a press on
            // the caption, unit or padding stops at the row while it types.
            return Ok(if matches!(e.kind(), PointerKind::Scroll(_)) {
                InputOutcome::Ignored
            } else {
                InputOutcome::Handled
            });
        }
        self.editor.pointer(cx, e)
    }
    pub(crate) fn hint(&self, fallback: &str) -> String {
        self.format.as_ref().map_or_else(
            || {
                if self.unit.is_empty() {
                    fallback.into()
                } else {
                    format!("{fallback} {}", self.unit)
                }
            },
            |f| f.hint.clone(),
        )
    }
    pub(crate) fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
        hint: &str,
        track: bool,
    ) -> Result<Size, RuntimeError> {
        self.editor.validate(self.label())?;
        self.editor.validate(hint)?;
        let label = cx
            .rich_text(&self.caption.display(), None, TextStyle::Caption)?
            .size();
        let value = cx.text(hint, None, self.editor.style)?.size();
        let slot = self.slot_width(cx, value.width())?;
        let gap = cx.metric(MetricRole::IconGap);
        let padding = cx.metric(MetricRole::ControlPaddingX) * 0.5;
        let has_caption = !self.label().is_empty() || label.width() > 0.0;
        let width = 2.0 * padding
            + slot
            + if !has_caption {
                0.0
            } else {
                label.width() + gap
            }
            + if track {
                cx.metric(MetricRole::ControlWidth) + gap
            } else {
                0.0
            }
            + self.stepper_width(cx);
        Size::new(
            offered_width(width, available),
            crate::ControlBox::new(cx, crate::ControlBoxKind::Inline)
                .height(label.height().max(value.height())),
        )
        .map_err(Into::into)
    }
    pub(crate) fn arrange(
        &self,
        cx: &MeasureContext<'_>,
        size: Size,
        hint: &str,
        track: bool,
    ) -> Result<(), RuntimeError> {
        let pad = (cx.metric(MetricRole::ControlPaddingX) * 0.5).min(size.width() * 0.5);
        let gap = cx.metric(MetricRole::IconGap);
        let label = cx
            .rich_text(&self.caption.display(), None, TextStyle::Caption)?
            .size();
        let has_caption = !self.label().is_empty() || label.width() > 0.0;
        let value = cx.text(hint, None, self.editor.style)?.size();
        let caption_line = cx.text("Mg", None, TextStyle::Caption)?;
        let value_line = cx.text("Mg", None, self.editor.style)?;
        let (caption_above, caption_below) = caption_line.first_line_box().unwrap_or((0.0, 0.0));
        let (value_above, value_below) = value_line.first_line_box().unwrap_or((0.0, 0.0));
        let above = caption_above.max(value_above);
        let below = caption_below.max(value_below);
        self.baseline
            .set((size.height() - above - below).max(0.0) / 2.0 + above);
        let stepper = self
            .stepper_width(cx)
            .min((size.width() - 2.0 * pad).max(0.0));
        let available = (size.width() - 2.0 * pad - stepper).max(0.0);
        if self.stepper {
            self.buttons.set(stepper_buttons(cx, size, pad, gap)?);
        } else {
            self.buttons.set(None);
        }
        let vw = self.slot_width(cx, value.width())?.min(available);
        let rest = (available - vw - if !has_caption && !track { 0.0 } else { gap }).max(0.0);
        let mut lw = 0.0;
        let mut label_text = None;
        if has_caption {
            let text = self.caption.fit(cx, rest, TextStyle::Caption)?;
            // Without room for even an ellipsis, only the value shows.
            if text.size().width() <= rest + 0.5 || self.caption.as_plain().is_none() {
                lw = text.size().width().min(rest);
                label_text = Some(text);
            }
        }
        self.label_text.replace(label_text);
        self.label_area
            .set(Some(rect(pad, 0.0, lw, size.height())?));
        let left = pad
            + lw
            + if lw > 0.0 {
                gap.min((available - lw).max(0.0))
            } else {
                0.0
            };
        let slot_x = (size.width() - pad - stepper - vw).max(pad);
        self.track.set(
            track
                .then(|| {
                    rect(
                        left.min(slot_x),
                        0.0,
                        (slot_x - left - gap).max(0.0),
                        size.height(),
                    )
                })
                .transpose()?,
        );
        self.slot.set(Some(rect(slot_x, 0.0, vw, size.height())?));
        let style = self.editor.style;
        self.settle(
            size,
            gap,
            cx.metric(MetricRole::IconSize),
            |text, width| -> Result<_, RuntimeError> {
                Ok(match width {
                    None => (cx.text(text, None, style)?, None),
                    Some(width) => {
                        let fitted = cx.fitted_text(text, width, style, TextOverflow::Ellipsis)?;
                        let shown = fitted.shown().map(str::to_owned);
                        (fitted.into_layout(), shown)
                    }
                })
            },
        )?;
        self.settled.replace(Some(Settled {
            display: self.display.clone(),
            unit: self.unit_text().to_owned(),
            editing: self.editing,
        }));
        if self.draft_slot.is_some() {
            return Ok(());
        }
        self.editor.arrange(cx, size)
    }
    /// The width reserved for a value whose example text is `hint` wide. An
    /// example without the unit leaves no room for one that is as wide itself,
    /// so the unit is added then.
    fn slot_width(&self, cx: &MeasureContext<'_>, hint: f32) -> Result<f32, RuntimeError> {
        let hint = hint.max(cx.metric(MetricRole::IconSize));
        if self.unit_text().is_empty() {
            return Ok(hint);
        }
        let unit = cx.text(self.unit_text(), None, self.editor.style)?;
        let beside = unit.size().width() + cx.metric(MetricRole::IconGap);
        Ok(if beside >= hint { hint + beside } else { hint })
    }
    /// Places the value and its unit in the arranged slot, while arranging and
    /// again while painting. `text` prepares one line, whole or shortened to a
    /// width.
    ///
    /// The unit leaves the value at least `least`, and is left out without room
    /// for its ellipsis. A value longer than its slot takes the free space beside
    /// the caption or the track, and is shortened beyond that, so it never reads
    /// as another value.
    fn settle<E: From<GeometryError>>(
        &self,
        size: Size,
        gap: f32,
        least: f32,
        text: impl Fn(&str, Option<f32>) -> Result<(TextLayout, Option<String>), E>,
    ) -> Result<Placed, E> {
        let mut placed = Placed {
            unit: None,
            value: None,
        };
        self.value_area.set(None);
        self.value_shown.replace(None);
        let Some(slot) = self.slot.get() else {
            return Ok(placed);
        };
        let mut unit_size = Size::ZERO;
        if !self.unit_text().is_empty() {
            let room = slot.width() - gap - least.min(slot.width() / 2.0);
            let (mut unit, _) = text(self.unit_text(), None)?;
            if unit.size().width() > room + 0.5 {
                (unit, _) = text(self.unit_text(), Some(room.max(0.0)))?;
            }
            if unit.size().width() <= room + 0.5 {
                unit_size = unit.size();
                let left = slot.x() + (slot.width() - unit_size.width()).max(0.0);
                let top = self.baseline.get() - unit.first_baseline().unwrap_or(0.0);
                placed.unit = Some((unit, Point::new(left, top)?));
            }
        }
        if self.drafting() {
            let (line, _) = text("Mg", None)?;
            let (above, below) = line.first_line_box().unwrap_or((0.0, 0.0));
            self.editor_area(unit_size, gap, above + below, above)?;
            return Ok(placed);
        }
        let (mut display, _) = text(&self.display, None)?;
        self.editor_area(
            unit_size,
            gap,
            display.size().height(),
            display.first_baseline().unwrap_or(0.0),
        )?;
        let Some(mut area) = self.editor.area.get() else {
            return Ok(placed);
        };
        let [x, y, w, h] = area.values();
        if display.size().width() > w + 0.5 {
            let start = self.value_start(gap).min(x);
            area = Rect::new(start, y, x + w - start, h)?;
            let (fitted, shown) = text(&self.display, Some(area.width()))?;
            display = fitted;
            self.value_shown.replace(shown);
        }
        let right = area.x() + area.width();
        let left = (right - display.size().width()).max(area.x());
        self.value_area
            .set(Some(Rect::new(left, 0.0, right - left, size.height())?));
        placed.value = Some((display, Point::new(left, y)?, area));
        Ok(placed)
    }
    /// The first position a long value may start at: after the track, or else
    /// after the caption.
    fn value_start(&self, gap: f32) -> f32 {
        let after = |area: Rect| match area.width() {
            width if width > 0.0 => area.x() + width + gap,
            _ => area.x(),
        };
        match (self.track.get(), self.label_area.get()) {
            (Some(track), _) => after(track),
            (None, Some(label)) => after(label),
            (None, None) => 0.0,
        }
    }
    fn editor_area(
        &self,
        suffix: Size,
        gap: f32,
        line_height: f32,
        value_baseline: f32,
    ) -> Result<(), GeometryError> {
        if let Some(slot) = self.slot.get() {
            let [x, y, w, h] = slot.values();
            // A unit without room is left out, with its gap.
            let unit = match suffix.width() {
                width if width > 0.0 => width + gap,
                _ => 0.0,
            };
            self.editor.area.set(Some(Rect::new(
                x,
                y + self.baseline.get() - value_baseline,
                (w - unit).max(0.0),
                h.min(line_height),
            )?));
        }
        Ok(())
    }
    pub(crate) fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.paint_with_hover(p, true)
    }
    pub(crate) fn paint_with_hover(
        &self,
        p: &mut Painter,
        show_hover: bool,
    ) -> Result<(), DrawError> {
        let size = p.size();
        let outer = Rect::from_size(size);
        field_frame(
            p,
            outer,
            self.focused,
            self.error.is_some(),
            show_hover && self.hovered && self.editor.enabled,
        )?;
        if let Some(area) = self.label_area.get()
            && area.width() > 0.0
            && let Some(text) = self.label_text.borrow().as_ref()
        {
            let [x, y, _, h] = area.values();
            let top = if self.label().is_empty() {
                y + (h - text.size().height()).max(0.0) / 2.0
            } else {
                self.baseline.get() - text.first_baseline().unwrap_or(0.0)
            };
            p.with_clip(area, |p| {
                text.paint(p, crate::Point::new(x, top)?, p.color(ColorRole::Muted))
            })?;
        }
        let style = self.editor.style;
        let placed = self.settle(
            size,
            p.metric(MetricRole::IconGap),
            p.metric(MetricRole::IconSize),
            |text, width| -> Result<_, DrawError> {
                Ok(match width {
                    None => (p.text(text, None, style)?, None),
                    Some(width) => {
                        let fitted = p.fitted_text(text, width, style, TextOverflow::Ellipsis)?;
                        let shown = fitted.shown().map(str::to_owned);
                        (fitted.into_layout(), shown)
                    }
                })
            },
        )?;
        let color = p.color(if self.editor.enabled {
            ColorRole::OnSurface
        } else {
            ColorRole::Muted
        });
        if let (Some((unit, origin)), Some(slot)) = (placed.unit, self.slot.get()) {
            p.with_clip(slot, |p| unit.paint(p, origin, color))?;
        }
        if self.editing {
            // A child editor draws its own draft inside the value slot.
            if self.draft_slot.is_none() {
                self.editor.paint(p)?;
            }
        } else if let Some((value, origin, area)) = placed.value {
            p.with_clip(area, |p| value.paint(p, origin, color))?;
        }
        self.paint_buttons(p)
    }
    /// Lays out an ordinary (framed) field: the editor keeps its padded area,
    /// less the trailing step buttons when they are shown.
    pub(crate) fn arrange_plain(
        &self,
        cx: &MeasureContext<'_>,
        size: Size,
    ) -> Result<(), RuntimeError> {
        let px = cx
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let py = self.editor.inset_y(
            cx.metric(MetricRole::ControlPaddingY),
            size.height(),
            cx.text("Mg", None, self.editor.style)?.size().height(),
        );
        let stepper = self
            .stepper_width(cx)
            .min((size.width() - 2.0 * px).max(0.0));
        if self.stepper {
            self.buttons.set(stepper_buttons(
                cx,
                size,
                px,
                cx.metric(MetricRole::IconGap),
            )?);
            self.editor.area.set(Some(rect(
                px,
                py,
                (size.width() - 2.0 * px - stepper).max(0.0),
                (size.height() - 2.0 * py).max(0.0),
            )?));
        } else {
            self.buttons.set(None);
            self.editor.area.set(None);
        }
        self.editor.arrange(cx, size)
    }
    /// Paints an ordinary field at rest: its frame and the formatted display
    /// text with its unit, in place of the editing text.
    pub(crate) fn paint_rest(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let outer = Rect::from_size(size);
        field_frame(
            p,
            outer,
            false,
            false,
            self.editor.hovered && self.editor.enabled,
        )?;
        let px = p
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let py = self.editor.inset_y(
            p.metric(MetricRole::ControlPaddingY),
            size.height(),
            p.text("Mg", None, self.editor.style)?.size().height(),
        );
        let area = match self.editor.area.get() {
            Some(area) => area,
            None => Rect::new(
                px,
                py,
                (size.width() - 2.0 * px).max(0.0),
                (size.height() - 2.0 * py).max(0.0),
            )?,
        };
        let text = if self.suffix.is_empty() {
            self.display.clone()
        } else {
            format!("{} {}", self.display, self.suffix)
        };
        let [x, y, w, h] = area.values();
        let layout = crate::shared::caption::fit_painted_line(
            p,
            &RichText::from(text),
            w,
            self.editor.style,
        )?;
        let color = p.color(if self.editor.enabled {
            ColorRole::OnSurface
        } else {
            ColorRole::Muted
        });
        p.with_clip(area, |p| {
            layout.paint(
                p,
                crate::Point::new(x, y + (h - layout.size().height()).max(0.0) / 2.0)?,
                color,
            )
        })?;
        self.paint_buttons(p)
    }
    /// Whether a local point lies on a step button.
    pub(crate) fn local_button(&self, point: Point) -> bool {
        self.buttons
            .get()
            .is_some_and(|(minus, plus)| minus.contains(point) || plus.contains(point))
    }
    /// Paints the step buttons, when shown.
    pub(crate) fn paint_buttons(&self, p: &mut Painter) -> Result<(), DrawError> {
        if let Some((minus, plus)) = self.buttons.get() {
            for (rect, up, icon) in [(minus, false, Icon::Remove), (plus, true, Icon::Add)] {
                let pressed = self.pressed_button == Some(up);
                let hovered = self.hovered_button == Some(up)
                    && self.editor.enabled
                    && !self.editor.read_only;
                if pressed || hovered {
                    p.fill_shape(
                        rect,
                        control_shape(p)?,
                        p.color(if pressed {
                            ColorRole::ButtonPressed
                        } else {
                            ColorRole::ButtonHover
                        }),
                    )?;
                }
                p.icon(
                    icon,
                    rect,
                    p.color(if !self.editor.enabled || self.editor.read_only {
                        ColorRole::Muted
                    } else if pressed {
                        ColorRole::OnButtonPressed
                    } else if hovered {
                        ColorRole::OnButton
                    } else {
                        ColorRole::OnSurface
                    }),
                )?;
            }
        }
        Ok(())
    }
    pub(crate) fn hit_value(&self, cx: &EventContext, point: Point) -> bool {
        self.local_value(cx.to_local(point).unwrap_or(point))
    }
    pub(crate) fn local_value(&self, point: Point) -> bool {
        // A long value reaches out of its slot.
        [self.slot.get(), self.value_area.get()]
            .into_iter()
            .flatten()
            .any(|area| area.contains(point))
    }
    pub(crate) fn press(
        &mut self,
        cx: &mut EventContext,
        point: Point,
    ) -> Result<(), RuntimeError> {
        cx.capture_pointer()?;
        self.press = Some(Press {
            start: point,
            last: point,
            dragged: false,
        });
        Ok(())
    }
    pub(crate) fn pressed(&self) -> bool {
        self.press.is_some()
    }
    pub(crate) fn drag_delta(&mut self, point: Point) -> Option<f32> {
        let press = self.press.as_mut()?;
        if !press.dragged && (point.x() - press.start.x()).abs() < crate::DRAG_THRESHOLD {
            return None;
        }
        press.dragged = true;
        let delta = point.x() - press.last.x();
        press.last = point;
        Some(delta)
    }
    pub(crate) fn release(&mut self, cx: &mut EventContext) -> bool {
        cx.release_pointer();
        self.press.take().is_some_and(|p| !p.dragged)
    }
    /// Gives the editor of an open text mode, which takes the focus, the name of
    /// its field.
    pub(crate) fn name_editor(&self, details: &mut ComponentDetails) {
        if self.drafting() {
            details.semantics = details.semantics.take().map(Semantics::names_children);
        }
    }
    pub(crate) fn inspect(&self, details: &mut ComponentDetails) {
        details
            .properties
            .insert("inline".into(), InspectValue::Bool(self.inline));
        details
            .properties
            .insert("text_editing".into(), InspectValue::Bool(self.editing));
        if self.inline {
            crate::shared::caption::report_fit(self.value_shown.borrow().as_deref(), details);
        }
        // Without room for even an ellipsis the label is not drawn at all.
        let dropped = self.label_area.get().is_some()
            && self.label_text.borrow().is_none()
            && !self.caption.text().is_empty();
        if dropped || self.caption.is_shortened() {
            details
                .properties
                .insert("label_truncated".into(), InspectValue::Bool(true));
        }
        details.properties.insert(
            "display_value".into(),
            InspectValue::Text(self.display.clone()),
        );
        details
            .properties
            .insert("unit".into(), InspectValue::Text(self.unit_text().into()));
        details
            .properties
            .insert("stepper".into(), InspectValue::Bool(self.stepper));
        if let Some(e) = &self.error {
            details
                .properties
                .insert("validation_error".into(), InspectValue::Text(e.to_string()));
        }
    }
}

/// Lays out the trailing minus and plus stepper buttons inside `[pad, width - pad]`
/// without overlapping each other or overflowing the control's padding when narrow.
fn stepper_buttons(
    cx: &MeasureContext<'_>,
    size: Size,
    pad: f32,
    icon_gap: f32,
) -> Result<Option<(Rect, Rect)>, RuntimeError> {
    let inner = (size.width() - 2.0 * pad).max(0.0);
    if inner <= 0.0 || size.height() <= 0.0 {
        return Ok(None);
    }
    let max_side = cx.metric(MetricRole::IconSize).min(size.height());
    let gap = icon_gap.min((inner - 2.0 * max_side).max(0.0));
    let side = ((inner - gap) / 2.0).min(max_side).max(0.0);
    let y = (size.height() - side) / 2.0;
    let plus_x = (size.width() - pad - side).max(pad);
    let minus_x = (plus_x - gap - side).max(pad);
    Ok(Some((
        rect(minus_x, y, side, side)?,
        rect(plus_x, y, side, side)?,
    )))
}

#[cfg(test)]
mod tests;
