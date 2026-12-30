//! A retained text label.

use crate::shared::adopt::adopt;
use crate::shared::chrome::{PanelShadow, ShadowColor};
use crate::shared::support::invalidation;
use crate::shared::surface::{HelpTimer, arrange_help, help_label, help_panel};
use crate::*;
use std::cell::{Cell, RefCell};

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
/// Empty plain text, with no icon, measures as zero size by default, as an
/// empty [`Field`](crate::Field) block does, so a label that shows a message
/// only some of the time takes no height without one; a container's gap beside
/// it remains. [`Self::reserve_line`] keeps the height of one line of the
/// label's text style while it is empty so neighboring controls do not shift,
/// and [`Show`](crate::Show) removes it entirely.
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
/// an ellipsis mode is never refused for its length or width: it is cut (see
/// [`TextOverflow`]). Other errors, such as a binding from another runtime,
/// still fail the update or layout. Components built on a label, such as a
/// [`Tooltip`], an [`AlertDialog`]'s title and message and a [`Group`]
/// heading, behave the same way.
///
/// Re-describing the label under the same key applies its text or binding,
/// adornments, format (style, weight, font style and decorations), rotation,
/// overflow, line reservation, color, role and shadow; a changed color, role
/// or shadow repaints without layout. Changing the overflow mode resets the
/// truncated-text help.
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
    /// Whether this is the text of a help surface, which inspection then reports
    /// as a tooltip.
    is_help: bool,
    /// Whether empty content still measures as one line of `format`.
    reserve_line: bool,
    help: HelpTimer,
    shadow: Option<PanelShadow>,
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
            is_help: false,
            reserve_line: false,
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
        self.shadow = Some((shadow, ShadowColor::Literal(color)));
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
        self.shadow = Some((shadow, ShadowColor::Role(role)));
        self
    }
    /// Shows nothing while refused instead of the last prepared text, for help
    /// whose stale text would mislead.
    pub(crate) fn clearing_refused(mut self) -> Self {
        self.clears_refused = true;
        self
    }
    pub(crate) fn for_help(mut self) -> Self {
        self.is_help = true;
        self
    }
    /// Chooses how text that does not fit is shown. Default
    /// [`TextOverflow::Wrap`] wraps at the allocated width.
    /// A wrapped text can still be higher than its box, or a word wider. A part
    /// of it is then cut off or drawn outside, without an ellipsis to tell so,
    /// and the `text_overflows` property is true in inspection.
    ///
    /// With [`TextOverflow::Ellipsis`] or [`TextOverflow::MiddleEllipsis`] the
    /// label stays on one line: plain text loses the grapheme clusters that do
    /// not fit, replaced by "…". Leading and trailing icon slots reserve space
    /// before fitting. If even the icons and ellipsis do not fit, the line
    /// clips at the edge. Explicit rich spans and inline icons clip as a unit.
    /// Measured without a width limit, the label is as wide as its whole
    /// first line, or as its cut start when the
    /// line is longer than [`TextEditError::MAX_TEXT_BYTES`] or wider than
    /// [`TextLimit::MAX_RASTER_SIDE`] (see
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
    /// Keeps the height of one line of the label's text format while its
    /// content is empty, so sibling controls do not shift when a status
    /// message appears and clears. Default is `false` (empty content measures
    /// as zero size).
    ///
    /// Width remains zero while empty, and the label's semantic name remains
    /// absent (`None`). When turned by a quarter turn ([`Self::turned`]), the
    /// reserved line extent lies along the cross axis (width). Preparing the
    /// empty line uses the label's font role, so unlike the default empty
    /// measurement it requires a font for that role.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Column, Element, FontData, FontSource, Label, Runtime, Viewport};
    /// use std::time::Duration;
    ///
    /// let mut ui = Runtime::with_fonts(FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?);
    /// ui.set_viewport(Viewport::new(240.0, 120.0, 1.0)?)?;
    /// let status = ui.signal(String::new());
    /// let root = ui.mount_tree(Element::new(
    ///     "root",
    ///     Column::new([
    ///         Element::new("status", Label::new(status.read_only()).reserve_line(true)),
    ///         Element::new("after", Label::new("Controls")),
    ///     ]),
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// let after = ui.find(&root, &["after"])?.unwrap();
    /// let empty_y = ui.bounds(&after)?.unwrap().y();
    /// let sem = ui.inspect().components.into_iter().find(|c| c.key == "status").unwrap();
    /// assert_eq!(sem.details.semantics.unwrap().name, None);
    ///
    /// status.set(String::from("Saved"))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(ui.bounds(&after)?.unwrap().y(), empty_y);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn reserve_line(mut self, reserve: bool) -> Self {
        self.reserve_line = reserve;
        self
    }
    fn is_blank(&self) -> bool {
        let content = self.caption.display();
        content.is_empty() || content.as_plain().is_some_and(str::is_empty)
    }
    /// Whether the text is larger than the box the label was given, so a part of
    /// it is cut off or lands outside. Rounding leaves less than half a pixel.
    fn overflows(&self) -> bool {
        let prepared = self.prepared.borrow();
        prepared
            .as_ref()
            .zip(self.arranged.get())
            .is_some_and(|(text, area)| {
                // Without text, the prepared line still has its height.
                if self.is_blank() {
                    return false;
                }
                let drawn = self.turn.turned(text.size());
                drawn.width() > area.width() + 0.5 || drawn.height() > area.height() + 0.5
            })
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
            return crate::shared::caption::fit_adorned_plain(
                cx,
                plain,
                self.caption.leading.as_ref(),
                self.caption.trailing.as_ref(),
                line.unwrap_or(f32::MAX),
                self.format,
                self.overflow,
            );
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
        let help = help_label(self.caption.source().clone()).for_help();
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
        let overflow = adopt(&mut self.overflow, next.overflow);
        if overflow {
            // The prepared layout and its shown text stay together until the
            // next arrangement replaces both, which a refusal does not.
            self.help = HelpTimer::default();
        }
        // Only inspection tells it, so nothing is laid out or painted again.
        self.is_help = next.is_help;
        let layout = overflow
            | self.caption.reconcile(next.caption)
            | adopt(&mut self.turn, next.turn)
            | adopt(&mut self.format, next.format)
            | adopt(&mut self.reserve_line, next.reserve_line);
        let paint = adopt(&mut self.color, next.color)
            | adopt(&mut self.role, next.role)
            | adopt(&mut self.shadow, next.shadow);
        invalidation(layout, paint)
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
        // Empty plain text takes no space by default, as an empty `Field`
        // block does, unless `reserve_line` keeps one line of its text style.
        if !self.reserve_line && self.is_blank() {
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
            Err(error) if crate::shared::caption::refused(&error) => {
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
            Err(error) if crate::shared::caption::refused(&error) => {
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
            crate::shared::caption::report_fit(self.shown.borrow().as_deref(), &mut details);
            details
                .properties
                .insert("help_open".into(), InspectValue::Bool(self.help.shown()));
        }
        details.properties.insert(
            "text_overflows".into(),
            InspectValue::Bool(self.overflows()),
        );
        let refusal = self.refusal.borrow();
        if let Some(refusal) = refusal.as_ref() {
            details
                .properties
                .insert("text_error".into(), InspectValue::Text(refusal.clone()));
        }
        details.box_model.foreground = self.painted_color.get().map(Color::channels);
        let role = if self.is_help {
            SemanticRole::Tooltip
        } else {
            SemanticRole::Label
        };
        details.semantics = Some(
            Semantics::new(role)
                .name(self.caption.text())
                .invalid(refusal.is_some()),
        );
        details
    }
}
