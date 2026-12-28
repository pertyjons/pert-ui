//! A compact keyed label, optionally with a remove action the owner handles.
use crate::shared::caption::offered_width;
use crate::shared::{
    access::Access,
    chrome::{LineAlign, paint_line, rounded},
    name::OptionalName,
    press::Press,
    support::{centered, invalidation, leaf, text_focus_inset},
};
use crate::*;
use std::cell::RefCell;

type RemoveFn = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;
/// The label layout, and the area of the remove button and its icon.
struct Prepared {
    label: TextLayout,
    label_clip: Rect,
    close: Option<Rect>,
    remove_hit: Option<Rect>,
}

/// A compact, pill-shaped label for a tag, a filter or a chosen item, with an
/// optional leading icon and an optional remove action.
///
/// A static chip ([`Chip::new`]) is presentation only: it takes no Tab stop,
/// ignores pointer input so an ancestor can handle it, and reports
/// [`SemanticRole::Label`] with its text as the name.
///
/// A removable chip ([`Chip::removable`]) adds a trailing remove button inside
/// the chip and becomes one Tab stop. A matched primary press and release on
/// the remove button, or a fresh Delete or Backspace press while the chip has
/// focus, runs the remove callback once. OS repeats are ignored, so holding
/// Delete removes one chip per press. An armed pointer removal owns the gesture;
/// interleaved Delete/Backspace presses do not request another removal.
/// Escape or releasing outside the button
/// cancels a press. The callback only reports the request: the owner holds the
/// data, removes the item and describes its chips again without it. The chip
/// never removes itself.
///
/// Chips are identified by their element key, never by their label, so an owner
/// that rebuilds its chips in a [`Wrap`] keeps each chip's state and focus when
/// labels change or items are reordered. When the focused removable chip
/// disappears from the owner's new description, focus moves to the next chip
/// in the previous order, then to the previous chip, then to the nearest
/// focusable ancestor such as the owning control (see
/// [`Component::focus_siblings_on_removal`]).
///
/// Colors are the secondary container roles; size follows body text with the
/// themed chip padding. Removable chips reserve room for the focus outline and clearance
/// above and below the caption and at the rounded end of the remove target,
/// even while unfocused. Inspection reports
/// `text` and `removable`, and a removable, enabled chip lists
/// [`SemanticAction::Dismiss`]. A constrained allocation reserves the trailing
/// removal target before shortening the label with an ellipsis beside its leading icon. Tiny
/// allocations bound the target and glyph to the chip; inspection keeps the
/// complete label and removal name even when the text cannot fit.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Chip, Element, Icon, Runtime, Wrap};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let tags = ui.signal(vec!["red".to_owned(), "green".to_owned()]);
/// let mut row: Vec<Element> = tags
///     .get()?
///     .into_iter()
///     .map(|tag| {
///         let (tags, removed) = (tags.clone(), tag.clone());
///         // The key is the item's identity; the label is presentation.
///         Element::new(tag.clone(), Chip::removable(tag, move |_| {
///             // The owner's data loses the item; its next description drops the chip.
///             let mut list = tags.get()?;
///             list.retain(|tag| *tag != removed);
///             tags.set(list)
///         }))
///     })
///     .collect();
/// row.push(Element::new("hint", Chip::new("new").leading_icon(Icon::Add)));
/// ui.mount_tree(Element::new("tags", Wrap::new(row)))?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Chip {
    caption: Caption,
    remove: Option<RemoveFn>,
    /// The application's remove name, or `None` for the string table's
    /// message naming the chip.
    remove_name: OptionalName,
    /// The string table the default remove name comes from.
    strings: crate::UiStrings,
    access: Access,
    hovered_remove: bool,
    /// A press on the remove button.
    press: Press,
    prepared: RefCell<Option<Prepared>>,
}
description_debug!(Chip);
impl Chip {
    /// Creates a static chip: a label with chip styling and no Tab stop.
    ///
    /// The text is a [`TextSource`]: fixed plain or rich content, or a binding
    /// the chip follows, such as a count or a translated tag. Its plain text
    /// names the chip and its default remove name.
    pub fn new(text: impl Into<TextSource>) -> Self {
        Self {
            caption: Caption::new(text),
            remove: None,
            remove_name: OptionalName::default(),
            strings: crate::UiStrings::english(),
            access: Access::default(),
            hovered_remove: false,
            press: Press::default(),
            prepared: RefCell::new(None),
        }
    }
    /// Creates a removable chip whose remove button, Delete and Backspace call
    /// `on_remove` on the UI thread.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The callback runs once per request in the event phase and may write
    /// bindings; an error propagates to the caller of the input method. It
    /// should remove the item from the owner's data, after which the owner's next
    /// description drops this chip.
    pub fn removable(
        text: impl Into<TextSource>,
        on_remove: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            remove: Some(Box::new(on_remove)),
            ..Self::new(text)
        }
    }
    /// Sets the leading icon with the themed gap. Repeated calls replace this
    /// slot; it stays when the text changes.
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.leading = Some(icon.into());
        self
    }
    /// Sets the remove button's name for inspection with a [`TextSource`]:
    /// fixed text, a binding the name follows, or a
    /// [`StringRole`](crate::StringRole) of the installed string table; only
    /// its plain text is used, and a bound or role name is read in the chip's
    /// update. By default the installed [`UiStrings`](crate::UiStrings) supply
    /// it through [`StringRole::RemoveItem`](crate::StringRole::RemoveItem),
    /// "Remove" followed by the chip's text in English, and a replaced table
    /// renames it. Re-describing the chip applies a changed name; the same
    /// binding or role keeps the text already read. An empty name leaves the
    /// default. Ignored by a static chip.
    pub fn remove_name(mut self, name: impl Into<TextSource>) -> Self {
        self.remove_name.set(name);
        self
    }
    /// Shows a removable chip without its remove action: no Tab stop, no remove
    /// button and muted text. Default is enabled.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts removal with a fixed or reactive permission; allowed by default.
    /// Repeated calls combine restrictions. Revocation cancels an armed removal,
    /// removes the close button and releases focus at update. Static chips remain
    /// presentation only. Same-key redescription replaces the permission.
    /// A binding from another runtime fails the update with [`RuntimeError::ForeignRuntime`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.access.enable(permission);
        self
    }
    fn is_enabled(&self) -> bool {
        self.access.mode().is_available()
    }
    fn can_remove(&self) -> bool {
        self.remove.is_some() && self.is_enabled()
    }
    fn leading_padding(&self, cx: &MeasureContext<'_>) -> f32 {
        let pad = cx.metric(MetricRole::ControlPaddingX);
        if self.can_remove() {
            pad.max(2. * text_focus_inset(cx))
        } else {
            pad
        }
    }
    // Keep the square target inside the curved end of the pill.
    fn trailing_padding(cx: &MeasureContext<'_>) -> f32 {
        (cx.metric(MetricRole::ControlPaddingX) / 2.).max(2. * text_focus_inset(cx))
    }
    /// The remove button's square at the trailing end of a chip of `size`.
    fn remove_rect(&self, size: Size, cx: &MeasureContext<'_>) -> Option<Rect> {
        if !self.can_remove() {
            return None;
        }
        let icon = cx
            .metric(MetricRole::IconSize)
            .min(size.height())
            .min(size.width());
        let right = (size.width() - Self::trailing_padding(cx)).max(icon);
        Rect::new(right - icon, centered(size.height(), icon), icon, icon).ok()
    }
    fn remove_area(&self) -> Option<Rect> {
        self.prepared
            .borrow()
            .as_ref()
            .and_then(|prepared| prepared.remove_hit)
    }
    fn remove_label(&self) -> String {
        self.remove_name.text().map_or_else(
            || {
                self.strings.format(crate::UiMessage::RemoveItem {
                    item: self.caption.text(),
                })
            },
            str::to_owned,
        )
    }
    fn request_removal(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if self.can_remove()
            && let Some(remove) = &mut self.remove
        {
            remove(cx)?;
        }
        Ok(())
    }
}
impl Component for Chip {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let removable = self.remove.is_some() || next.remove.is_some();
        let access_changed = self.access.reconcile(next.access);
        // Only a removable chip has room for the button to give up.
        let layout = self.caption.reconcile(next.caption)
            | (self.remove.is_some() != next.remove.is_some())
            | (removable && access_changed);
        let paint = self.remove_name.reconcile(next.remove_name) | access_changed;
        self.remove = next.remove;
        if !self.can_remove() {
            self.press.end();
            self.hovered_remove = false;
        }
        invalidation(layout, paint)
    }
    fn focusable(&self) -> bool {
        self.can_remove()
    }
    fn focus_siblings_on_removal(&self) -> bool {
        true
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.can_remove().then_some(CursorIcon::Default)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.press.release_ended(cx);
        let before = self.is_enabled();
        self.access.read(cx)?;
        if self.is_enabled() != before && self.remove.is_some() {
            cx.request_layout();
        }
        self.hovered_remove &= self.can_remove();
        self.press.settle(cx, self.can_remove());
        self.caption.update(cx)?;
        if self.remove.is_some() {
            self.remove_name.update(cx)?;
            if self.remove_name.text().is_none() {
                self.strings = cx.strings()?;
            }
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let text = self
            .caption
            .measure(cx, available.width(), TextStyle::Body)?;
        let frame = ControlBox::new(cx, ControlBoxKind::Chip);
        if !self.can_remove() {
            let size = frame.size(text)?;
            return Ok(Size::new(
                offered_width(size.width(), available),
                size.height(),
            )?);
        }
        let icon = cx.metric(MetricRole::IconSize);
        let pad_y = frame.padding_y().max(text_focus_inset(cx));
        let content = text.height().max(icon);
        // Share the framed control's allowance for single-line pixel rounding
        // when the focus outline and clearance fit within its padding.
        let framed = ControlBox::new(cx, ControlBoxKind::Framed);
        let mut height = content + 2. * pad_y;
        if pad_y <= framed.padding_y() {
            height = height.min(framed.height(content));
        }
        Ok(Size::new(
            offered_width(
                self.leading_padding(cx)
                    + text.width()
                    + cx.metric(MetricRole::IconGap)
                    + icon
                    + Self::trailing_padding(cx),
                available,
            ),
            height,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        leaf(cx)?;
        let m = cx.measurement();
        let close = self.remove_rect(size, m);
        // Keep the original trailing click area when focus clearance moves the icon inward.
        let remove_hit = close
            .as_ref()
            .map(|icon| {
                let right = (size.width() - m.metric(MetricRole::ControlPaddingX) / 2.)
                    .max(icon.x() + icon.width());
                Rect::new(icon.x(), icon.y(), right - icon.x(), icon.height())
            })
            .transpose()?;
        let left = self.leading_padding(m).min(size.width());
        let right = close
            .as_ref()
            .map_or(size.width() - left, |rect| {
                rect.x() - m.metric(MetricRole::IconGap)
            })
            .max(left)
            .min(size.width());
        let label_clip = Rect::new(left, 0.0, right - left, size.height())?;
        let label = self.caption.fit(m, label_clip.width(), TextStyle::Body)?;
        *self.prepared.borrow_mut() = Some(Prepared {
            label,
            label_clip,
            remove_hit,
            close,
        });
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && std::mem::take(&mut self.hovered_remove) {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.can_remove() {
            return Ok(InputOutcome::Ignored);
        }
        let over = match (cx.size(), cx.to_local(event.position())) {
            (Some(_), Some(point)) if event.kind() != PointerKind::Leave && !event.is_outside() => {
                self.remove_area().is_some_and(|rect| rect.contains(point))
            }
            _ => false,
        };
        if over != self.hovered_remove {
            self.hovered_remove = over;
            cx.invalidate(Invalidation::Paint);
        }
        // Beside the button the chip answers the pointer without a press.
        if self.press.pressed()
            || (over && event.kind() == PointerKind::Press(PointerButton::Primary))
        {
            let (released, outcome) = self.press.pointer(cx, event, true)?;
            if released && over {
                self.request_removal(cx)?;
            }
            return Ok(outcome);
        }
        Ok(match event.kind() {
            PointerKind::Press(PointerButton::Primary) | PointerKind::Move | PointerKind::Leave => {
                InputOutcome::Handled
            }
            _ => InputOutcome::Ignored,
        })
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !self.can_remove() {
            return Ok(InputOutcome::Ignored);
        }
        match control {
            KeyCode::Delete | KeyCode::Backspace
                if keys.chord_modifiers(event) == Modifiers::default() =>
            {
                if event.transition == KeyTransition::Pressed && !self.press.pressed() {
                    self.request_removal(cx)?;
                }
                Ok(InputOutcome::Handled)
            }
            KeyCode::Escape => Ok(self.press.keyboard(cx, event, keys, true).1),
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let rect = Rect::from_size(size);
        let shape = rounded(size.height() / 2.0)?;
        let fill = painter.color(ColorRole::SecondaryContainer);
        let mut style = ShapeStyle::fill(fill);
        let ring = self.press.focused() && self.can_remove();
        if ring {
            // The focus outline, as one silhouette with the fill.
            style = style.with_border(
                Length::new(painter.metric(MetricRole::FocusWidth))?,
                painter.color(ColorRole::FocusRing),
            );
        }
        painter.draw_shape(rect, shape, style)?;
        let foreground = if self.remove.is_some() && !self.is_enabled() {
            painter.color(ColorRole::Muted)
        } else {
            painter.color(ColorRole::OnSecondaryContainer)
        };
        let prepared = self.prepared.borrow();
        let Some(prepared) = prepared.as_ref() else {
            return Ok(());
        };
        paint_line(
            painter,
            &prepared.label,
            prepared.label_clip,
            LineAlign::Left,
            foreground,
        )?;
        if let Some(button) = prepared.close {
            if self.hovered_remove || self.press.pressed() {
                let role = if self.press.pressed() {
                    ColorRole::ButtonPressed
                } else {
                    ColorRole::SurfaceHover
                };
                painter.fill_shape(button, rounded(button.width() / 2.0)?, painter.color(role))?;
            }
            let color = if self.press.pressed() {
                painter.color(ColorRole::OnButtonPressed)
            } else {
                foreground
            };
            painter.icon(Icon::Close, button, color)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        self.caption.report_fit(&mut details);
        details.properties.insert(
            "removable".into(),
            InspectValue::Bool(self.remove.is_some()),
        );
        details.validation.interactive = self.can_remove();
        let mut semantics = Semantics::new(SemanticRole::Label).name(self.caption.text());
        if self.remove.is_some() {
            semantics = semantics
                .description(self.remove_label())
                .disabled(!self.is_enabled())
                .enabled_actions([SemanticAction::Dismiss]);
        }
        details.semantics = Some(semantics);
        details
    }
}
