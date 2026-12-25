//! Owned inline label content with inherited typography.
use crate::{
    Color, ColorRole, FontFamilyId, FontId, FontRole, FontStyle, FontWeight, IconSource, Length,
};

/// Text or icon tint. Inherited tint is supplied when painting the complete layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextColor {
    /// Use the containing label/control's current foreground, including disabled state.
    #[default]
    Inherit,
    /// Follow a semantic theme role; changes invalidate only paint.
    Role(ColorRole),
    /// Preserve a literal linear color across theme changes.
    Literal(Color),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FontChoice {
    Exact(FontId),
    Family(FontFamilyId),
    Role(FontRole),
}

/// Three-state per-span decoration override.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum SpanDecoration {
    /// Inherit the surrounding [`TextFormat`](crate::TextFormat) decoration.
    #[default]
    Inherit,
    /// Explicitly disable an inherited decoration on this span.
    None,
    /// Explicitly enable the decoration with the given color (`TextColor::Inherit`
    /// follows this span's resolved foreground color).
    Enabled(TextColor),
}

impl SpanDecoration {
    pub(crate) fn resolve(
        self,
        inherited: Option<TextColor>,
        span_foreground: TextColor,
    ) -> Option<TextColor> {
        let color = match self {
            Self::Inherit => inherited?,
            Self::None => return None,
            Self::Enabled(color) => color,
        };
        Some(match color {
            TextColor::Inherit => span_foreground,
            explicit => explicit,
        })
    }
}

