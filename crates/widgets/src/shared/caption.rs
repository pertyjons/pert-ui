//! Text or bound captions with icons, and refusal of text beyond a limit.

use crate::*;
use pert_ui_runtime::{IconSource, RichText, RuntimeError, TextSource, UpdateContext};

/// A component's caption: its source, the content last read from it and the
/// explicit icon slots, applying the [`TextSource`] contract in one place.
#[derive(Debug)]
pub(crate) struct Caption {
    source: TextSource,
    content: RichText,
    text: String,
    pub(crate) leading: Option<IconSource>,
    pub(crate) trailing: Option<IconSource>,
    /// What the last [`Self::fit`] shows when it shortened the text.
    shown: std::cell::RefCell<Option<String>>,
}

impl Caption {
    pub(crate) fn new(source: impl Into<TextSource>) -> Self {
        let source = source.into();
        let content = source.initial_content();
        Self {
            text: content.plain_text(),
            content,
            source,
            leading: None,
            trailing: None,
            shown: std::cell::RefCell::default(),
        }
    }
    pub(crate) fn source(&self) -> &TextSource {
        &self.source
    }
    /// The caption as it was last read, for a child that reads nothing itself.
    pub(crate) fn as_read(&self) -> Self {
        let mut read = Self::new(self.content.clone());
        read.replace_icons(self);
        read
    }
    /// The caption's plain text, for names and inspection.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
    /// Whether the caption currently carries non-blank text or any inline icon.
    pub(crate) fn has_visible_content(&self) -> bool {
        !self.text.trim().is_empty() || self.content.has_icons()
    }
    /// Unstyled text before adding the control's icon slots.
    pub(crate) fn as_plain(&self) -> Option<&str> {
        self.content.as_plain()
    }
    /// The caption with its icon slots.
    pub(crate) fn display(&self) -> std::borrow::Cow<'_, RichText> {
        crate::shared::caption::adorned_content(
            &self.content,
            self.leading.as_ref(),
            self.trailing.as_ref(),
        )
    }
    /// The size [`measure_line`] gives the caption with its icon slots.
    pub(crate) fn measure(
        &self,
        cx: &MeasureContext<'_>,
        offered: Option<f32>,
        format: impl Into<TextFormat>,
    ) -> Result<Size, RuntimeError> {
        let (leading, trailing) = (self.leading.as_ref(), self.trailing.as_ref());
        measure_line(cx, &self.content, leading, trailing, offered, format)
    }
    /// The caption with its icon slots, prepared by [`fit_line`]; what it
    /// shows is kept for [`Self::report_fit`].
    pub(crate) fn fit(
        &self,
        cx: &MeasureContext<'_>,
        width: f32,
        format: impl Into<TextFormat>,
    ) -> Result<TextLayout, RuntimeError> {
        let (layout, shown) = fit_line(
            cx,
            &self.content,
            self.leading.as_ref(),
            self.trailing.as_ref(),
            width,
            format,
        )?;
        self.shown.replace(shown);
        Ok(layout)
    }
    /// Whether the last [`Self::fit`] shortened the text.
    pub(crate) fn is_shortened(&self) -> bool {
        self.shown.borrow().is_some()
    }
    /// Reports to inspection whether the last [`Self::fit`] shortened the
    /// text, and what it shows then, under the names a `Label` uses.
    pub(crate) fn report_fit(&self, details: &mut ComponentDetails) {
        report_fit(self.shown.borrow().as_deref(), details);
    }
    /// Replaces the source, keeping the read text for the same binding.
    /// Icon slots are left alone. Returns whether the shown content changed.
    pub(crate) fn set_source(&mut self, source: TextSource) -> bool {
        if self.source.same_as(&source) {
            return false;
        }
        self.source = source;
        self.set_content(self.source.initial_content());
        true
    }
    /// Adopts a new description: its source and its icon slots. Returns
    /// whether the presentation changed.
    pub(crate) fn reconcile(&mut self, next: Self) -> bool {
        let icons = self.replace_icons(&next);
        self.set_source(next.source) | icons
    }
    /// Takes over only the icons of another description.
    pub(crate) fn replace_icons(&mut self, next: &Self) -> bool {
        let changed = self.leading != next.leading || self.trailing != next.trailing;
        self.leading.clone_from(&next.leading);
        self.trailing.clone_from(&next.trailing);
        changed
    }
    /// Reads a bound source for measured text. Returns whether the content
    /// changed.
    pub(crate) fn update(&mut self, cx: &mut UpdateContext) -> Result<bool, RuntimeError> {
        if !self.source.is_bound() {
            return Ok(false);
        }
        let content = self.source.read(cx)?;
        Ok(self.set_content(content))
    }
    /// Reads a bound source for measured text that must not be blank.
    pub(crate) fn update_nonblank(
        &mut self,
        cx: &mut UpdateContext,
        blank: impl FnOnce() -> RuntimeError,
    ) -> Result<bool, RuntimeError> {
        if !self.source.is_bound() {
            return Ok(false);
        }
        let content = self.source.read(cx)?;
        if content.plain_text().trim().is_empty() {
            return Err(blank());
        }
        Ok(self.set_content(content))
    }
    /// Reads a bound source for text that is not measured, such as a name.
    pub(crate) fn update_paint(&mut self, cx: &mut UpdateContext) -> Result<bool, RuntimeError> {
        if !self.source.is_bound() {
            return Ok(false);
        }
        let content = self.source.read_paint(cx)?;
        Ok(self.set_content(content))
    }
    /// Shows `content` directly, for a caption that follows another value.
    pub(crate) fn set_content(&mut self, content: RichText) -> bool {
        if self.content == content {
            return false;
        }
        self.text = content.plain_text();
        self.content = content;
        // It described the earlier text; the next arrangement fits this one.
        self.shown.replace(None);
        true
    }
}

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

