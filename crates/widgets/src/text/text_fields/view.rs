//! Measuring, placing and painting an editor.

use super::{
    conceal::concealed_text,
    editor::{Editor, Horizontal, Prepared},
    menu::place_menu,
};
use crate::shared::{chrome::field_frame, scrollbar, support::rect};
use crate::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

impl<M: Copy + Default + PartialEq> Editor<M> {
    /// Lays out `text` as shown.
    pub(crate) fn layout_of(
        &self,
        cx: &EventContext,
        text: &str,
    ) -> Result<TextLayout, RuntimeError> {
        cx.text(&self.shown(text), self.width(), self.style)
    }

    pub(crate) fn line_breaks(&self, text: &str) -> String {
        let text = text
            .replace("\r\n", "\n")
            .replace(['\r', '\u{2028}', '\u{2029}'], "\n");
        if self.multi {
            text
        } else {
            text.replace(['\n', '\t'], " ")
        }
    }

    pub(crate) fn width(&self) -> Option<f32> {
        self.multi.then(|| {
            self.prepared
                .borrow()
                .as_ref()
                .map_or(300.0, |p| p.inner.width().max(1.0))
        })
    }

    pub(crate) fn layout(&self, cx: &EventContext) -> Result<TextLayout, RuntimeError> {
        self.layout_of(cx, &self.text)
    }

