//! The closed control that opens the list.

use crate::*;
use crate::{
    ActivationState,
    controls::choice::validate,
    shared::{
        caption::{fit_line, report_fit},
        chrome::{focus_ring, rounded},
        control_binding::{ValueBinding, same_binding},
        keys::{activation_key, key_result},
        support::centered,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// What a Select list commits to, shared by the anchor that opens the list and
/// the list's choice callback, so reconciling the anchor retargets both.
type SelectHandler<T> = Box<dyn FnMut(&mut EventContext, &T) -> Result<(), RuntimeError>>;
pub(super) struct SelectTarget<T> {
    pub(crate) on_change: RefCell<Option<SelectHandler<T>>>,
    /// The host's edit this dropdown reports into ([`Select::session`]).
    pub(crate) session: RefCell<Option<EditorAttachment>>,
    /// The edit attached when the list opened: its choice completes that edit,
    /// not one the host began after reattaching the anchor.
    pub(crate) opened: RefCell<Option<EditorAttachment>>,
    /// A parameter dropdown ignores sessions: a refused submission and an
    /// unchanged choice look alike.
    pub(crate) parameter: Cell<bool>,
    pub(crate) binding: RefCell<Rc<dyn ValueBinding<T>>>,
    /// The revision observed when the list opened. `None` after the anchor was
    /// rebound while the list was open: a choice from that list only closes it.
    pub(crate) observed: Cell<Option<Revision>>,
}
pub(super) struct SelectAnchor<T> {
    pub(crate) value: Rc<dyn ValueBinding<T>>,
    /// The description's own restriction on editing.
    pub(crate) editability: Permission,
    pub(crate) editable: bool,
    /// Shown and focusable, never opened: the bound parameter is read-only
    /// or `editability` denies.
    pub(crate) read_only: bool,
    pub(crate) revision: Revision,
    pub(crate) target: Rc<SelectTarget<T>>,
    pub(crate) options: Vec<Choice<T>>,
    pub(crate) source: Option<ReadSignal<Vec<Choice<T>>>>,
    pub(crate) open: Signal<bool>,
    pub(crate) enabled: bool,
    pub(crate) availability: Permission,
    pub(crate) input: ActivationState,
    /// A press that reconciliation ended, whose pointer the next update
    /// releases.
    pub(crate) cancel_pending: bool,
    pub(crate) prepared: RefCell<Option<TextLayout>>,
    /// The shown value with its trailing chevron.
    pub(crate) text: RichText,
    /// The shown value alone. A framed anchor paints it apart from its
    /// chevron at every width, so a caption of several lines cannot bring a
    /// second chevron into view.
    pub(crate) shown: RichText,
    /// The bound value as last presented. A failed update keeps it, so
    /// inspection reports the selection the anchor shows rather than a value
    /// whose options did not validate.
    pub(crate) presented: Option<T>,
    pub(crate) inline: bool,
    /// An inline anchor's caption, from `InlineSelect::label`.
    pub(crate) label: Caption,
    /// A choice parameter's name, the accessible name without a label.
    pub(crate) parameter_name: Option<String>,
    pub(crate) hint: Option<String>,
    /// Shown for a value that none of the options holds; by default the
    /// installed string table's [`StringRole::SelectPlaceholder`](crate::StringRole::SelectPlaceholder).
    pub(crate) placeholder: TextSource,
    pub(crate) caption: RefCell<Option<TextLayout>>,
    /// What the anchor shows of a value it shortened.
    pub(crate) shortened: RefCell<Option<String>>,
    /// Prepared chevron that a framed anchor paints at its trailing edge, and
    /// an inline one only beside styled content cut at its edge.
    pub(crate) chevron: RefCell<Option<TextLayout>>,
    /// The colors the last paint used, which inspection reports.
    pub(crate) painted: RefCell<Option<crate::shared::chrome::Painted>>,
}
/// The chevron a framed anchor paints at its trailing edge.
fn chevron(cx: &MeasureContext<'_>) -> Result<TextLayout, RuntimeError> {
    cx.rich_text(
        &RichText::new().icon(Icon::ChevronDown),
        None,
        TextStyle::Body,
    )
}
impl<T: Clone + Eq + 'static> SelectAnchor<T> {
    /// Whether the user may open the list and choose.
    fn interactive(&self) -> bool {
        self.enabled && self.editable && self.options.iter().any(Choice::is_enabled)
    }
    /// Enabled and showing a read-only parameter: the value is presented
    /// at full contrast and takes focus, and the list does not open.
    fn shows_read_only(&self) -> bool {
        self.enabled && self.read_only && self.options.iter().any(Choice::is_enabled)
    }
    /// The keys a closed trigger with a session keeps: Escape cancels the
    /// edit and an unmodified Tab confirms it unchanged, each reported once.
    /// `None` leaves the key to ordinary handling, as for an armed press.
    fn session_key(
        &mut self,
        e: KeyEvent,
        control: KeyCode,
        keys: &KeyboardState,
    ) -> Option<InputOutcome> {
        let session = self.target.session.borrow().clone()?;
        if !matches!(
            e.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return None;
        }
        let pressed = e.transition == KeyTransition::Pressed;
        let modifiers = keys.modifiers();
        match control {
            KeyCode::Escape if !self.input.pressed() => {
                if pressed {
                    session.report(EditorTrigger::Escape, EditorOutcome::Cancelled);
                }
                Some(InputOutcome::Handled)
            }
            KeyCode::Tab if !(modifiers.control || modifiers.alt || modifiers.super_key) => {
                if pressed {
                    session.report(
                        EditorTrigger::Tab {
                            direction: if modifiers.shift {
                                crate::FocusDirection::Backward
                            } else {
                                crate::FocusDirection::Forward
                            },
                        },
                        EditorOutcome::Unchanged,
                    );
                }
                Some(InputOutcome::Handled)
            }
            _ => None,
        }
    }
    fn open_list(&self) -> Result<(), RuntimeError> {
        self.target.observed.set(Some(self.revision));
        *self.target.opened.borrow_mut() = self.target.session.borrow().clone();
        self.open.set(true)?;
        Ok(())
    }
    /// The widest value presentation the inline anchor must reserve.
    fn reserved_width(&self, cx: &MeasureContext<'_>) -> Result<f32, RuntimeError> {
        if let Some(hint) = &self.hint {
            let text = RichText::from(hint.clone()).trailing_icon(Icon::ChevronDown);
            return Ok(cx.rich_text(&text, None, TextStyle::Body)?.size().width());
        }
        let mut width: f32 = cx
            .rich_text(&self.text, None, TextStyle::Body)?
            .size()
            .width();
        for option in &self.options {
            let text = option.presented().trailing_icon(Icon::ChevronDown);
            width = width.max(cx.rich_text(&text, None, TextStyle::Body)?.size().width());
        }
        Ok(width)
    }
    fn caption_width(&self, cx: &MeasureContext<'_>) -> Result<f32, RuntimeError> {
        if self.label.text().is_empty() {
            return Ok(0.0);
        }
        Ok(cx
            .rich_text(&self.label.display(), None, TextStyle::Caption)?
            .size()
            .width()
            + cx.metric(MetricRole::IconGap))
    }
}
impl<T: Clone + Eq + 'static> Component for SelectAnchor<T> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            value,
            options,
            source,
            enabled: _,
            availability,
            inline,
            label,
            hint,
            placeholder,
            editability,
            editable: _,
            read_only: _,
            revision: _,
            // The retained list's callback and popover share these.
            target,
            open: _,
            input: _,
            cancel_pending: _,
            prepared: _,
            text: _,
            shown: _,
            presented: _,
            caption: _,
            chevron: _,
            shortened: _,
            // Paint metadata stays with the mounted anchor.
            painted: _,
            parameter_name: _,
        } = next;
        *self.target.on_change.borrow_mut() = target.on_change.borrow_mut().take();
        *self.target.session.borrow_mut() = target.session.borrow_mut().take();
        // The wrapper type fixes the presentation; it never changes here.
        debug_assert_eq!(inline, self.inline);
        let mut invalidation = None;
        if !same_binding(&self.value, &value) {
            // Cancel pending activation, and refuse a choice from a list opened
            // on the old target instead of committing it to the new one.
            self.cancel_pending |= self.input.pressed();
            self.input.reset();
            self.value = value.clone();
            *self.target.binding.borrow_mut() = value;
            self.target.observed.set(None);
            self.revision = Revision::INITIAL;
            invalidation = Some(Invalidation::Layout);
        }
        if !crate::shared::support::same_optional(&self.source, &source) {
            self.source = source;
            invalidation = Some(Invalidation::Layout);
        }
        if self.source.is_none() && !self.value.supplies_options() && self.options != options {
            self.options = options;
            invalidation = Some(Invalidation::Layout);
        }
        let caption_changed = self.label.reconcile(label);
        if caption_changed || hint != self.hint {
            self.hint = hint;
            invalidation = Some(Invalidation::Layout);
        }
        if !placeholder.same_as(&self.placeholder) {
            // The shown text is chosen again in the update this schedules.
            self.placeholder = placeholder;
            invalidation = Some(Invalidation::Layout);
        }
        if !self.availability.same_as(&availability) {
            if let Some(enabled) = availability.fixed() {
                self.enabled = enabled;
                if !enabled {
                    // The update this schedules releases a held pointer.
                    self.cancel_pending |= self.input.pressed();
                    self.input.reset();
                }
            }
            self.availability = availability;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if !self.editability.same_as(&editability) {
            if editability.fixed() == Some(false) {
                // The binding's reading follows at update; a fixed denial
                // ends armed input now, and that update releases its pointer.
                self.read_only |= self.editable;
                self.editable = false;
                self.cancel_pending |= self.input.pressed();
                self.input.reset();
            }
            self.editability = editability;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        invalidation
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.input.hovered() {
            self.input.set_hovered(false);
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn focusable(&self) -> bool {
        self.interactive() || self.shows_read_only()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let enabled = self.availability.read_paint(cx)?;
        let editable = self.editability.read_paint(cx)?;
        let reading = self.value.read(cx)?.restricted(editable);
        let mut options = reading.options;
        if let Some(source) = &self.source {
            // Only signal-bound descriptions have an independent option source.
            options = Some(cx.read(source)?);
        }
        if let Some(options) = options {
            validate(&options)?;
            if self.options != options {
                self.options = options;
                cx.request_layout();
            }
        }
        self.enabled = enabled;
        self.editable = reading.editable;
        self.read_only = reading.read_only;
        if std::mem::take(&mut self.cancel_pending) {
            // Whatever is armed now loses the pointer with the ended press.
            cx.cancel_input();
            self.input.reset();
        }
        if !self.enabled || !self.editable {
            if self.input.pressed() {
                cx.cancel_input();
            }
            self.input.reset();
        }
        self.revision = reading.revision;
        if self.label.update(cx)? {
            cx.request_layout();
        }
        // The name is not drawn; inspection reads it at the next snapshot.
        self.parameter_name = reading.name;
        let value = reading.value;
        let shown = match self.options.iter().find(|c| c.value() == &value) {
            Some(choice) => choice.presented(),
            // A binding or role is read, and so subscribed, only while shown.
            None => self.placeholder.read(cx)?,
        };
        self.presented = Some(value);
        let text = shown.clone().trailing_icon(Icon::ChevronDown);
        if self.text != text {
            self.text = text;
            self.shown = shown;
            cx.request_layout();
        }
        self.input.set_focused(cx.focused());
        Ok(())
    }

    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let min_width = if self.inline {
            0.0
        } else {
            cx.metric(MetricRole::ControlWidth)
        };
        Ok(SizeLimits::at_least(Size::new(
            min_width,
            cx.metric(MetricRole::ControlHeight),
        )?))
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if self.inline {
            let control = crate::ControlBox::new(cx, crate::ControlBoxKind::Inline);
            let line = cx.rich_text(&self.text, None, TextStyle::Body)?.size();
            return Ok(Size::new(
                crate::shared::caption::offered_width(
                    control.width(self.caption_width(cx)? + self.reserved_width(cx)?),
                    available,
                ),
                control.height(line.height()),
            )?);
        }
        // The caption and the chevron at the trailing edge, as they are placed.
        let caption = cx.rich_text(&self.shown, None, TextStyle::Body)?.size();
        let chevron = chevron(cx)?.size();
        Ok(Size::new(
            crate::shared::caption::offered_width(
                (caption.width()
                    + cx.metric(MetricRole::IconGap)
                    + chevron.width()
                    + 2.0 * cx.metric(MetricRole::ControlPaddingX))
                .max(cx.metric(MetricRole::ControlWidth)),
                available,
            ),
            crate::ControlBox::new(cx, crate::ControlBoxKind::Framed)
                .height(caption.height().max(chevron.height())),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        let m = cx.measurement();
        let chevron = chevron(m)?;
        let gap = m.metric(MetricRole::IconGap);
        if !self.inline {
            // A framed anchor paints its chevron apart at the trailing edge,
            // so its caption is prepared without one.
            let inner =
                crate::ControlBox::new(m, crate::ControlBoxKind::Framed).content_rect(size)?;
            let width = (inner.width() - gap - chevron.size().width()).max(0.0);
            let (text, shown) = fit_line(m, &self.shown, None, None, width, TextStyle::Body)?;
            self.prepared.replace(Some(text));
            self.shortened.replace(shown);
            self.chevron.replace(Some(chevron));
            self.caption.replace(None);
            return Ok(());
        }
        let width = crate::ControlBox::new(m, crate::ControlBoxKind::Inline)
            .content_rect(size)?
            .width();
        // The label keeps its width while the value has room for its chevron
        // and a letter or two; the value takes the rest.
        let mut rest = width;
        let mut caption = None;
        if !self.label.text().is_empty() {
            let least = 2.0 * m.metric(MetricRole::IconSize) + gap;
            let whole = m
                .rich_text(&self.text, None, TextStyle::Body)?
                .size()
                .width();
            let room = (width - gap - whole.min(least)).max(0.0);
            let text = self.label.fit(m, room, TextStyle::Caption)?;
            // Without room for even an ellipsis, only the value shows.
            if text.size().width() <= room + 0.5 {
                rest = (width - text.size().width() - gap).max(0.0);
                caption = Some(text);
            }
        }
        self.caption.replace(caption);
        let icon = IconSource::from(Icon::ChevronDown);
        let (text, shown) = fit_line(m, &self.shown, None, Some(&icon), rest, TextStyle::Body)?;
        // Styled content is not shortened, so it would push the chevron past
        // the edge: it is cut before a chevron painted apart instead.
        if shown.is_none() && text.size().width() > rest + 0.5 {
            self.prepared
                .replace(Some(m.rich_text(&self.shown, None, TextStyle::Body)?));
            self.chevron.replace(Some(chevron));
        } else {
            self.prepared.replace(Some(text));
            self.chevron.replace(None);
        }
        self.shortened.replace(shown);
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.interactive()
            || matches!(e.kind(),PointerKind::Press(b)|PointerKind::Release(b) if b!=PointerButton::Primary)
            || matches!(e.kind(), PointerKind::Scroll(_) | PointerKind::Pinch(_))
        {
            return Ok(InputOutcome::Ignored);
        }
        if self.input.pointer(cx, e)? {
            self.open_list()?;
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(e);
        if !self.interactive() {
            return Ok(InputOutcome::Ignored);
        }
        if let Some(outcome) = self.session_key(e, control, keys) {
            return Ok(outcome);
        }
        if e.requests_context_menu(keys.modifiers()) {
            // The list is this control's menu, so the keyboard context-menu
            // request opens it rather than bubbling to an enclosing ContextMenu.
            if e.transition == KeyTransition::Pressed {
                self.open_list()?;
            }
            Ok(InputOutcome::Handled)
        } else if activation_key(control) {
            let result = key_result(control, self.input.pressed(), cx.modifiers());
            if self.input.keyboard(cx, e, control) {
                self.open_list()?;
            }
            Ok(result)
        } else if matches!(control, KeyCode::ArrowDown | KeyCode::ArrowUp)
            && keys.chord_modifiers(e) == Modifiers::default()
        {
            if e.transition == KeyTransition::Pressed {
                self.open_list()?;
            }
            Ok(InputOutcome::Handled)
        } else {
            Ok(InputOutcome::Ignored)
        }
    }
    fn text_key_event(
        &mut self,
        _: &mut EventContext,
        input: CommandKeyInput,
        transition: KeyTransition,
        keys: &KeyboardState,
    ) -> Result<TextKeyOutcome, RuntimeError> {
        // With a session the closed trigger keeps Escape and Tab ahead of
        // surfaces and capture bindings; otherwise it is no editor.
        let event = input.editing_event(transition);
        if self.interactive()
            && matches!(input.physical, KeyCode::Escape | KeyCode::Tab)
            && self.session_key(event, input.physical, keys) == Some(InputOutcome::Handled)
        {
            return Ok(TextKeyOutcome::Handled);
        }
        Ok(TextKeyOutcome::NotAnEditor)
    }
    fn tab_navigation(
        &mut self,
        _: &mut EventContext,
        direction: crate::FocusDirection,
        transition: crate::KeyTransition,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(session) = self.target.session.borrow().clone() else {
            return Ok(InputOutcome::Ignored);
        };
        if transition == crate::KeyTransition::Pressed {
            session.report(EditorTrigger::Tab { direction }, EditorOutcome::Unchanged);
        }
        Ok(InputOutcome::Handled)
    }
    fn input_reset(&mut self) {
        self.input.reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let s = p.size();
        let rect = Rect::from_size(s);
        if self.inline {
            if self.input.hovered() && self.interactive() {
                p.fill_shape(
                    rect,
                    rounded(p.metric(MetricRole::CornerRadius))?,
                    p.color(ColorRole::SurfaceHover),
                )?;
            }
            let caption = self.caption.borrow();
            let prepared = self.prepared.borrow();
            let (above, below) = [caption.as_ref(), prepared.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(TextLayout::first_line_box)
                .fold((0.0_f32, 0.0_f32), |(above, below), (a, b)| {
                    (above.max(a), below.max(b))
                });
            let baseline = (s.height() - above - below).max(0.0) / 2.0 + above;
            let mut x = p.metric(MetricRole::ControlPaddingX) * 0.5;
            if let Some(caption) = caption.as_ref() {
                caption.paint(
                    p,
                    crate::Point::new(x, baseline - caption.first_baseline().unwrap_or(0.0))?,
                    p.color(ColorRole::Muted),
                )?;
                x += caption.size().width() + p.metric(MetricRole::IconGap);
            }
            if let Some(text) = prepared.as_ref() {
                let mut right = s.width();
                if let Some(chevron) = self.chevron.borrow().as_ref() {
                    let inner =
                        crate::ControlBox::new(p, crate::ControlBoxKind::Inline).content_rect(s)?;
                    let width = chevron.size().width();
                    let left = (inner.x() + inner.width() - width).max(x);
                    let at =
                        crate::Point::new(left, centered(s.height(), chevron.size().height()))?;
                    let color = p.color(if self.focusable() {
                        ColorRole::OnSurface
                    } else {
                        ColorRole::Muted
                    });
                    p.with_clip(rect, |p| chevron.paint(p, at, color))?;
                    right = left - p.metric(MetricRole::IconGap);
                }
                let area = Rect::new(x, 0.0, (right - x).max(0.0), s.height())?;
                let y = baseline - text.first_baseline().unwrap_or(0.0);
                let color = p.color(if self.focusable() {
                    ColorRole::OnSurface
                } else {
                    ColorRole::Muted
                });
                p.with_clip(area, |p| text.paint(p, crate::Point::new(x, y)?, color))?;
            }
            if self.input.focused() {
                focus_ring(p, rect)?;
            }
            self.painted.replace(None);
            return Ok(());
        }
        // A disabled anchor uses the inactive-control frame a disabled Button
        // uses, not only muted text.
        let mut painted = crate::shared::chrome::control_frame(
            p,
            rect,
            if !self.interactive() {
                PaintRole::SelectFrameDisabled
            } else if self.input.hovered() {
                PaintRole::SelectFrameHover
            } else {
                PaintRole::SelectFrame
            },
            // The caption is drawn before this control's focus ring.
            false,
        )?;
        if let Some(text) = self.prepared.borrow().as_ref() {
            // A read-only value sits on the inactive frame at the text's
            // full contrast.
            let foreground = p.color(if self.interactive() {
                ColorRole::OnButton
            } else if self.shows_read_only() {
                ColorRole::OnSurface
            } else {
                ColorRole::Muted
            });
            let inner = crate::ControlBox::new(p, crate::ControlBoxKind::Framed).content_rect(s)?;
            let clip = Rect::new(inner.x(), 0.0, inner.width(), s.height())?;
            if let Some(chevron) = self.chevron.borrow().as_ref()
                && clip.width() > 0.0
            {
                // The chevron keeps the trailing edge at every width and the
                // caption is clipped before it, matching MultiSelect.
                let chevron_x = (clip.x() + clip.width() - chevron.size().width()).max(clip.x());
                let text_w = (chevron_x - p.metric(MetricRole::IconGap) - clip.x()).max(0.0);
                if text_w > 0.0 {
                    let area = Rect::new(clip.x(), 0.0, text_w, s.height())?;
                    p.with_clip(area, |p| {
                        text.paint(
                            p,
                            crate::Point::new(
                                clip.x(),
                                centered(s.height(), text.size().height()),
                            )?,
                            foreground,
                        )
                    })?;
                }
                p.with_clip(clip, |p| {
                    chevron.paint(
                        p,
                        crate::Point::new(
                            chevron_x,
                            centered(s.height(), chevron.size().height()),
                        )?,
                        foreground,
                    )
                })?;
            }
            painted.foreground = Some(foreground);
        }
        if self.input.focused() {
            focus_ring(p, rect)?;
        }
        // Recorded once every paint operation succeeded, so a failed paint
        // leaves the previous record.
        self.painted.replace(Some(painted));
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        // A framed anchor's colors as last painted; an inline anchor paints
        // no frame and reports none.
        crate::shared::chrome::Painted::report(self.painted.borrow().as_ref(), &mut d.box_model);
        d.properties
            .insert("text".into(), InspectValue::Text(self.text.plain_text()));
        report_fit(self.shortened.borrow().as_deref(), &mut d);
        if self.inline {
            d.properties.insert(
                "label".into(),
                InspectValue::Text(self.label.text().to_owned()),
            );
            // Without room for even an ellipsis the label is not drawn at all.
            let dropped = self.prepared.borrow().is_some()
                && self.caption.borrow().is_none()
                && !self.label.text().is_empty();
            if dropped || self.label.is_shortened() {
                d.properties
                    .insert("label_truncated".into(), InspectValue::Bool(true));
            }
        }
        d.validation.interactive = self.interactive();
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.focusable()));
        d.properties.insert(
            "read_only".into(),
            InspectValue::Bool(self.shows_read_only()),
        );
        let chosen = self
            .options
            .iter()
            .position(|c| self.presented.as_ref() == Some(c.value()));
        let open = self.open.get().unwrap_or(false);
        d.semantics = Some(
            Semantics::new(SemanticRole::ComboBox)
                .name(if self.label.text().is_empty() {
                    self.parameter_name.as_deref().unwrap_or_default()
                } else {
                    self.label.text()
                })
                .value(SemanticValue::Choice {
                    selected: chosen,
                    count: self.options.len(),
                    label: chosen.map(|index| self.options[index].label().to_owned()),
                    group: chosen
                        .and_then(|index| self.options[index].group())
                        .map(str::to_owned),
                })
                .items(self.options.iter().enumerate().map(|(index, option)| {
                    option
                        .semantic_item()
                        .selected(chosen == Some(index))
                        .disabled(!self.interactive() || !option.is_enabled())
                        .action(SemanticAction::Select)
                }))
                .expanded(open)
                .read_only(self.shows_read_only())
                .disabled(!self.focusable())
                .actions(self.interactive().then_some(if open {
                    SemanticAction::Collapse
                } else {
                    SemanticAction::Expand
                })),
        );
        d
    }
}