/// The natural `width` of a control that shortens its caption, within the
/// offered space: where a parent gives children their measured size, as a
/// [`Wrap`] does, a long caption then ends in an ellipsis instead of leaving the
/// parent.
pub(crate) fn offered_width(width: f32, available: Constraints) -> f32 {
    available
        .width()
        .map_or(width, |offered| width.min(offered))
}
/// Reports a shortened text to inspection under the names a `Label` uses.
pub(crate) fn report_fit(shown: Option<&str>, details: &mut ComponentDetails) {
    details
        .properties
        .insert("truncated".into(), InspectValue::Bool(shown.is_some()));
    if let Some(shown) = shown {
        details
            .properties
            .insert("shown".into(), InspectValue::Text(shown.to_owned()));
    }
}

/// Reports the shortened ones among a control's several texts, such as its
/// options: whether there are any, and what each of them shows.
pub(crate) fn report_fits(shown: &[String], details: &mut ComponentDetails) {
    details
        .properties
        .insert("truncated".into(), InspectValue::Bool(!shown.is_empty()));
    if !shown.is_empty() {
        let shown = shown.iter().cloned().map(InspectValue::Text).collect();
        details
            .properties
            .insert("shown".into(), InspectValue::List(shown));
    }
}

/// The size of content that [`fit_line`] will prepare in at most the `offered`
/// width: its own size, whatever is offered, for the control to add its padding
/// to and limit with [`offered_width`]. Content too large to prepare whole has the
/// size of what is shown of it.
pub(crate) fn measure_line(
    cx: &MeasureContext<'_>,
    content: &RichText,
    leading: Option<&IconSource>,
    trailing: Option<&IconSource>,
    offered: Option<f32>,
    format: impl Into<TextFormat>,
) -> Result<Size, RuntimeError> {
    let format = format.into();
    match cx.rich_text(&adorned_content(content, leading, trailing), None, format) {
        Err(error) if refused(&error) => {
            let width = offered.unwrap_or(f32::MAX);
            let icons = [leading, trailing];
            Ok(fit_refused(cx, error, content, icons, width, format)?
                .0
                .size())
        }
        whole => Ok(whole?.size()),
    }
}

/// A line that its control never shortens, such as a tab's title, unless it is
/// too large to prepare whole.
pub(crate) fn natural_line(
    cx: &MeasureContext<'_>,
    content: &RichText,
    format: impl Into<TextFormat>,
) -> Result<TextLayout, RuntimeError> {
    let format = format.into();
    match cx.rich_text(content, None, format) {
        Err(error) if refused(&error) => {
            Ok(fit_refused(cx, error, content, [None, None], f32::MAX, format)?.0)
        }
        whole => whole,
    }
}