    /// Opens the clipboard menu, at a pointer position or anchored below the field
    /// for a keyboard request.
    ///
    /// Availability is decided once here: the selection is known, and the clipboard
    /// is read exactly once, so opening the menu performs no repeated I/O and the
    /// retained list needs no polling.
    pub(crate) fn open_menu(
        &mut self,
        cx: &mut EventContext,
        position: Option<Point>,
    ) -> Result<InputOutcome, RuntimeError> {
        // An editor without a menu, such as an embedded one, never reads the
        // clipboard for it, so a failing clipboard cannot swallow the event.
        if !self.enabled || self.menu.is_none() {
            return Ok(InputOutcome::Ignored);
        }
        let clipboard = match cx.clipboard_text() {
            Ok(text) => !text.is_empty(),
            // An absent or empty clipboard disables pasting rather than failing;
            // a real read failure still propagates.
            Err(RuntimeError::Clipboard(ClipboardError::NoText | ClipboardError::Unavailable)) => {
                false
            }
            Err(error) => return Err(error),
        };
        let decisions: Vec<_> = self
            .menu
            .as_ref()
            .map(|menu| {
                menu.available
                    .iter()
                    .map(|(command, signal)| {
                        (signal.clone(), self.command_available(*command, clipboard))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let Some(menu) = &self.menu else {
            return Ok(InputOutcome::Ignored);
        };
        for (signal, available) in decisions {
            signal.set(available)?;
        }
        menu.position.set(position);
        menu.open.set(true)?;
        cx.invalidate(Invalidation::Layout);
        Ok(InputOutcome::Handled)
    }

    pub(crate) fn menu_children(&mut self) -> Vec<Element> {
        self.menu
            .as_mut()
            .and_then(|menu| menu.items.take())
            .into_iter()
            .collect()
    }

    pub(crate) fn menu_shown(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.shown)
    }

    pub(crate) fn close_menu(&mut self) -> Result<(), RuntimeError> {
        if let Some(menu) = &self.menu {
            menu.open.set(false)?;
        }
        Ok(())
    }

    pub(crate) fn arrange_menu(
        &self,
        cx: &mut ArrangeContext<'_>,
        size: Size,
    ) -> Result<(), RuntimeError> {
        place_menu(cx, size, self.menu.as_ref())
    }

    pub(crate) fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let line = cx.text("Mg", None, self.style)?.size().height();
        let control = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed);
        let height = control.height(line * if self.multi { 6.0 } else { 1.0 });
        let width = if self.multi { 320.0_f32 } else { 240.0_f32 };
        Ok(Size::new(
            available.width().map_or(width, |w| w.min(width)),
            height,
        )?)
    }

    fn display(&self) -> (String, Option<Range<usize>>) {
        if self.masked() {
            // A concealed editor never composes, so only its text is shown.
            return (concealed_text(&self.text), None);
        }
        if let Some((preedit, range)) = &self.preedit {
            let mut text = self.text.clone();
            text.replace_range(range.clone(), preedit.text());
            (text, Some(range.start..range.start + preedit.text().len()))
        } else {
            (self.text.clone(), None)
        }
    }

    pub(crate) fn display_selection(&self, layout: &TextLayout) -> TextSelection {
        if let Some((preedit, range)) = &self.preedit {
            let cursor = preedit.cursor_byte_range().unwrap_or(0..0);
            TextSelection::snapped(layout, range.start + cursor.start, range.start + cursor.end)
        } else {
            self.selection.get()
        }
    }

    /// Vertical inset of the editing area in a field `height` tall: the
    /// control padding, less what a single line `line` tall needs when it
    /// does not fit between the padding, as at fractional scales where the
    /// field keeps the control height (see [`ControlBox`](crate::ControlBox)).
    pub(crate) fn inset_y(&self, padding: f32, height: f32, line: f32) -> f32 {
        let inset = padding.min(height / 2.0);
        if self.multi {
            inset
        } else {
            inset.min(((height - line) / 2.0).max(0.0))
        }
    }

    /// Approve external writes at the actual wrap width before replacing
    /// the editor state. Only a change of decision needs another update.
    pub(crate) fn arrange_area(
        &self,
        cx: &ArrangeContext<'_>,
        size: Size,
    ) -> Result<(), RuntimeError> {
        let measure = cx.measurement();
        if let Some(text) = &self.area_candidate {
            let wrap = Some(self.inner(measure, size)?.width().max(1.0));
            let result = match measure.text(text, wrap, self.style) {
                Ok(_) => Ok(()),
                Err(RuntimeError::Text(TextError::TooLarge(limit))) => Err(limit),
                Err(error) => return Err(error),
            };
            if result.is_ok() || result.err().map(TextEditError::PreparationLimit) != self.rejected
            {
                self.area_result.set(Some(result));
                cx.request_update();
                return Ok(());
            }
        }
        match self.arrange(measure, size) {
            // A reflow can make even the previous binding too tall. Never
            // discard an unsaved draft or report preedit as a binding error.
            Err(RuntimeError::Text(TextError::TooLarge(_)))
                if !self.dirty() && self.preedit.is_none() && !self.text.is_empty() =>
            {
                self.clear_area.set(true);
                cx.request_update();
                Ok(())
            }
            result => result,
        }
    }

    fn inner(&self, cx: &MeasureContext<'_>, size: Size) -> Result<Rect, RuntimeError> {
        let px = cx
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let py = self.inset_y(
            cx.metric(MetricRole::ControlPaddingY),
            size.height(),
            cx.text("Mg", None, self.style)?.size().height(),
        );
        let inner = Rect::new(
            px,
            py,
            (size.width() - 2.0 * px).max(0.0),
            (size.height() - 2.0 * py).max(0.0),
        )?;
        Ok(self.area.get().unwrap_or(inner))
    }

    pub(crate) fn arrange(&self, cx: &MeasureContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.bar_extents.set(scrollbar::ScrollbarMetrics::read(cx));
        let inner = self.inner(cx, size)?;
        let wrap = self.multi.then_some(inner.width().max(1.0));
        let layout = cx.text(&self.display().0, wrap, self.style)?;
        let caret = self.display_selection(&layout).caret(&layout)?;
        let horizontal = Horizontal::new(&layout, wrap, caret.width(), inner.width());
        // Arrangement reveals the caret whether or not the editor is focused.
        self.reveal.set(true);
        let origin = self.position(&layout, inner, horizontal.caret(caret)?, horizontal);
        *self.prepared.borrow_mut() = Some(Prepared {
            layout,
            inner,
            origin,
            horizontal,
        });
        Ok(())
    }

    /// The counter's text for the current draft.
    fn counter_text(&self) -> String {
        let count = self.text.graphemes(true).count();
        match self.max_length.or(self.min_length) {
            Some(limit) => format!("{count}/{limit}"),
            None => count.to_string(),
        }
    }

    /// Whether a nonempty draft is outside its length limits.
    fn counter_over(&self) -> bool {
        let count = self.text.graphemes(true).count();
        self.max_length.is_some_and(|max| count > max)
            || self.min_length.is_some_and(|min| count > 0 && count < min)
    }

    /// Room for the counter: the count's digits for the most graphemes a draft
    /// can hold (at most one per byte of
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES)),
    /// because typing past the maximum is allowed until a save refuses it.
    /// Digits can differ in width, so the widest one fills every place. The
    /// reserved space depends on the limits and the font and never on the count,
    /// because an edit repaints without arranging again. A font whose kerning or
    /// ink makes mixed digits wider than one repeated digit paints into the
    /// empty space before the counter; see [`Self::counter_clip`].
    fn counter_size(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        let places = crate::TextEditError::MAX_TEXT_BYTES.to_string().len();
        let limit = match self.max_length.or(self.min_length) {
            Some(limit) => format!("/{limit}"),
            None => String::new(),
        };
        let (mut width, mut height) = (0.0_f32, 0.0_f32);
        for digit in '0'..='9' {
            let widest = digit.to_string().repeat(places) + &limit;
            let widest = cx.text(&widest, None, TextStyle::Caption)?.size();
            width = width.max(widest.width());
            height = height.max(widest.height());
        }
        Ok(Size::new(width, height)?)
    }

    /// Where the counter may paint: its reserved `area` and the empty space
    /// before it, which is the rest of its line in a multiline editor and the
    /// gap after the suffix or the editing area `inner` in a single-line one.
    fn counter_clip(&self, area: Rect, inner: Rect) -> Result<Rect, RuntimeError> {
        let left = if self.multi {
            inner.x()
        } else {
            let before = self.suffix_rect.get().unwrap_or(inner);
            before.x() + before.width()
        };
        let left = left.min(area.x());
        let width = area.x() + area.width() - left;
        rect(left, area.y(), width, area.height())
    }

    /// Reserves the leading icon, the suffix, the counter, the clear button
    /// and the reveal button inside the frame and sets the editing area to
    /// what is left; with none of them, the editing area is the padded frame
    /// as before. From the end inwards: reveal button, clear button, counter,
    /// suffix; the leading icon sits at the start.
    pub(crate) fn place_adornments(
        &self,
        cx: &MeasureContext<'_>,
        size: Size,
    ) -> Result<(), RuntimeError> {
        let single = !self.multi;
        let reveal = self.concealed && self.revealable && single;
        let clear = self.clearable && single;
        let leading = self.leading.is_some() && single;
        let suffix = !self.suffix.is_empty() && single;
        self.reveal_rect.set(None);
        self.clear_rect.set(None);
        self.counter_rect.set(None);
        self.leading_rect.set(None);
        self.suffix_rect.set(None);
        if !reveal && !self.counter && !clear && !leading && !suffix {
            self.area.set(None);
            return Ok(());
        }
        let px = cx
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let py = self.inset_y(
            cx.metric(MetricRole::ControlPaddingY),
            size.height(),
            cx.text("Mg", None, self.style)?.size().height(),
        );
        let gap = cx.metric(MetricRole::IconGap);
        let (mut x, y) = (px, py);
        let mut w = (size.width() - 2.0 * px).max(0.0);
        let mut h = (size.height() - 2.0 * py).max(0.0);
        // A square icon button at the end, its slot reserved even while it is
        // not shown so the text never reflows.
        let end_button = |w: &mut f32| -> Result<Rect, RuntimeError> {
            let side = cx.metric(MetricRole::IconSize).min(h).min(*w / 2.0);
            let button = rect(x + *w - side, (size.height() - side) / 2.0, side, side)?;
            *w = (*w - side - gap).max(0.0);
            Ok(button)
        };
        if reveal {
            self.reveal_rect.set(Some(end_button(&mut w)?));
        }
        if clear {
            self.clear_rect.set(Some(end_button(&mut w)?));
        }
        if self.counter {
            let reserved = self.counter_size(cx)?;
            let width = reserved.width().min(w);
            let line = reserved.height().min(h);
            if self.multi {
                // A multiline editor keeps a caption line at its bottom.
                self.counter_rect
                    .set(Some(rect(x + w - width, y + h - line, width, line)?));
                h = (h - line - gap / 2.0).max(0.0);
            } else {
                self.counter_rect
                    .set(Some(rect(x + w - width, y, width, h)?));
                w = (w - width - gap).max(0.0);
            }
        }
        if suffix {
            let text = cx.text(&self.suffix, None, self.style)?;
            let width = text.size().width().min(w / 2.0);
            self.suffix_rect
                .set(Some(rect(x + w - width, y, width, h)?));
            w = (w - width - gap).max(0.0);
        }
        if leading {
            let side = cx.metric(MetricRole::IconSize).min(h).min(w / 2.0);
            self.leading_rect
                .set(Some(rect(x, (size.height() - side) / 2.0, side, side)?));
            x += side + gap;
            w = (w - side - gap).max(0.0);
        }
        self.area.set(Some(rect(x, y, w, h)?));
        Ok(())
    }

    /// Paints the leading icon, the suffix, the clear button and the
    /// modified mark.
    fn paint_adornments(&self, p: &mut Painter, size: Size) -> Result<(), DrawError> {
        let muted = p.color(ColorRole::Muted);
        if let (Some(icon), Some(area)) = (&self.leading, self.leading_rect.get()) {
            p.icon(icon.clone(), area, muted)?;
        }
        if let Some(area) = self.suffix_rect.get() {
            let [x, y, w, h] = area.values();
            let text = crate::shared::caption::fit_painted_line(
                p,
                &RichText::from(self.suffix.as_str()),
                w,
                self.style,
            )?;
            p.with_clip(area, |p| {
                text.paint(
                    p,
                    crate::Point::new(x, y + (h - text.size().height()).max(0.0) / 2.0)?,
                    muted,
                )
            })?;
        }
        if self.clear_shown()
            && let Some(button) = self.clear_rect.get()
        {
            if self.clear_hover {
                p.fill_shape(
                    button,
                    crate::shared::chrome::rounded(p.metric(MetricRole::CornerRadius))?,
                    p.color(ColorRole::ButtonHover),
                )?;
            }
            p.icon(
                Icon::Close,
                button,
                p.color(if self.clear_hover {
                    ColorRole::OnButton
                } else {
                    ColorRole::OnSurface
                }),
            )?;
        }
        if self.modified_indicator && self.dirty() {
            // A dot in the top end corner, inside the frame's padding, sized
            // from the focus ring so it scales with the theme's density.
            let side = (2.0 * p.metric(MetricRole::FocusWidth))
                .min(p.metric(MetricRole::ControlPaddingY))
                .max(1.0);
            let inset = p.metric(MetricRole::FocusWidth);
            let dot = Rect::new(size.width() - inset - side, inset, side, side)?;
            p.fill_shape(
                dot,
                crate::shared::chrome::rounded(side / 2.0)?,
                p.color(ColorRole::Primary),
            )?;
        }
        Ok(())
    }

    /// Whether the clear button is offered now: a clearable, editable field
    /// with text and no composition in progress.
    pub(crate) fn clear_shown(&self) -> bool {
        self.clearable
            && !self.multi
            && self.enabled
            && !self.locked()
            && !self.text.is_empty()
            && self.preedit.is_none()
    }

    // Vertical scrollbar geometry inside `inner` for a wrapped text extent:
    // the track hit strip, the visible thumb and the maximum scroll offset. This is
    // the scroll areas' own bar, so it comes from the shared geometry. Absent unless
    // the text overflows an editor that scrolls vertically.
    fn bar_geometry(
        &self,
        inner: Rect,
        extent: f32,
    ) -> Result<Option<scrollbar::ScrollbarGeometry>, crate::GeometryError> {
        let [_, _, iw, ih] = inner.values();
        if !self.multi || !self.enabled || extent - ih <= 0.0 || ih <= 0.0 || iw <= 0.0 {
            return Ok(None);
        }
        scrollbar::geometry(
            self.bar_extents.get(),
            inner,
            true,
            extent,
            self.scroll.get()[1],
            0.0,
        )
        .map(Some)
    }

    // The same geometry from the retained arrangement, for input and hit testing.
    pub(crate) fn bar(&self) -> Result<Option<scrollbar::ScrollbarGeometry>, crate::GeometryError> {
        let prepared = self.prepared.borrow();
        let Some(p) = prepared.as_ref() else {
            return Ok(None);
        };
        self.bar_geometry(p.inner, p.layout.size().height())
    }

    pub(crate) fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let px = p
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let py = self.inset_y(
            p.metric(MetricRole::ControlPaddingY),
            size.height(),
            p.text("Mg", None, self.style)?.size().height(),
        );
        let inner = Rect::new(
            px,
            py,
            (size.width() - 2.0 * px).max(0.0),
            (size.height() - 2.0 * py).max(0.0),
        )?;
        let inner = self.area.get().unwrap_or(inner);
        let [_, _, w, _] = inner.values();
        let (text, composition) = self.display();
        let wrap = self.multi.then_some(w.max(1.0));
        let layout = p.text(&text, wrap, self.style)?;
        let selection = self.display_selection(&layout);
        let caret = selection.caret(&layout)?;
        let horizontal = Horizontal::new(&layout, wrap, caret.width(), w);
        let caret = horizontal.caret(caret)?;
        let origin = self.position(&layout, inner, caret, horizontal);
        if !self.embedded {
            field_frame(
                p,
                Rect::from_size(size),
                self.focused,
                self.rejected.is_some() || self.rejection.is_some(),
                self.hovered && self.enabled,
            )?;
        }
        p.with_clip(inner, |p| -> Result<(), DrawError> {
            if self.text.is_empty() && self.preedit.is_none() && !self.placeholder.text().is_empty()
            {
                let content = self.placeholder.display();
                let hint = if self.multi {
                    p.rich_text(&content, Some(w.max(1.0)), self.style)?
                } else {
                    crate::shared::caption::fit_painted_line(p, &content, w, self.style)?
                };
                hint.paint(
                    p,
                    crate::Point::new(origin[0], origin[1])?,
                    p.color(ColorRole::Muted),
                )?;
            }
            let selection_rects = selection.rectangles(&layout)?;
            for r in &selection_rects {
                p.fill_rect(
                    r.offset(origin[0], origin[1])?,
                    p.color(ColorRole::TextSelection),
                );
            }
            layout.paint(
                p,
                crate::Point::new(origin[0], origin[1])?,
                p.color(if self.enabled {
                    ColorRole::OnSurface
                } else {
                    ColorRole::Muted
                }),
            )?;
            for r in selection_rects {
                p.with_clip(r.offset(origin[0], origin[1])?, |p| {
                    layout.paint(
                        p,
                        crate::Point::new(origin[0], origin[1])?,
                        p.color(ColorRole::OnTextSelection),
                    )
                })?;
            }
            if let Some(range) = composition {
                for r in
                    TextSelection::snapped(&layout, range.start, range.end).rectangles(&layout)?
                {
                    let [x, y, w, h] = r.values();
                    p.fill_line(
                        Rect::new(origin[0] + x, origin[1] + y + h - 1.0, w, 1.0)?,
                        p.color(ColorRole::Primary),
                    );
                }
            }
            if self.focused
                && !self.locked()
                && self.blink
                && self
                    .preedit
                    .as_ref()
                    .is_none_or(|(t, _)| t.cursor_byte_range().is_some())
            {
                p.fill_rect(
                    caret.offset(origin[0], origin[1])?,
                    p.color(ColorRole::OnSurface),
                );
            }
            Ok(())
        })?;
        if let Some(bar) = self.bar_geometry(inner, layout.size().height())? {
            let active = self.bar_hover || self.bar_drag.is_some();
            bar.paint(p, active);
        }
        if self.counter
            && let Some(area) = self.counter_rect.get()
        {
            let [x, y, cw, ch] = area.values();
            let clip = self.counter_clip(area, inner)?;
            let count = crate::shared::caption::fit_painted_line(
                p,
                &RichText::from(self.counter_text()),
                clip.width().min(cw),
                TextStyle::Caption,
            )?;
            let role = if !self.enabled {
                ColorRole::Muted
            } else if self.counter_over() {
                ColorRole::Error
            } else {
                ColorRole::Muted
            };
            p.with_clip(clip, |p| {
                count.paint(
                    p,
                    crate::Point::new(
                        x + cw - count.size().width(),
                        y + (ch - count.size().height()).max(0.0) / 2.0,
                    )?,
                    p.color(role),
                )
            })?;
        }
        if self.concealed
            && self.revealable
            && let Some(button) = self.reveal_rect.get()
        {
            if self.reveal_hover && self.enabled {
                p.fill_shape(
                    button,
                    crate::shared::chrome::rounded(p.metric(MetricRole::CornerRadius))?,
                    p.color(ColorRole::ButtonHover),
                )?;
            }
            p.icon(
                if self.revealed {
                    Icon::VisibilityOff
                } else {
                    Icon::Visibility
                },
                button,
                p.color(if !self.enabled {
                    ColorRole::Muted
                } else if self.reveal_hover {
                    ColorRole::OnButton
                } else {
                    ColorRole::OnSurface
                }),
            )?;
        }
        self.paint_adornments(p, size)?;
        *self.prepared.borrow_mut() = Some(Prepared {
            layout,
            inner,
            origin,
            horizontal,
        });
        Ok(())
    }

    pub(crate) fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        let count = self.text.graphemes(true).count();
        if self.concealed {
            // Concealed content never leaves the field: only its length.
            d.properties
                .insert("concealed".into(), InspectValue::Bool(true));
            d.properties
                .insert("length".into(), InspectValue::Number(count as f64));
            if self.revealable {
                d.properties
                    .insert("revealed".into(), InspectValue::Bool(self.revealed));
            }
        } else {
            d.properties
                .insert("text".into(), InspectValue::Text(self.text.clone()));
        }
        if !self.placeholder.text().is_empty() {
            d.properties.insert(
                "placeholder".into(),
                InspectValue::Text(self.placeholder.text().to_owned()),
            );
        }
        if self.required {
            d.properties
                .insert("required".into(), InspectValue::Bool(true));
        }
        if let Some(min) = self.min_length {
            d.properties
                .insert("min_length".into(), InspectValue::Number(min as f64));
        }
        if let Some(max) = self.max_length {
            d.properties
                .insert("max_length".into(), InspectValue::Number(max as f64));
        }
        if self.counter {
            d.properties
                .insert("counter".into(), InspectValue::Text(self.counter_text()));
        }
        d.properties
            .insert("multiline".into(), InspectValue::Bool(self.multi));
        d.properties
            .insert("read_only".into(), InspectValue::Bool(self.read_only));
        if let Some(error) = self.rejected {
            d.properties.insert(
                "binding_error".into(),
                InspectValue::Text(error.to_string()),
            );
        }
        if let Some(error) = &self.rejection {
            // A normalizer's message may quote the entered text, so a
            // concealed field reports only that a save was refused.
            if self.concealed {
                d.properties
                    .insert("validation_refused".into(), InspectValue::Bool(true));
            } else {
                d.properties.insert(
                    "validation_error".into(),
                    InspectValue::Text(error.to_string()),
                );
            }
        }
        if self.drafting() {
            d.properties
                .insert("dirty".into(), InspectValue::Bool(self.dirty()));
        }
        if self.modified_indicator {
            d.properties
                .insert("modified_indicator".into(), InspectValue::Bool(true));
        }
        if self.clearable && !self.multi {
            d.properties
                .insert("clear_shown".into(), InspectValue::Bool(self.clear_shown()));
        }
        if !self.suffix.is_empty() && !self.multi {
            d.properties
                .insert("suffix".into(), InspectValue::Text(self.suffix.clone()));
        }
        if self.leading.is_some() && !self.multi {
            d.properties
                .insert("leading_icon".into(), InspectValue::Bool(true));
        }
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.enabled));
        if !self.concealed {
            d.properties.insert(
                "selection".into(),
                InspectValue::Text(format!(
                    "{}..{}",
                    self.selection.get().anchor_byte(),
                    self.selection.get().focus_byte()
                )),
            );
        }
        d.properties.insert(
            "composing".into(),
            InspectValue::Bool(self.preedit.is_some()),
        );
        d.properties.insert(
            "scroll_x".into(),
            InspectValue::Number(f64::from(self.scroll.get()[0])),
        );
        d.properties.insert(
            "scroll_y".into(),
            InspectValue::Number(f64::from(self.scroll.get()[1])),
        );
        d.properties.insert(
            "typography".into(),
            InspectValue::Text(format!("{:?}", self.style)),
        );
        d.validation.interactive = self.enabled;
        let mut semantics = Semantics::new(if self.multi {
            SemanticRole::MultilineTextInput
        } else {
            SemanticRole::TextInput
        });
        if self.dirty() && !self.modified_text.is_empty() {
            // An unsaved draft is described, whether or not it is painted.
            semantics = semantics.description(self.modified_text.clone());
        }
        d.semantics = Some(
            semantics
                .protected(self.concealed)
                .value(SemanticValue::Text(self.text.clone()))
                .required(self.required)
                .read_only(self.locked())
                .invalid(self.rejected.is_some() || self.rejection.is_some())
                .disabled(!self.enabled)
                .enabled_actions((!self.locked()).then_some(SemanticAction::SetValue)),
        );
        d
    }
}