/// One owned text segment. Unspecified properties inherit the surrounding text format.
/// Adjacent segments form one Unicode paragraph; segment boundaries are not line breaks.
///
/// A span is a UI-thread value, neither `Send` nor `Sync`, because it can
/// name a registered font ([`FontId`]) or font family ([`FontFamilyId`]), which
/// belongs to its runtime's font registry. A worker returns plain text or its
/// own data, and the UI thread builds the span.
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct TextSpan {
    pub(crate) text: String,
    pub(crate) font: Option<FontChoice>,
    pub(crate) size: Option<crate::Spacing>,
    pub(crate) weight: Option<FontWeight>,
    pub(crate) font_style: Option<FontStyle>,
    pub(crate) underline: SpanDecoration,
    pub(crate) strikethrough: SpanDecoration,
    pub(crate) color: TextColor,
}
impl TextSpan {
    /// Creates text with inherited font, size, weight, font style, decorations and color.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font: None,
            size: None,
            weight: None,
            font_style: None,
            underline: SpanDecoration::Inherit,
            strikethrough: SpanDecoration::Inherit,
            color: TextColor::Inherit,
        }
    }
    /// Selects both the font role and live theme size, preserving tint, weight,
    /// font style and decorations. Later font and size setters replace their
    /// respective properties. The first text span also supplies paragraph
    /// defaults, even when empty.
    pub fn style(mut self, style: crate::TextStyle) -> Self {
        self.font = Some(FontChoice::Role(style.font_role()));
        self.size = Some(crate::Spacing::Theme(style.metric()));
        self
    }
    /// Selects one exact registered face, followed by the runtime's text fallback.
    ///
    /// Exact-face semantics apply: only this face's own variation axes are used
    /// and shaping never switches to a sibling face. Use [`Self::font_family`]
    /// to select across all faces of a registered or default family.
    pub fn font(mut self, font: FontId) -> Self {
        self.font = Some(FontChoice::Exact(font));
        self
    }
    /// Selects an immutable font family (single variable font or multi-face
    /// static family), followed by the runtime's text fallback.
    pub fn font_family(mut self, family: FontFamilyId) -> Self {
        self.font = Some(FontChoice::Family(family));
        self
    }
    /// Follows a runtime font role, including later overrides.
    pub fn font_role(mut self, role: FontRole) -> Self {
        self.font = Some(FontChoice::Role(role));
        self
    }
    /// Sets logical font size before DPI/zoom. Zero is rejected during preparation.
    pub fn size(mut self, size: Length) -> Self {
        self.size = Some(size.into());
        self
    }
    /// Sets an explicit font weight for this span, overriding the surrounding
    /// [`TextFormat`](crate::TextFormat)'s weight.
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }
    /// Sets an explicit font slant for this span, overriding the surrounding
    /// [`TextFormat`](crate::TextFormat)'s [`FontStyle`].
    pub fn font_style(mut self, font_style: FontStyle) -> Self {
        self.font_style = Some(font_style);
        self
    }
    /// Explicitly enables (`true`, following this span's resolved foreground
    /// color) or disables (`false`, turning off an inherited underline) the
    /// underline decoration on this span.
    pub fn underline(mut self, enabled: bool) -> Self {
        self.underline = if enabled {
            SpanDecoration::Enabled(TextColor::Inherit)
        } else {
            SpanDecoration::None
        };
        self
    }
    /// Enables an underline on this span with a fixed linear color.
    pub fn underline_color(mut self, color: Color) -> Self {
        self.underline = SpanDecoration::Enabled(TextColor::Literal(color));
        self
    }
    /// Enables an underline on this span following a theme color role.
    pub fn underline_color_role(mut self, role: ColorRole) -> Self {
        self.underline = SpanDecoration::Enabled(TextColor::Role(role));
        self
    }
    /// Explicitly enables (`true`, following this span's resolved foreground
    /// color) or disables (`false`, turning off an inherited strikethrough) the
    /// strikethrough decoration on this span.
    pub fn strikethrough(mut self, enabled: bool) -> Self {
        self.strikethrough = if enabled {
            SpanDecoration::Enabled(TextColor::Inherit)
        } else {
            SpanDecoration::None
        };
        self
    }
    /// Enables a strikethrough on this span with a fixed linear color.
    pub fn strikethrough_color(mut self, color: Color) -> Self {
        self.strikethrough = SpanDecoration::Enabled(TextColor::Literal(color));
        self
    }
    /// Enables a strikethrough on this span following a theme color role.
    pub fn strikethrough_color_role(mut self, role: ColorRole) -> Self {
        self.strikethrough = SpanDecoration::Enabled(TextColor::Role(role));
        self
    }
    /// Preserves a literal tint across theme changes.
    pub fn color(mut self, color: Color) -> Self {
        self.color = TextColor::Literal(color);
        self
    }
    /// Follows a theme tint, replacing any literal override.
    pub fn color_role(mut self, role: ColorRole) -> Self {
        self.color = TextColor::Role(role);
        self
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Inline {
    Text(TextSpan),
    Icon(IconSource, TextColor),
    Gap,
}
/// Owned display text composed of styled text segments and font icons.
/// Plain strings convert to one inherited segment. Icons use the themed IconSize;
/// `gap` uses IconGap. Inline icon ink is centered on the nearest text run's
/// capital height on the same visual line (70% of font size when unavailable),
/// constrained to that line's bounds. Icon-only lines center their ink vertically.
/// Icons reserve their nominal size without text leading; surrounding text retains
/// its normal line height. Default icons therefore do not enlarge buttons or tabs.
/// Larger custom icon sizes may increase the line height.
/// Preparation admits at most
/// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES) of UTF-8
/// and [`Self::MAX_SEGMENTS`] segments.
/// Rich labels are display content; editable text fields continue to edit plain strings.
///
/// Rich text is a UI-thread value, neither `Send` nor `Sync`, because a span
/// can name a registered font ([`FontId`]) or family ([`FontFamilyId`]). A
/// worker, for example the job of [`Runtime::spawn`](crate::Runtime::spawn),
/// returns plain text or its own data, and the UI thread builds the `RichText`.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct RichText {
    pub(crate) parts: Vec<Inline>,
}
impl RichText {
    /// The most segments one rich text may have when it is prepared: 1,024. Each
    /// text, span, icon and gap is one segment, including the gap that
    /// [`Self::leading_icon`] and [`Self::trailing_icon`] insert. Content with more is not
    /// rejected while it is built; preparing it fails with
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) holding
    /// [`TextLimit::Segments`](crate::TextLimit::Segments).
    pub const MAX_SEGMENTS: usize = 1024;
    /// Creates empty content; append text, spans and icons in logical reading order.
    pub fn new() -> Self {
        Self::default()
    }
    /// Appends ordinary text with inherited typography.
    pub fn text(self, text: impl Into<String>) -> Self {
        self.span(TextSpan::new(text))
    }
    /// Appends a styled segment without inserting whitespace or a line break.
    /// Empty text contributes no glyphs. Its font and size are still validated;
    /// the first text segment still supplies the paragraph's default typography.
    pub fn span(mut self, span: TextSpan) -> Self {
        self.parts.push(Inline::Text(span));
        self
    }
    /// Appends an icon with the containing control's foreground.
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.tinted_icon(icon, TextColor::Inherit)
    }
    /// Appends an icon with an explicit inherited, semantic or literal tint.
    pub fn tinted_icon(mut self, icon: impl Into<IconSource>, color: TextColor) -> Self {
        self.parts.push(Inline::Icon(icon.into(), color));
        self
    }
    /// Inserts one theme-controlled icon gap. No padding characters are required.
    pub fn gap(mut self) -> Self {
        self.parts.push(Inline::Gap);
        self
    }
    /// Prepends an icon and themed gap. An empty label receives no gap.
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        if self.parts.iter().any(|part| match part {
            Inline::Text(span) => !span.text.is_empty(),
            Inline::Icon(..) => true,
            Inline::Gap => false,
        }) {
            self.parts.insert(0, Inline::Gap);
        }
        self.parts
            .insert(0, Inline::Icon(icon.into(), TextColor::Inherit));
        self
    }
    /// Appends an icon and themed gap. An empty label receives no gap.
    pub fn trailing_icon(mut self, icon: impl Into<IconSource>) -> Self {
        if self.parts.iter().any(|part| match part {
            Inline::Text(span) => !span.text.is_empty(),
            Inline::Icon(..) => true,
            Inline::Gap => false,
        }) {
            self.parts.push(Inline::Gap);
        }
        self.icon(icon)
    }
    /// Plain textual description for inspection. Icons and layout gaps are omitted.
    /// An icon-only action must supply its own human-readable action name.
    pub fn plain_text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| {
                if let Inline::Text(span) = part {
                    Some(span.text.as_str())
                } else {
                    None
                }
            })
            .collect()
    }
    /// Returns whether this rich text contains no spans or icons.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
    /// Appends every span and icon of `other` onto this rich text.
    pub fn push_rich(&mut self, other: &Self) {
        self.parts.extend(other.parts.iter().cloned());
    }
    /// Returns the underlying string when this value is a single unstyled text
    /// span with inherited color, or `None` if it has multiple spans, icons or
    /// style overrides.
    #[must_use]
    pub fn as_plain(&self) -> Option<&str> {
        match self.parts.as_slice() {
            [Inline::Text(span)] if is_plain_span(span) => Some(&span.text),
            _ => None,
        }
    }
    /// If this rich text is a single inherited leading icon, a gap, and one
    /// unstyled inherited text span (as [`Self::leading_icon`] builds on plain
    /// text), returns that icon and plain text.
    #[must_use]
    pub fn leading_icon_plain(&self) -> Option<(&IconSource, &str)> {
        match self.parts.as_slice() {
            [
                Inline::Icon(icon, TextColor::Inherit),
                Inline::Gap,
                Inline::Text(span),
            ] if is_plain_span(span) => Some((icon, &span.text)),
            _ => None,
        }
    }
    /// Returns the prefix up to the first explicit line or paragraph break
    /// (`'\n'`, `'\r'`, `'\u{2028}'`, `'\u{2029}'`), together with whether any
    /// break was removed.
    pub fn first_line(&self) -> (Self, bool) {
        let mut parts = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            match part {
                Inline::Text(span) => {
                    if let Some(at) = span.text.find(['\n', '\r', '\u{2028}', '\u{2029}']) {
                        let mut head = span.clone();
                        head.text.truncate(at);
                        if !head.text.is_empty() {
                            parts.push(Inline::Text(head));
                        }
                        return (Self { parts }, true);
                    }
                    parts.push(Inline::Text(span.clone()));
                }
                Inline::Icon(icon, color) => parts.push(Inline::Icon(icon.clone(), *color)),
                Inline::Gap => parts.push(Inline::Gap),
            }
        }
        (Self { parts }, false)
    }
    /// Checks whether this rich text fits within [`Self::MAX_SEGMENTS`] and
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES),
    /// accounting for each inline gap and inline icon (using an upper bound of
    /// four UTF-8 bytes per standard icon role so runtime icon overrides cannot
    /// push an admitted value over the byte limit).
    ///
    /// # Errors
    /// Returns [`RuntimeError::Text`](crate::RuntimeError::Text) with
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) holding
    /// [`TextLimit::Segments`](crate::TextLimit::Segments) when the segment
    /// count exceeds [`Self::MAX_SEGMENTS`], and
    /// [`RuntimeError::TextEdit`](crate::RuntimeError::TextEdit) with
    /// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge) when the
    /// resolved UTF-8 byte length exceeds
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES).
    pub fn check_limits(&self) -> Result<(), crate::RuntimeError> {
        if self.parts.len() > Self::MAX_SEGMENTS {
            return Err(crate::TextError::TooLarge(crate::TextLimit::Segments).into());
        }
        let mut bytes = 0usize;
        for part in &self.parts {
            let add = match part {
                Inline::Text(span) => span.text.len(),
                Inline::Gap => '\u{fffc}'.len_utf8(),
                Inline::Icon(IconSource::Custom(glyph), _) => glyph.character.len_utf8(),
                Inline::Icon(IconSource::Standard(_), _) => 4,
            };
            bytes = bytes.saturating_add(add);
            if bytes > crate::TextEditError::MAX_TEXT_BYTES {
                return Err(crate::TextEditError::TooLarge.into());
            }
        }
        Ok(())
    }
    // Unused dimensions do not participate in resolved geometry or its cache key.
    pub(crate) fn metrics(
        &self,
        mut metric: impl FnMut(crate::MetricRole) -> f32,
    ) -> (f32, f32, Vec<(crate::MetricRole, f32)>) {
        let size = if self.has_icons() {
            metric(crate::MetricRole::IconSize)
        } else {
            0.0
        };
        let gap = if self.has_gaps() {
            metric(crate::MetricRole::IconGap)
        } else {
            0.0
        };
        let mut sizes = Vec::new();
        for part in &self.parts {
            if let Inline::Text(span) = part
                && let Some(crate::Spacing::Theme(role)) = span.size
                && !sizes.iter().any(|(key, _)| *key == role)
            {
                sizes.push((role, metric(role)));
            }
        }
        (size, gap, sizes)
    }
    /// Returns whether this rich text contains any inline icon spans.
    #[must_use]
    pub fn has_icons(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Inline::Icon(..)))
    }
    pub(crate) fn has_gaps(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Inline::Gap))
    }
}
fn is_plain_span(span: &TextSpan) -> bool {
    span.font.is_none()
        && span.size.is_none()
        && span.weight.is_none()
        && span.font_style.is_none()
        && span.underline == SpanDecoration::Inherit
        && span.strikethrough == SpanDecoration::Inherit
        && span.color == TextColor::Inherit
}

impl From<String> for RichText {
    fn from(text: String) -> Self {
        Self::new().text(text)
    }
}
impl From<&str> for RichText {
    fn from(text: &str) -> Self {
        Self::new().text(text)
    }
}

// All embedded floats are validated finite quantities; equality is reflexive.
impl Eq for TextColor {}
impl std::hash::Hash for TextColor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Self::Inherit => {}
            Self::Role(role) => role.hash(state),
            Self::Literal(color) => {
                for channel in color.channels() {
                    let bits = if channel == 0.0 { 0 } else { channel.to_bits() };
                    bits.hash(state);
                }
            }
        }
    }
}
impl Eq for TextSpan {}
impl Eq for Inline {}
impl Eq for RichText {}