/// [`natural_line`] for plain text, and whether it is shortened.
pub(crate) fn natural_plain(
    cx: &MeasureContext<'_>,
    text: &str,
    format: impl Into<TextFormat>,
) -> Result<(TextLayout, bool), RuntimeError> {
    let format = format.into();
    match cx.text(text, None, format) {
        Err(error) if refused(&error) => {
            let fitted = cx.fitted_text(text, f32::MAX, format, TextOverflow::Ellipsis)?;
            let shortened = fitted.is_truncated();
            Ok((fitted.into_layout(), shortened))
        }
        whole => Ok((whole?, false)),
    }
}

/// Content that wraps at `width`, or at the widest line that can be prepared
/// where that is less or none is given.
pub(crate) fn wrapped_lines(
    cx: &MeasureContext<'_>,
    content: &RichText,
    width: Option<f32>,
    format: impl Into<TextFormat>,
) -> Result<TextLayout, RuntimeError> {
    let format = format.into();
    let widest = preparable_width(cx);
    match cx.rich_text(content, width, format) {
        Err(error) if refused(&error) && width.is_none_or(|width| width > widest) => {
            cx.rich_text(content, Some(widest), format)
        }
        lines => lines,
    }
}

/// The widest line that prepared text surely holds.
fn preparable_width(cx: &MeasureContext<'_>) -> f32 {
    // Ink may reach a little outside its line.
    (f64::from(TextLimit::MAX_RASTER_SIDE) * 0.98 / cx.raster_scale()) as f32
}

/// Content that cannot be prepared whole, from its first line with something in
/// it and without its styles and inline icons. Only that line is shown, with an
/// ellipsis where more follows.
fn refused_text(content: &RichText) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    let text = content
        .as_plain()
        .map_or_else(|| Cow::Owned(content.plain_text()), Cow::Borrowed);
    let blank = text.len() - text.trim_start().len();
    let start = text[..blank]
        .rfind(crate::shared::support::HARD_BREAKS)
        .map_or(0, |at| {
            at + text[at..].chars().next().map_or(0, char::len_utf8)
        });
    match text {
        _ if text.is_empty() => None,
        Cow::Borrowed(text) => Some(Cow::Borrowed(&text[start..])),
        Cow::Owned(mut text) => {
            text.drain(..start);
            Some(Cow::Owned(text))
        }
    }
}

/// A line of content that was refused whole with `error`, shortened to `width`
/// between its `[leading, trailing]` icon slots. Content without text keeps
/// the error.
fn fit_refused(
    cx: &MeasureContext<'_>,
    error: RuntimeError,
    content: &RichText,
    [leading, trailing]: [Option<&IconSource>; 2],
    width: f32,
    format: TextFormat,
) -> Result<(TextLayout, Option<String>), RuntimeError> {
    let leading = leading.or_else(|| Some(content.leading_icon_plain()?.0));
    let text = refused_text(content).ok_or(error)?;
    let overflow = TextOverflow::Ellipsis;
    fit_adorned_plain(cx, &text, leading, trailing, width, format, overflow)
}

/// A control's caption with its icon slots, prepared on its own lines and
/// shortened with an ellipsis when it is one plain line wider than `width`.
///
/// Content that fits is prepared as it was measured, so a control at its
/// preferred size shows the measured layout. Styled spans, inline icons other
/// than one leading icon, and text of several lines keep their layout, for the
/// control to clip at its edge ([`TextOverflow`]). Content beyond the limits of
/// prepared text cannot keep it: its first line of text is shortened instead.
///
/// Returns the layout and `Some(shown)` when the text was shortened.
pub(crate) fn fit_line(
    cx: &MeasureContext<'_>,
    content: &RichText,
    leading: Option<&IconSource>,
    trailing: Option<&IconSource>,
    width: f32,
    format: impl Into<TextFormat>,
) -> Result<(TextLayout, Option<String>), RuntimeError> {
    let format = format.into();
    let whole = cx.rich_text(&adorned_content(content, leading, trailing), None, format);
    // An allocation computed from the measured width can be a rounding error
    // or less than half a physical pixel narrower than the text.
    let tolerance = (0.5 / cx.raster_scale()) as f32;
    let whole = match whole {
        Ok(whole) if whole.size().width() > width + tolerance => whole,
        Err(error) if refused(&error) => {
            return fit_refused(cx, error, content, [leading, trailing], width, format);
        }
        whole => return Ok((whole?, None)),
    };
    // Content built with its own leading icon, such as an option's, is fitted
    // like a caption with an icon slot.
    let (leading, plain) = match content.leading_icon_plain() {
        Some((icon, plain)) if leading.is_none() => (Some(icon), Some(plain)),
        _ => (leading, content.as_plain()),
    };
    match plain {
        Some(plain) if can_shorten(plain) => fit_adorned_plain(
            cx,
            plain,
            leading,
            trailing,
            width,
            format,
            TextOverflow::Ellipsis,
        ),
        _ => Ok((whole, None)),
    }
}

