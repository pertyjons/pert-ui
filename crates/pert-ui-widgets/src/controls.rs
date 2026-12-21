//! Standard text and activation controls with shared typography and interaction.
use crate::ActivationState;
use crate::popover::{HelpTimer, arrange_help, help_panel};
use crate::support::centered;
use crate::support::{activation_key, key_result, pointer_result};
use crate::*;
use std::cell::{Cell, RefCell};

/// Adds replaceable control adornments without changing the caption itself.
pub(crate) fn adorned_content<'a>(
    content: &'a RichText,
    leading: Option<&IconSource>,
    trailing: Option<&IconSource>,
) -> std::borrow::Cow<'a, RichText> {
    if leading.is_none() && trailing.is_none() {
        return std::borrow::Cow::Borrowed(content);
    }
    let mut result = content.clone();
    if let Some(icon) = leading {
        result = result.leading_icon(icon.clone());
    }
    if let Some(icon) = trailing {
        result = result.trailing_icon(icon.clone());
    }
    std::borrow::Cow::Owned(result)
}

/// A retained text label with automatic width wrapping and default body typography.
/// Its text is a [`TextSource`]: fixed plain or rich content, or a binding the
/// label follows. Shaping/rasterization occurs only for changed
/// content, allocation, scale or style. Font roles come from the runtime's
/// [`FontSource`] (operating-system fonts by default under `App::new`, or an
/// explicit fixed source); `Runtime::fonts` can override them. Rich labels add spans
/// and shared font icons without creating extra focus targets.
///
/// [`Self::overflow`] keeps the label on one line and replaces what does not
/// fit with an ellipsis; the full text then stays the label's name in
/// inspection and, when it is within [`TextEditError::MAX_TEXT_BYTES`], shows
/// as delayed help while the pointer rests on a truncated label.
///
/// Empty plain text, with no icon, measures as zero size, as an empty
/// [`Field`](crate::Field) block does, so a label that shows a message only
/// some of the time takes no height without one; a container's gap beside it
/// remains. [`Show`](crate::Show) removes it entirely.
///
/// Inspection reports a [`SemanticRole::Label`] whose name is the label's
/// text. An empty label has no name: [`Semantics::name`](crate::Semantics::name)
/// leaves it absent, so `name` is `None`, not `Some("")`, while the `text`
/// property is the empty text. Static text is a name, so the label reports no
/// [`SemanticValue`](crate::SemanticValue): a value is the content of an
/// editable or stateful control.
///
/// Text the label cannot prepare is refused without failing the flush: text
/// longer than [`TextEditError::MAX_TEXT_BYTES`] that is wrapped or rich, a
/// layout beyond a raster limit at the current width, style or scale, or rich
/// content beyond [`RichText::MAX_SEGMENTS`] ([`TextLimit`]). The label then
/// keeps showing the last text it prepared, clipped to its allocation, and
/// measures as it last did; before any success it is empty and has no size.
/// It reports the refusal as the `text_error` inspection property, marks its
/// semantics invalid, and recovers once a later text, width, style or scale
/// fits. Its `text` property and name stay the current text. Plain text with
/// an ellipsis mode is never refused for its length: it is cut first (see
/// [`TextOverflow`]). Other errors, such as a binding from another runtime,
/// still fail the update or layout. Components built on a label, such as a
/// [`Tooltip`], an [`AlertDialog`]'s title and message and a [`Group`]
/// heading, behave the same way.
///
/// Re-describing the label under the same key applies its text or binding,
/// adornments, format (style, weight, font style and decorations), rotation,
/// overflow, color, role and shadow; a changed color, role or shadow repaints
/// without layout. Changing the overflow mode resets the truncated-text help.
#[must_use]
pub struct Label {
    caption: Caption,
    format: TextFormat,
    prepared: RefCell<Option<TextLayout>>,
    color: Option<Color>,
    role: ColorRole,
    turn: QuarterTurn,
    painted_color: std::cell::Cell<Option<Color>>,
    overflow: TextOverflow,
    /// The text shown when the last arrangement truncated it.
    shown: RefCell<Option<String>>,
    /// The allocation of the last arrangement, which painting clips to.
    arranged: Cell<Option<Size>>,
    /// The size of the last successful measurement, kept while refused.
    measured: Cell<Option<Size>>,
    /// Why the last arrangement refused the text, while it does.
    refusal: RefCell<Option<String>>,
    /// Whether a refusal clears the last prepared text instead of keeping it,
    /// for help, where stale text would mislead.
    clears_refused: bool,
    help: HelpTimer,
    shadow: Option<(crate::Shadow, crate::containers::ShadowColor)>,
}
description_debug!(Label);
impl Label {
    /// Creates a label showing `text`: fixed plain or rich content, or a
    /// `ReadSignal<String>` or `ReadSignal<RichText>` it follows (see
    /// [`TextSource`]). Font, size and icon changes in rich content measure the
    /// label again. No font or style configuration is required.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Icon, Label, RichText, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let fixed = Label::new("Gain");
    /// let rich = Label::new(RichText::from("Gain").leading_icon(Icon::Info));
    /// let status = ui.signal(String::from("Idle"));
    /// let bound = Label::new(status.read_only());
    /// ```
    pub fn new(text: impl Into<TextSource>) -> Self {
        Self {
            caption: Caption::new(text),
            format: TextFormat::default(),
            color: None,
            role: ColorRole::OnSurface,
            turn: QuarterTurn::None,
            painted_color: std::cell::Cell::new(None),
            prepared: RefCell::new(None),
            overflow: TextOverflow::Wrap,
            shown: RefCell::new(None),
            arranged: Cell::new(None),
            measured: Cell::new(None),
            refusal: RefCell::new(None),
            clears_refused: false,
            help: HelpTimer::default(),
            shadow: None,
        }
    }
    /// Draws a shadow cast by the label's text and icons with `shadow`
    /// geometry and straight-alpha linear `color`, replacing any earlier
    /// shadow or shadow role: a drop shadow, a glow or an outline, as
    /// [`Shadow`](crate::Shadow) shows. Underline and strikethrough decorations
    /// do not cast shadows. No shadow is the default.
    ///
    /// The shadow does not change the label's size or layout. It extends
    /// outside the label's allocation up to its ancestor clip, so an
    /// enclosing clipping [`Container`](crate::Container) or
    /// [`ScrollArea`](crate::ScrollArea) cuts it at its edge, and an
    /// ellipsized label keeps its shadow around the shown text. Text larger
    /// than the allocation (rich content or icons cut at the label's edge,
    /// or a refused text that stays from earlier) is clipped to the
    /// allocation with its shadow, so hidden glyphs cast none. See
    /// [`TextLayout::paint_shadow`](crate::TextLayout::paint_shadow).
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Color, Label, Length, Point, Shadow, TextStyle};
    ///
    /// let engraved = Label::new("Output")
    ///     .shadow(
    ///         Shadow::new(Length::new(0.0)?).with_offset(Point::new(0.0, 1.0)?),
    ///         Color::from_linear(1.0, 1.0, 1.0, 0.6)?,
    ///     );
    /// let outlined = Label::new("Live")
    ///     .style(TextStyle::Heading)
    ///     .shadow(
    ///         Shadow::new(Length::new(0.0)?).with_spread(1.5)?,
    ///         Color::from_linear(0.0, 0.0, 0.0, 1.0)?,
    ///     );
    /// # let _ = (engraved, outlined);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shadow(mut self, shadow: crate::Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, crate::containers::ShadowColor::Literal(color)));
        self
    }
    /// Draws a shadow cast by the label's text in the color of a theme
    /// `role`, replacing any earlier shadow or shadow role. A drop shadow
    /// usually follows [`ColorRole::Shadow`], a glow or an outline a role
    /// such as [`ColorRole::Primary`] or [`ColorRole::Surface`]. Changes to
    /// the role or the theme repaint the label without layout. Otherwise as
    /// [`Self::shadow`].
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{ColorRole, Label, Length, Shadow, TextStyle};
    ///
    /// let glowing = Label::new("Armed")
    ///     .style(TextStyle::Heading)
    ///     .shadow_role(Shadow::new(Length::new(6.0)?).with_spread(1.0)?, ColorRole::Primary);
    /// # let _ = glowing;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shadow_role(mut self, shadow: crate::Shadow, role: ColorRole) -> Self {
        self.shadow = Some((shadow, crate::containers::ShadowColor::Role(role)));
        self
    }
    /// Shows nothing while refused instead of the last prepared text, for help
    /// whose stale text would mislead.
    pub(crate) fn clearing_refused(mut self) -> Self {
        self.clears_refused = true;
        self
    }
    /// Chooses how text that does not fit is shown. Default
    /// [`TextOverflow::Wrap`] wraps at the allocated width.
    ///
    /// With [`TextOverflow::Ellipsis`] or [`TextOverflow::MiddleEllipsis`] the
    /// label stays on one line: plain text loses the grapheme clusters that do
    /// not fit, replaced by "…". Leading and trailing icon slots reserve space
    /// before fitting. If even the icons and ellipsis do not fit, the line
    /// clips at the edge. Explicit rich spans and inline icons clip as a unit.
    /// Measured without a width limit, the label is as wide as its whole
    /// first line, or as its cut start when the
    /// line is longer than [`TextEditError::MAX_TEXT_BYTES`] (see
    /// [`TextOverflow`]). The full text stays the label's name in inspection,
    /// the `truncated` property says whether text was removed and `shown`
    /// holds what the label shows, and while the pointer rests on a truncated
    /// label the full text appears as delayed help with the [`Tooltip`] timing
    /// and appearance. Help is not offered for text longer than
    /// `MAX_TEXT_BYTES`, which a tooltip could not show whole. The label never
    /// takes focus, so keyboard users read the full text from the name.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Label, Runtime, TextOverflow, Viewport, Wrap};
    /// use std::time::Duration;
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(90.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new(
    ///     "row",
    ///     Wrap::new([Element::new(
    ///         "path",
    ///         Label::new("/home/user/projects/mix/final.wav")
    ///             .overflow(TextOverflow::MiddleEllipsis),
    ///     )]),
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// let label = ui.inspect().components.into_iter().find(|c| c.key == "path").unwrap();
    /// let name = label.details.semantics.unwrap().name.unwrap();
    /// assert_eq!(name, "/home/user/projects/mix/final.wav");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.overflow = overflow;
        self
    }
    /// Prepares the label's content for a line `line` logical pixels long,
    /// returning the layout and the shown text when it was truncated.
    fn prepare(
        &self,
        cx: &MeasureContext<'_>,
        line: Option<f32>,
    ) -> Result<(TextLayout, Option<String>), RuntimeError> {
        if self.overflow == TextOverflow::Wrap {
            return Ok((
                cx.rich_text(&self.caption.display(), line, self.format)?,
                None,
            ));
        }
        if let Some(plain) = self.caption.as_plain() {
            let leading = self.caption.leading.as_ref();
            let trailing = self.caption.trailing.as_ref();
            let width = line.unwrap_or(f32::MAX);
            if leading.is_none() && trailing.is_none() {
                let fitted = cx.fitted_text(plain, width, self.format, self.overflow)?;
                let shown = fitted.shown().map(str::to_owned);
                return Ok((fitted.into_layout(), shown));
            }
            // Measure actual glyphs (including custom icons) and both gaps.
            let mut slots = RichText::new();
            if let Some(icon) = leading {
                slots = slots.icon(icon.clone()).gap();
            }
            if let Some(icon) = trailing {
                slots = slots.gap().icon(icon.clone());
            }
            let reserved = cx.rich_text(&slots, None, self.format)?.advance_width();
            // The plain layout rounds its own width up to physical pixels.
            // Allow that rounding before checking the combined line, whose
            // width rounds only once across the icons and text.
            let scale = cx.raster_scale();
            let remaining = f64::from((width - reserved).max(0.0));
            let mut available =
                ((remaining * scale).ceil() / scale).min(f64::from(f32::MAX)) as f32;
            loop {
                let fitted = cx.fitted_text(plain, available, self.format, self.overflow)?;
                let text = RichText::new().text(fitted.shown().unwrap_or(plain));
                let content = adorned_content(&text, leading, trailing);
                let layout = cx.rich_text(&content, None, self.format)?;
                let excess = layout.size().width() - width;
                if excess <= 0.0 || available == 0.0 || fitted.shown() == Some("…") {
                    return Ok((layout, fitted.shown().map(str::to_owned)));
                }
                // Raster overhangs and trailing spaces before an icon can
                // widen the combined line. Require a shorter fit on retry.
                available =
                    (fitted.layout().size().width().min(available) - excess.max(1.0)).max(0.0);
            }
        }
        // Rich content stays on one line and is clipped rather than cut.
        let content = self.caption.display();
        let layout = cx.rich_text(&content, None, self.format)?;
        let clipped = line.is_some_and(|line| layout.size().width() > line);
        Ok((layout, clipped.then(|| content.plain_text())))
    }
    /// Turns the label by a quarter turn, for a vertical axis or strip title.
    ///
    /// [`QuarterTurn::Left`] reads upwards and [`QuarterTurn::Right`] downwards.
    /// A label turned either way measures with its width and height exchanged and
    /// wraps against the height it is given. Default is upright.
    pub fn turned(mut self, turn: QuarterTurn) -> Self {
        self.turn = turn;
        self
    }
    /// Sets the leading icon and themed gap. Repeated calls replace this slot;
    /// it stays when the text changes.
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.leading = Some(icon.into());
        self
    }
    /// Sets the trailing icon and themed gap. Repeated calls replace this slot;
    /// it stays when the text changes.
    pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.trailing = Some(icon.into());
        self
    }
    /// Uses a fixed text color across theme changes; overrides any selected role.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
    /// Uses a theme role for text, replacing a literal override. Default is OnSurface.
    pub fn color_role(mut self, role: ColorRole) -> Self {
        self.role = role;
        self.color = None;
        self
    }
    /// Replaces the whole-label typography format (style and explicit overrides
    /// such as weight).
    pub fn format(mut self, format: impl Into<TextFormat>) -> Self {
        self.format = format.into();
        self
    }
    /// Selects a semantic typography preset, preserving explicit overrides such
    /// as [`Self::weight`].
    pub fn style(mut self, style: TextStyle) -> Self {
        self.format = self.format.with_style(style);
        self
    }
    /// Sets the label's font weight, preserving its [`TextStyle`],
    /// [`FontStyle`] and decorations. Inline [`TextSpan::weight`] overrides
    /// take precedence; leading, trailing and inline icons are unaffected.
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.format = self.format.with_weight(weight);
        self
    }
    /// Sets the label's font slant ([`FontStyle::Normal`], [`FontStyle::Italic`],
    /// or [`FontStyle::Oblique`]), preserving its other format properties.
    /// Inline [`TextSpan::font_style`] overrides take precedence; icons are
    /// unaffected.
    pub fn font_style(mut self, font_style: FontStyle) -> Self {
        self.format = self.format.with_font_style(font_style);
        self
    }
    /// Enables or disables whole-label underline decoration following each
    /// span's resolved foreground color. Sub-spans may override or turn off
    /// the decoration via [`TextSpan::underline`]; icons and gaps are
    /// unaffected.
    pub fn underline(mut self, enabled: bool) -> Self {
        self.format = self.format.with_underline(enabled);
        self
    }
    /// Enables whole-label underline decoration with a fixed linear color.
    pub fn underline_color(mut self, color: Color) -> Self {
        self.format = self.format.with_underline_color(TextColor::Literal(color));
        self
    }
    /// Enables whole-label underline decoration following a theme color role.
    /// Palette changes recolor the line without reshaping.
    pub fn underline_color_role(mut self, role: ColorRole) -> Self {
        self.format = self.format.with_underline_color(TextColor::Role(role));
        self
    }
    /// Enables or disables whole-label strikethrough decoration following each
    /// span's resolved foreground color. Sub-spans may override or turn off
    /// the decoration via [`TextSpan::strikethrough`]; icons and gaps are
    /// unaffected.
    pub fn strikethrough(mut self, enabled: bool) -> Self {
        self.format = self.format.with_strikethrough(enabled);
        self
    }
    /// Enables whole-label strikethrough decoration with a fixed linear color.
    pub fn strikethrough_color(mut self, color: Color) -> Self {
        self.format = self
            .format
            .with_strikethrough_color(TextColor::Literal(color));
        self
    }
    /// Enables whole-label strikethrough decoration following a theme color role.
    /// Palette changes recolor the line without reshaping.
    pub fn strikethrough_color_role(mut self, role: ColorRole) -> Self {
        self.format = self.format.with_strikethrough_color(TextColor::Role(role));
        self
    }
}
impl Component for Label {
    fn take_children(&mut self) -> Vec<Element> {
        if self.overflow == TextOverflow::Wrap {
            return Vec::new();
        }
        // The help follows the same source as the label, so a bound label's
        // help changes with it without any state of its own.
        let help = Label::new(self.caption.source().clone())
            .clearing_refused()
            .style(crate::popover::HELP_TEXT)
            .color_role(ColorRole::OnTooltip);
        vec![Element::new("help", help_panel(Element::new("text", help)))]
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "help" || self.help.shown()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.help.dismiss();
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let layout =
            self.turn != next.turn || self.format != next.format || self.overflow != next.overflow;
        let layout = self.caption.reconcile(next.caption) | layout;
        let paint =
            self.color != next.color || self.role != next.role || self.shadow != next.shadow;
        self.shadow = next.shadow;
        self.format = next.format;
        self.turn = next.turn;
        self.color = next.color;
        self.role = next.role;
        if self.overflow != next.overflow {
            // The prepared layout and its shown text stay together until the
            // next arrangement replaces both, which a refusal does not.
            self.overflow = next.overflow;
            self.help = HelpTimer::default();
        }
        if layout {
            Some(Invalidation::Layout)
        } else if paint {
            Some(Invalidation::Paint)
        } else {
            None
        }
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.caption.update(cx)?;
        if self.overflow != TextOverflow::Wrap {
            // Help is offered only for text that is actually cut, as of the
            // latest arrangement, and short enough to show whole.
            let active = cx.hovered()
                && self.shown.borrow().is_some()
                && self.refusal.borrow().is_none()
                && self.caption.text().len() <= TextEditError::MAX_TEXT_BYTES;
            self.help.update(cx, active, false)?;
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        // Empty plain text takes no space, as an empty `Field` block does.
        let content = self.caption.display();
        if content.is_empty() || content.as_plain().is_some_and(str::is_empty) {
            self.measured.set(Some(Size::ZERO));
            return Ok(Size::ZERO);
        }
        // A label turned on its side wraps against the height it is given.
        let line = if self.turn.swaps_axes() {
            available.height()
        } else {
            available.width()
        };
        let layout = match self.prepare(cx, line) {
            Ok((layout, _)) => layout,
            // A refused text measures as the last one prepared did.
            Err(error) if crate::selectable_text::refused(&error) => {
                return Ok(if self.clears_refused {
                    Size::ZERO
                } else {
                    self.measured.get().unwrap_or(Size::ZERO)
                });
            }
            Err(error) => return Err(error),
        };
        let mut size = layout.size();
        if self.overflow != TextOverflow::Wrap
            && let Some(line) = line
            && size.width() > line
        {
            size = Size::new(line, size.height())?;
        }
        let size = self.turn.turned(size);
        self.measured.set(Some(size));
        Ok(size)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let was_cut = self.shown.borrow().is_some();
        let was_refused = self.refusal.borrow().is_some();
        match self.prepare(cx.measurement(), Some(self.turn.turned(size).width())) {
            Ok((layout, shown)) => {
                *self.prepared.borrow_mut() = Some(layout);
                *self.shown.borrow_mut() = shown;
                self.refusal.replace(None);
            }
            // The last prepared text and its truncation stay together, or are
            // cleared together for help.
            Err(error) if crate::selectable_text::refused(&error) => {
                if self.clears_refused {
                    self.prepared.replace(None);
                    self.shown.replace(None);
                    self.measured.set(None);
                }
                self.refusal.replace(Some(error.to_string()));
            }
            Err(error) => return Err(error),
        }
        // Help is offered only while the text is cut and not refused; when
        // this arrangement changes either, the update reconsiders the help
        // with the new state inside the same flush.
        if self.overflow != TextOverflow::Wrap
            && (was_cut != self.shown.borrow().is_some()
                || was_refused != self.refusal.borrow().is_some())
        {
            cx.request_update();
        }
        self.arranged.set(Some(size));
        if cx.is_empty() {
            return Ok(());
        }
        if self.overflow == TextOverflow::Wrap {
            return Err(LayoutError::InvalidChild.into());
        }
        arrange_help(cx, size)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if let Some(text) = self.prepared.borrow().as_ref() {
            let color = self.color.unwrap_or_else(|| painter.color(self.role));
            self.painted_color.set(Some(color));
            // A refused label keeps an earlier text, which may be larger
            // than its allocation now.
            let refused = self.refusal.borrow().is_some();
            let clipped = self.overflow != TextOverflow::Wrap || refused;
            let bounds = match self.arranged.get() {
                Some(size) if clipped => Some(Rect::new(0.0, 0.0, size.width(), size.height())?),
                _ => None,
            };
            // A text that fits its allocation casts its shadow past it, up
            // to the ancestor clip. One that does not (rich content cut at
            // the edge, an ellipsis wider than the allocation, or a refused
            // text kept from earlier) is clipped with its shadow, so glyphs
            // the clip hides cast nothing.
            let overflows = |bounds: Rect| {
                let drawn = self.turn.turned(text.size());
                refused
                    || drawn.width() > bounds.width() + 0.01
                    || drawn.height() > bounds.height() + 0.01
            };
            if let Some((shadow, shadow_color)) = self.shadow {
                let shadow_color = shadow_color.resolve(painter);
                let cast = |painter: &mut Painter| {
                    text.paint_shadow_turned(
                        painter,
                        crate::Point::ZERO,
                        self.turn,
                        shadow,
                        shadow_color,
                    )
                };
                match bounds {
                    Some(bounds) if overflows(bounds) => painter.with_clip(bounds, cast)?,
                    _ => cast(painter)?,
                }
            }
            match bounds {
                Some(bounds) => painter.with_clip(bounds, |painter| {
                    text.paint_turned(painter, crate::Point::ZERO, self.turn, color)
                })?,
                None => text.paint_turned(painter, crate::Point::ZERO, self.turn, color)?,
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        if self.overflow != TextOverflow::Wrap {
            let shown = self.shown.borrow();
            details
                .properties
                .insert("truncated".into(), InspectValue::Bool(shown.is_some()));
            if let Some(shown) = shown.as_ref() {
                details
                    .properties
                    .insert("shown".into(), InspectValue::Text(shown.clone()));
            }
            details
                .properties
                .insert("help_open".into(), InspectValue::Bool(self.help.shown()));
        }
        let refusal = self.refusal.borrow();
        if let Some(refusal) = refusal.as_ref() {
            details
                .properties
                .insert("text_error".into(), InspectValue::Text(refusal.clone()));
        }
        details.box_model.foreground = self.painted_color.get().map(Color::channels);
        details.semantics = Some(
            Semantics::new(SemanticRole::Label)
                .name(self.caption.text())
                .invalid(refusal.is_some()),
        );
        details
    }
}

type ActivateFn = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;
/// A standard action button with pointer capture, visible focus and keyboard activation.
///
/// Default is enabled, at least 64×32 logical pixels at Standard density, with body text and themed
/// padding and a themed action surface distinct from panels/tabs while enabled.
/// A disabled framed button uses the neutral inactive-control frame: `Surface`
/// fill, `Muted` content and an inward `Outline` at `BorderWidth`, with the same
/// size and corner radius. These roles are shared with fields and panels;
/// an override of the Button palette color also reaches other surfaces using that token. A zero border width omits
/// the outline; a width reaching half the smaller extent fills the shape, as
/// for an editable field's frame. Custom themes own their contrast choices.
/// Disabled [`Select`](crate::Select) and
/// [`MultiSelect`](crate::MultiSelect) anchors use the same frame.
///
/// Enabled frames inherit [`PaintGroup::ControlSurface`](crate::PaintGroup::ControlSurface).
/// Override a [`PaintRole`](crate::PaintRole) for one frame state. The disabled
/// frame accepts its own override and retains the inactive outline.
///
/// Inspection reports the paints the button last used in its box model:
/// `background` and `border` for a painted frame, `foreground` for its
/// caption. They are absent before the first paint and stay as painted until
/// the next paint replaces them; a frameless button reports a background only
/// while hover or a press paints its frame. Inspecting computes nothing.
/// Matching primary-button release inside activates once; release outside,
/// Escape or context loss cancels. Unmodified Enter/Space activate on matched release, ignoring
/// OS repeats. Whichever of the pointer and a key arms first owns the gesture and
/// the other is ignored until it ends, so one gesture activates at most once, as
/// for the choice controls. The UI-thread callback may write bindings; failures
/// propagate.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Button, Element, KeyAction, KeyCode, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let saved = ui.signal(0);
/// let count = saved.clone();
/// let button = ui.mount_tree(Element::new(
///     "save",
///     Button::new("Save", move |_| count.set(count.get()? + 1)),
/// ))?;
/// ui.focus(&button)?;
/// // Enter activates on its matched release.
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// assert_eq!(saved.get()?, 0);
/// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
/// assert_eq!(saved.get()?, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the button under the same key applies its text or text
/// binding, leading/trailing adornments, icon-only and frameless presentation,
/// enablement and action; hover
/// and an armed activation are retained while it stays enabled.
#[must_use]
pub struct Button {
    /// The caption, or an icon-only button's action name.
    caption: Caption,
    /// The icon of an icon-only button, shown instead of the caption.
    icon: Option<IconSource>,
    action: ActivateFn,
    enabled: bool,
    enablement: Permission,
    input: ActivationState,
    cancel_pending: bool,
    prepared: RefCell<Option<TextLayout>>,
    frameless: bool,
    /// The paints the last frame used, which inspection reports; `None`
    /// before the first paint.
    painted: RefCell<Option<Painted>>,
}
description_debug!(Button);

/// The paints one frame of a control used, each absent when not painted.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Painted {
    pub(crate) background: Option<crate::Paint>,
    pub(crate) foreground: Option<Color>,
    pub(crate) border: Option<(f32, Color)>,
}
impl Painted {
    /// Reports the paints in a box model, replacing what it held.
    pub(crate) fn report(painted: Option<&Self>, box_model: &mut BoxModelInspection) {
        let empty = Self::default();
        let painted = painted.unwrap_or(&empty);
        box_model.background = painted.background.as_ref().map(Into::into);
        box_model.foreground = painted.foreground.map(Color::channels);
        box_model.border = painted.border.map(|(width, color)| BorderInspection {
            width,
            paint: color.into(),
        });
    }
}

/// Paints a control's state-specific frame. Inactive controls keep their inward
/// outline even when the theme supplies a custom fill. Button and the
/// Select and MultiSelect anchors share it, so their disabled treatment
/// cannot drift apart.
///
/// With `focus_ring`, the focus ring is drawn on the frame as well, for a
/// control that draws nothing between the two: its outer band as the border
/// of the same command when the frame has no outline, the whole ring over the
/// outline otherwise. The ring is not part of the reported border.
pub(crate) fn control_frame(
    p: &mut Painter,
    rect: Rect,
    role: crate::PaintRole,
    focus_ring: bool,
) -> Result<Painted, DrawError> {
    let shape = Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?);
    let Some(background) = p.resolve_paint(role, rect) else {
        return Ok(Painted::default());
    };
    // A zero border width paints no outline, so none is reported.
    let width = p.metric(MetricRole::BorderWidth);
    let border = (matches!(
        role,
        crate::PaintRole::ButtonFrameDisabled
            | crate::PaintRole::SelectFrameDisabled
            | crate::PaintRole::MultiSelectFrameDisabled
    ) && width > 0.0)
        .then(|| (width, p.color(ColorRole::Outline)));
    // Fill and outline are one silhouette, so no fill shows outside the
    // border's curve.
    let mut style = ShapeStyle::fill(background.clone());
    if let Some((width, color)) = border {
        style = style.with_border(Length::new(width)?, color);
    } else if focus_ring {
        style = style.with_border(
            Length::new(p.metric(MetricRole::FocusWidth))?,
            p.color(ColorRole::FocusRing),
        );
    }
    p.draw_shape(rect, shape, style)?;
    if focus_ring && border.is_some() {
        p.focus_ring(rect, shape)?;
    } else if focus_ring {
        // The frame's border is the ring's outer band.
        p.focus_contrast(rect, shape)?;
    }
    Ok(Painted {
        background: Some(background),
        foreground: None,
        border,
    })
}
impl Button {
    /// Creates an enabled button showing `text`; the callback expresses
    /// application intent.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The text is a [`TextSource`]: fixed plain or rich content, or a
    /// binding the caption follows, for example a translated caption. Explicit
    /// [`Self::leading_icon`] and [`Self::trailing_icon`] slots stay when the
    /// caption changes; icons inside rich content are part of the caption.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, Icon, RichText, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let caption = ui.signal(String::from("Save"));
    /// let save = Button::new(caption.read_only(), |_| Ok(())).leading_icon(Icon::Check);
    /// let rich = Button::new(RichText::from("Undo").trailing_icon(Icon::Undo), |_| Ok(()));
    /// ```
    pub fn new(
        text: impl Into<TextSource>,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            caption: Caption::new(text),
            icon: None,
            action: Box::new(action),
            enabled: true,
            enablement: Permission::allowed(),
            input: ActivationState::default(),
            cancel_pending: false,
            prepared: RefCell::new(None),
            frameless: false,
            painted: RefCell::new(None),
        }
    }
    /// Creates an icon-only button with a human-readable action name for inspection.
    /// It measures a ControlHeight square; a leading or trailing icon added
    /// to it widens it by the icons and the control's padding. Wrap in `Tooltip` to also show the
    /// action name on hover/focus; the name is independent of the icon's appearance.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The name is a [`TextSource`]; a binding keeps the name current, for
    /// example when the application installs translated strings, and only its
    /// plain text is used. Re-describing the button can change its icon while
    /// keeping the same name binding.
    pub fn icon(
        icon: impl Into<IconSource>,
        name: impl Into<TextSource>,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            icon: Some(icon.into()),
            ..Self::new(name, action)
        }
    }
    /// Creates a button that invokes a registered command, showing the command's
    /// name, as [`MenuItem::command`](crate::MenuItem::command) does for a menu
    /// row.
    ///
    /// Timing class of `on_receipt`: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input); the command itself runs at its invocation.
    ///
    /// A command whose availability is a simple binding from
    /// [`Runtime::command_enabled_signal`](crate::Runtime::command_enabled_signal)
    /// disables the button with it, and a later [`Self::enabled`] combines with
    /// that binding through [`Permission::and`]. The binding is the one the
    /// command has when the button is built: describe the button again after
    /// replacing it. A contextual predicate from
    /// [`Runtime::command_enabled`](crate::Runtime::command_enabled) depends on
    /// the target, so such a button stays enabled and a refusal arrives in the
    /// receipt as [`CommandOutcome::Disabled`](crate::CommandOutcome::Disabled).
    ///
    /// Activation, by pointer release or keyboard, captures
    /// [`EventContext::command_context`] with [`CommandSource::Button`](crate::CommandSource::Button)
    /// at that moment and queues the command through
    /// [`EventContext::invoke_command`]; the next flush revalidates the target,
    /// scope, modality and enabled state before the command runs once.
    /// `on_receipt` receives each invocation's [`CommandReceipt`](crate::CommandReceipt) on the
    /// UI thread, so a refusal or failure is reported rather than lost; a full
    /// command queue is the activation's error. Neither the command nor the
    /// handler is replayed after a failure. Same-key redescription replaces the
    /// command, the handler and this description's restrictions, as for any
    /// button. [`Self::command_icon`] builds the same button with an icon in
    /// place of the name, and [`Tooltip::command`](crate::Tooltip::command)
    /// shows the command's name and shortcut on hover or focus.
    ///
    /// # Errors
    /// `StaleCommand` if the command is no longer registered.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, CommandScope, Element, KeyChord, KeyCode, Runtime};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let play = ui.register_command("Play", CommandScope::Application,
    ///     vec![KeyChord::named(KeyCode::Space)], |_, _| Ok(()))?;
    /// let button = Button::command(&ui, &play, |_, receipt| {
    ///     let _status = receipt.status(); // pending until the next flush
    ///     Ok(())
    /// })?;
    /// ui.mount_tree(Element::new("play", button))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn command(
        ui: &crate::Runtime,
        command: &crate::CommandId,
        mut on_receipt: impl FnMut(&mut EventContext, crate::CommandReceipt) -> Result<(), RuntimeError>
        + 'static,
    ) -> Result<Self, RuntimeError> {
        let id = command.clone();
        let mut button = Self::new(ui.command_name(command)?, move |cx| {
            let context = cx.command_context(crate::CommandSource::Button);
            let receipt = cx.invoke_command(&id, context)?;
            on_receipt(cx, receipt)
        });
        if let Some(enabled) = ui.command_enabled_binding(command)? {
            button = button.enabled(enabled);
        }
        Ok(button)
    }
    /// Creates an icon-only button that invokes a registered command: the
    /// button of [`Self::command`], with its activation, enabled binding,
    /// receipts and errors, showing `icon` instead of the command's name. The
    /// name remains the button's accessible name, as for [`Self::icon`]. Wrap
    /// it in [`Tooltip::command`](crate::Tooltip::command) to show the name
    /// and the command's shortcut as help.
    ///
    /// Timing class of `on_receipt`: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input); the command itself runs at its invocation.
    ///
    /// # Errors
    /// `StaleCommand` if the command is no longer registered.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, CommandScope, Element, Icon, KeyChord, Runtime, Tooltip};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let undo = ui.register_command("Undo", CommandScope::Application,
    ///     vec![KeyChord::primary('z')], |_, _| Ok(()))?;
    /// let can_undo = ui.signal(false);
    /// ui.command_enabled_signal(&undo, can_undo.read_only())?;
    /// let button = Button::command_icon(&ui, &undo, Icon::Undo, |_, _| Ok(()))?.frameless();
    /// let help = Tooltip::command(&ui, Element::new("undo", button), &undo)?;
    /// ui.mount_tree(Element::new("undo-help", help))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn command_icon(
        ui: &crate::Runtime,
        command: &crate::CommandId,
        icon: impl Into<IconSource>,
        on_receipt: impl FnMut(&mut EventContext, crate::CommandReceipt) -> Result<(), RuntimeError>
        + 'static,
    ) -> Result<Self, RuntimeError> {
        Ok(Self {
            icon: Some(icon.into()),
            ..Self::command(ui, command, on_receipt)?
        })
    }
    /// Removes the resting fill so this button sits directly on its parent surface.
    /// Text/icon padding, minimum size, input and focus behavior remain unchanged.
    /// Hover and press use the normal transient fills; keyboard focus remains
    /// outlined. Useful for icon actions in title bars and toolbars. Default false.
    /// A disabled frameless button keeps only its `Muted` content, without the
    /// neutral fill or outline of a disabled framed button.
    pub fn frameless(mut self) -> Self {
        self.frameless = true;
        self
    }
    /// Sets the leading icon with a themed gap, preserved across caption updates.
    /// Repeated calls replace this slot; compose multiple icons in [`RichText`].
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.leading = Some(icon.into());
        self
    }
    /// Sets the trailing icon with a themed gap, preserved across caption updates.
    /// Repeated calls replace this slot; compose multiple icons in [`RichText`].
    pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.caption.trailing = Some(icon.into());
        self
    }
    fn display_content(&self) -> std::borrow::Cow<'_, RichText> {
        match &self.icon {
            Some(icon) => std::borrow::Cow::Owned(
                adorned_content(
                    &RichText::new().icon(icon.clone()),
                    self.caption.leading.as_ref(),
                    self.caption.trailing.as_ref(),
                )
                .into_owned(),
            ),
            None => self.caption.display(),
        }
    }
    fn minimum_width(&self, cx: &MeasureContext<'_>) -> f32 {
        cx.metric(if self.icon.is_some() {
            MetricRole::ControlHeight
        } else {
            MetricRole::ControlWidth
        })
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
        self.enablement = self.enablement.and(permission);
        if let Some(enabled) = self.enablement.fixed() {
            self.enabled = enabled;
        }
        self
    }
}
impl Component for Button {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let drawn_changed = self.icon != next.icon
            || self.caption.leading != next.caption.leading
            || self.caption.trailing != next.caption.trailing;
        let caption_changed = self.caption.reconcile(next.caption);
        // An icon button's caption is its name, which is not drawn.
        let layout = drawn_changed || (caption_changed && next.icon.is_none());
        let paint = self.frameless != next.frameless
            || !self.enablement.same_as(&next.enablement)
            || caption_changed;
        self.icon = next.icon;
        self.action = next.action;
        self.enablement = next.enablement;
        if let Some(enabled) = self.enablement.fixed() {
            if self.enabled && !enabled {
                if self.input.pressed() {
                    self.cancel_pending = true;
                }
                self.input.reset();
            }
            self.enabled = enabled;
        }
        self.frameless = next.frameless;
        if layout {
            Some(Invalidation::Layout)
        } else if paint {
            Some(Invalidation::Paint)
        } else {
            None
        }
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        // Enabled buttons own activation; disabled ones allow ancestor dragging.
        self.enabled.then_some(CursorIcon::Default)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.input.hovered() {
            self.input.set_hovered(false);
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn focusable(&self) -> bool {
        self.enabled
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        Ok(SizeLimits::at_least(Size::new(
            self.minimum_width(cx),
            cx.metric(MetricRole::ControlHeight),
        )?))
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.enabled = self.enablement.read_paint(cx)?;
        if std::mem::take(&mut self.cancel_pending) || (!self.enabled && self.input.pressed()) {
            self.input.reset();
            cx.cancel_input();
        }
        if self.icon.is_some() {
            // An icon button's binding names it and keeps its icon.
            self.caption.update_paint(cx)?;
        } else if self.caption.update_paint(cx)? {
            cx.request_layout();
        }
        self.input.set_focused(cx.focused());
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let text = cx.rich_text(&self.display_content(), None, TextStyle::Body)?;
        // An icon alone needs no text padding: its box is the square the
        // minimum width states. An adorned icon button keeps the padding.
        let padding = if self.icon.is_some()
            && self.caption.leading.is_none()
            && self.caption.trailing.is_none()
        {
            0.0
        } else {
            2.0 * cx.metric(MetricRole::ControlPaddingX)
        };
        Ok(Size::new(
            (text.size().width() + padding).max(self.minimum_width(cx)),
            crate::ControlBox::new(cx, crate::ControlBoxKind::Framed).height(text.size().height()),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        *self.prepared.borrow_mut() = Some(cx.measurement().rich_text(
            &self.display_content(),
            None,
            TextStyle::Body,
        )?);
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled {
            return Ok(InputOutcome::Ignored);
        }
        // Every event updates hover; only the primary button and motion are handled.
        if self.input.pointer(cx, event)? {
            (self.action)(cx)?;
        }
        Ok(pointer_result(event.kind()))
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !self.enabled || !activation_key(control) {
            return Ok(InputOutcome::Ignored);
        }
        let result = key_result(control, self.input.pressed(), cx.modifiers());
        if self.input.keyboard(cx, event, control) {
            (self.action)(cx)?;
        }
        Ok(result)
    }
    fn input_reset(&mut self) {
        self.input.reset();
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let rect = Rect::from_size(size);
        let state = crate::ControlState::new()
            .enabled(self.enabled)
            .hovered(self.input.hovered())
            .pressed(self.input.pressed())
            .focused(self.input.focused());
        let framed =
            !self.frameless || (self.enabled && (state.is_hovered() || state.is_pressed()));
        // Every paint replaces the whole record, so a frame or border the
        // new state does not paint is no longer reported.
        let mut painted = Painted::default();
        if framed {
            painted = control_frame(painter, rect, state.button_paint_role(), state.is_focused())?;
        } else if state.is_focused() {
            let shape = Shape::rounded(Length::new(painter.metric(MetricRole::CornerRadius))?);
            painter.focus_ring(rect, shape)?;
        }
        if let Some(text) = self.prepared.borrow().as_ref() {
            let foreground = painter.color(state.button_foreground());
            let pure_icon = self.icon.is_some()
                && self.caption.leading.is_none()
                && self.caption.trailing.is_none();
            let clip = if pure_icon {
                rect
            } else {
                let inner = crate::ControlBox::new(painter, crate::ControlBoxKind::Framed)
                    .content_rect(size)?;
                // Clip horizontally at the control's padding while keeping full
                // vertical room so an under-height allocation does not slice
                // glyphs at the top and bottom.
                Rect::new(inner.x(), 0.0, inner.width(), size.height())?
            };
            let x = if text.size().width() <= clip.width() {
                centered(size.width(), text.size().width())
            } else {
                clip.x()
            };
            painter.with_clip(clip, |painter| {
                text.paint(
                    painter,
                    crate::Point::new(x, centered(size.height(), text.size().height()))?,
                    foreground,
                )
            })?;
            painted.foreground = Some(foreground);
        }
        self.painted.replace(Some(painted));
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        details
            .properties
            .insert("enabled".into(), InspectValue::Bool(self.enabled));
        details.validation.interactive = self.enabled;
        // The colors of the last paint: absent before the first, and as
        // painted until the next paint replaces them.
        Painted::report(self.painted.borrow().as_ref(), &mut details.box_model);
        details.semantics = Some(
            Semantics::new(SemanticRole::Button)
                .name(self.caption.text())
                .disabled(!self.enabled)
                .enabled_actions([SemanticAction::Activate]),
        );
        details
    }
}
