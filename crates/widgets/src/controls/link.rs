//! A text-sized navigation control that activates like a button.
use crate::shared::caption::offered_width;
use crate::shared::{
    access::Access,
    adopt::adopt,
    chrome::control_shape,
    press::Press,
    support::{invalidation, leaf},
};
use crate::*;
use std::cell::RefCell;

type ActivateFn = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;

/// When a [`Link`] draws its underline.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum LinkUnderline {
    /// Underline only while the pointer is over the enabled link. The default,
    /// for links that stand alone in a layout and are recognizable by their
    /// color and placement.
    #[default]
    Hover,
    /// Underline whenever the link is enabled, for links that sit among
    /// ordinary text, where color alone may not set them apart.
    Always,
}

/// A navigation control presented as link text, such as "Show in mixer" or
/// "Go to settings", whose destination is the application's.
///
/// A link activates exactly like [`Button`]: a matching primary press and
/// release inside activates once, release outside, Escape or context loss
/// cancels, unmodified Enter and Space activate on the matched release and ignore OS
/// repeats, and whichever of the pointer and a key arms first owns the gesture.
/// The callback runs on the UI thread in the event phase, may write bindings
/// and propagates its error. A typical destination is a reveal through
/// [`EventContext::request_reveal`].
///
/// Only the presentation differs from a button. A link is text-sized, in body
/// typography by default, with no resting fill or minimum width. Each side
/// reserves [`MetricRole::FocusWidth`] plus twice [`Painter::FOCUS_CONTRAST_WIDTH`]
/// for the single outline and clear space. Zero focus width removes this inset.
/// In a narrow allocation a plain caption ends in an ellipsis inside this inset,
/// and styled text clips there, or shows its first line plain when it is too large
/// to prepare whole; the name keeps the full text.
/// The text uses
/// [`ColorRole::Link`] and is underlined while hovered, or always with
/// [`LinkUnderline::Always`]. A press shows a [`ColorRole::SurfaceHover`]
/// fill, keyboard focus the usual [`ColorRole::FocusRing`] ring, and an enabled
/// link shows [`CursorIcon::Pointer`]. A disabled link is drawn in
/// [`ColorRole::Muted`] without an underline, is not a Tab stop and leaves
/// pointer input to its ancestors.
///
/// The text is laid out on one line, as a button's caption is. A link inside a
/// paragraph of rich text, wrapping with it, is not provided.
///
/// Inspection reports [`SemanticRole::Link`] named by the text, with
/// [`SemanticAction::Activate`] while enabled.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Link, LinkUnderline, Runtime, SemanticRole};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let opened = ui.signal(false);
/// let target = opened.clone();
/// ui.mount_tree(Element::new(
///     "settings-link",
///     Link::new("Go to settings", move |_| target.set(true))
///         .underline(LinkUnderline::Always),
/// ))?;
/// let snapshot = ui.inspect();
/// let link = snapshot
///     .components
///     .iter()
///     .find(|item| item.key == "settings-link")
///     .and_then(|item| item.details.semantics.as_ref())
///     .expect("a link reports semantics");
/// assert_eq!(link.role, SemanticRole::Link);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the link under the same key applies its text or text binding,
/// adornments, style, underline, enablement and action; hover and an armed activation are
/// retained while it stays enabled. Links show no delayed tooltip help of their
/// own; wrap them in [`Tooltip`](crate::Tooltip) when help is needed.
#[must_use]
pub struct Link {
    caption: Caption,
    action: ActivateFn,
    access: Access,
    underline: LinkUnderline,
    style: TextStyle,
    press: Press,
    prepared: RefCell<Option<TextLayout>>,
}
description_debug!(Link);
impl Link {
    /// Creates an enabled link showing `text`, whose callback expresses the
    /// navigation.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The text is a [`TextSource`]: fixed plain or rich content, such as text
    /// with an icon, or a binding the link follows. Its plain text names it in
    /// inspection; the underline spans the whole content. Explicit icon slots
    /// stay when the text changes.
    pub fn new(
        text: impl Into<TextSource>,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            caption: Caption::new(text),
            action: Box::new(action),
            access: Access::default(),
            underline: LinkUnderline::default(),
            style: TextStyle::Body,
            press: Press::default(),
            prepared: RefCell::new(None),
        }
    }
    /// Sets the leading icon with a themed gap, preserved across caption updates.
    /// Repeated calls replace this slot; compose multiple icons in [`RichText`].
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.leading = Some(icon.into());
        self
    }
    /// Sets the trailing icon with a themed gap, such as an arrow for a link.
    /// It survives caption updates. Repeated calls replace this slot; compose
    /// multiple icons in [`RichText`].
    pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.trailing = Some(icon.into());
        self
    }
    fn is_enabled(&self) -> bool {
        self.access.mode().is_available()
    }
    /// Sets when the link's own interaction underline is drawn. Default
    /// [`LinkUnderline::Hover`].
    ///
    /// Hovering and unhovering stay paint-only without reshaping the caption.
    /// Any [`TextSpan::underline`] already set inside rich caption content
    /// draws independently of this interaction underline; pass plain text or
    /// non-underlined spans to avoid doubling the underline.
    pub fn underline(mut self, underline: LinkUnderline) -> Self {
        self.underline = underline;
        self
    }
    /// Sets the typography, for example [`TextStyle::Caption`] for a link in
    /// supporting text. Default [`TextStyle::Body`].
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }
    /// Disables activation and automatic focus for this description.
    /// Equivalent to `enabled(false)`; later permissions cannot lift the denial.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation with a fixed or reactive permission. Enabled by default.
    /// Repeated calls combine restrictions; every condition must allow.
    /// Revocation cancels armed input and releases focus at the next update.
    /// Same-key redescription replaces the permission with the new description's.
    /// A binding from another runtime fails the update with [`RuntimeError::ForeignRuntime`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.access.enable(permission);
        self
    }
}
impl Component for Link {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let layout = self.caption.reconcile(next.caption) | adopt(&mut self.style, next.style);
        let paint = self.access.reconcile(next.access) | adopt(&mut self.underline, next.underline);
        if !self.is_enabled() {
            self.press.end();
        }
        self.action = next.action;
        invalidation(layout, paint)
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        // Enabled links own activation; disabled ones leave the pointer alone.
        self.is_enabled().then_some(CursorIcon::Pointer)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.press.hover_changed(cx, hovered);
    }
    fn focusable(&self) -> bool {
        self.is_enabled()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.press.release_ended(cx);
        self.access.read(cx)?;
        self.press.settle(cx, self.is_enabled());
        if self.caption.update_paint(cx)? {
            cx.request_layout();
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let text = self.caption.measure(cx, available.width(), self.style)?;
        let size = link_size(cx, text)?;
        Ok(Size::new(
            offered_width(size.width(), available),
            size.height(),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        leaf(cx)?;
        let m = cx.measurement();
        *self.prepared.borrow_mut() =
            Some(self.caption.fit(m, link_text_width(m, size), self.style)?);
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (activated, outcome) = self.press.pointer(cx, event, self.is_enabled())?;
        if activated {
            (self.action)(cx)?;
        }
        Ok(outcome)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let (activated, outcome) = self.press.keyboard(cx, event, keys, self.is_enabled());
        if activated {
            (self.action)(cx)?;
        }
        Ok(outcome)
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let Some(text) = self.prepared.borrow().clone() else {
            return Ok(());
        };
        let state = if self.is_enabled() {
            LinkPaint::Enabled {
                pressed: self.press.pressed(),
                focused: self.press.focused(),
                underline: self.press.hovered() || self.underline == LinkUnderline::Always,
            }
        } else {
            LinkPaint::Disabled
        };
        paint_link(painter, size, &text, state)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        details
            .properties
            .insert("enabled".into(), InspectValue::Bool(self.is_enabled()));
        details.properties.insert(
            "underline".into(),
            InspectValue::Text(
                match self.underline {
                    LinkUnderline::Hover => "hover",
                    LinkUnderline::Always => "always",
                }
                .into(),
            ),
        );
        self.caption.report_fit(&mut details);
        details.validation.interactive = self.is_enabled();
        details.semantics = Some(link_semantics(self.caption.text(), self.is_enabled()));
        details
    }
}

/// The semantics of a link-like control: [`SemanticRole::Link`] named by its
/// text, activatable while enabled. Shared with breadcrumb segments.
pub(crate) fn link_semantics(text: &str, enabled: bool) -> Semantics {
    Semantics::new(SemanticRole::Link)
        .name(text)
        .disabled(!enabled)
        .enabled_actions([SemanticAction::Activate])
}

/// The minimum allocation that keeps a complete caption inside the focus outline.
pub(crate) fn link_size(cx: &MeasureContext<'_>, text: Size) -> Result<Size, RuntimeError> {
    let pad = 2.0 * crate::shared::support::text_focus_inset(cx);
    Ok(Size::new(text.width() + pad, text.height() + pad)?)
}

/// The width [`paint_link`] leaves the text of an activatable link in `size`.
pub(crate) fn link_text_width(cx: &MeasureContext<'_>, size: Size) -> f32 {
    (size.width() - 2.0 * crate::shared::support::text_focus_inset(cx)).max(0.0)
}

/// How [`paint_link`] presents a link-like control.
#[derive(Clone, Copy)]
pub(crate) enum LinkPaint {
    /// An activatable link in its current input state.
    Enabled {
        pressed: bool,
        focused: bool,
        underline: bool,
    },
    /// A link that cannot be activated: muted, without an underline.
    Disabled,
    /// Plain text in the surface color, such as a breadcrumb's current
    /// location, which is not a link.
    Plain,
}

/// Paints link text centered in `size` with the press fill, focus ring and
/// underline that [`Link`] documents. Shared with breadcrumb segments so the
/// two link presentations cannot drift apart.
pub(crate) fn paint_link(
    painter: &mut Painter,
    size: Size,
    text: &TextLayout,
    state: LinkPaint,
) -> Result<(), DrawError> {
    let rect = Rect::from_size(size);
    let shape = control_shape(painter)?;
    if let LinkPaint::Enabled {
        pressed, focused, ..
    } = state
    {
        // The pressed fill and the focus outline are one silhouette.
        let ring = Length::new(painter.metric(MetricRole::FocusWidth))?;
        let ring_color = painter.color(ColorRole::FocusRing);
        let fill = painter.color(ColorRole::SurfaceHover);
        let style = match (pressed, focused) {
            (true, true) => Some(ShapeStyle::fill(fill).with_border(ring, ring_color)),
            (true, false) => Some(ShapeStyle::fill(fill)),
            (false, true) => Some(ShapeStyle::border(ring, ring_color)),
            (false, false) => None,
        };
        if let Some(style) = style {
            painter.draw_shape(rect, shape, style)?;
        }
    }
    let color = painter.color(match state {
        LinkPaint::Enabled { .. } => ColorRole::Link,
        LinkPaint::Disabled => ColorRole::Muted,
        LinkPaint::Plain => ColorRole::OnSurface,
    });
    let area = if matches!(state, LinkPaint::Plain) {
        rect
    } else {
        rect.inset(Length::new(crate::shared::support::text_focus_inset(
            painter,
        ))?)
    };
    let x = area.x() + crate::shared::support::centered(area.width(), text.size().width());
    let y = area.y() + crate::shared::support::centered(area.height(), text.size().height());
    painter.with_clip(area, |painter| {
        text.paint(painter, crate::Point::new(x, y)?, color)?;
        if let LinkPaint::Enabled {
            underline: true, ..
        } = state
        {
            let thickness = crate::shared::chrome::mark_thickness(painter, 1.0);
            // One stroke width below the baseline, kept inside the allocation.
            let below = text
                .first_baseline()
                .map_or(text.size().height(), |baseline| baseline + thickness);
            let line = Rect::new(
                x,
                (y + below).min(size.height() - thickness).max(0.0),
                text.size().width(),
                thickness,
            )
            .map_err(DrawError::from)?;
            painter.fill_line(line, color);
        }
        Ok(())
    })
}