/// Whether `plain` is one line with something to show before an ellipsis.
fn can_shorten(plain: &str) -> bool {
    !plain.trim().is_empty() && !plain.contains(crate::shared::support::HARD_BREAKS)
}

/// [`fit_line`] while painting, for content without icon slots whose width
/// is known only then, such as a placeholder inside its field.
pub(crate) fn fit_painted_line(
    p: &Painter,
    content: &RichText,
    width: f32,
    format: impl Into<TextFormat>,
) -> Result<TextLayout, DrawError> {
    let format = format.into();
    let whole = p.rich_text(content, None, format);
    let tolerance = (0.5 / p.pixel_scale()) as f32;
    let fitted = |line: &str| {
        let fitted = p.fitted_text(line, width, format, TextOverflow::Ellipsis)?;
        Ok(fitted.into_layout())
    };
    let whole = match whole {
        Ok(whole) if whole.size().width() > width + tolerance => whole,
        Err(DrawError::Runtime(error)) if refused(&error) => {
            return fitted(&refused_text(content).ok_or(error)?);
        }
        whole => return whole,
    };
    match content.as_plain() {
        Some(plain) if can_shorten(plain) => fitted(plain),
        _ => Ok(whole),
    }
}

/// Fits plain text with optional leading and trailing icon slots into `width`
/// under an ellipsis overflow mode, reserving the icon glyphs and gaps first.
///
/// Returns the prepared combined layout and `Some(shown)` when the text was
/// shortened with an ellipsis.
pub(crate) fn fit_adorned_plain(
    cx: &MeasureContext<'_>,
    plain: &str,
    leading: Option<&IconSource>,
    trailing: Option<&IconSource>,
    width: f32,
    format: TextFormat,
    overflow: TextOverflow,
) -> Result<(TextLayout, Option<String>), RuntimeError> {
    let fit = |width| fit_adorned_within(cx, plain, leading, trailing, width, format, overflow);
    match fit(width) {
        Err(error) if refused(&error) && width > preparable_width(cx) => fit(preparable_width(cx)),
        fitted => fitted,
    }
}
fn fit_adorned_within(
    cx: &MeasureContext<'_>,
    plain: &str,
    leading: Option<&IconSource>,
    trailing: Option<&IconSource>,
    width: f32,
    format: TextFormat,
    overflow: TextOverflow,
) -> Result<(TextLayout, Option<String>), RuntimeError> {
    if leading.is_none() && trailing.is_none() {
        let fitted = cx.fitted_text(plain, width, format, overflow)?;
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
    let reserved = cx.rich_text(&slots, None, format)?.advance_width();
    // The plain layout rounds its own width up to physical pixels.
    // Allow that rounding before checking the combined line, whose
    // width rounds only once across the icons and text.
    let scale = cx.raster_scale();
    let remaining = f64::from((width - reserved).max(0.0));
    let mut available = ((remaining * scale).ceil() / scale).min(f64::from(f32::MAX)) as f32;
    loop {
        let fitted = cx.fitted_text(plain, available, format, overflow)?;
        let text = RichText::new().text(fitted.shown().unwrap_or(plain));
        let content = adorned_content(&text, leading, trailing);
        let layout = cx.rich_text(&content, None, format)?;
        let excess = layout.size().width() - width;
        if excess <= 0.0 || available == 0.0 || fitted.shown() == Some("…") {
            return Ok((layout, fitted.shown().map(str::to_owned)));
        }
        // Raster overhangs and trailing spaces before an icon can
        // widen the combined line. Require a shorter fit on retry.
        available = (fitted.layout().size().width().min(available) - excess.max(1.0)).max(0.0);
    }
}

/// Whether a preparation error refuses the text rather than failing: the
/// size limits, which a later text, width, style or scale can meet.
pub(crate) fn refused(error: &RuntimeError) -> bool {
    matches!(
        error,
        RuntimeError::Text(TextError::TooLarge(_))
            | RuntimeError::TextEdit(TextEditError::TooLarge)
    )
}
