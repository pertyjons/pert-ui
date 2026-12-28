//! Resolving rich text to families, sizes, colors and byte ranges.

use super::{
    error::{TextError, TextLimit},
    format::{FontStyle, FontWeight, TextFormat},
    rich::{FontChoice, Inline, OBJECT_REPLACEMENT, RichText, TextColor, TextSpan},
    service::{TextRequest, TextService},
};
use crate::{RuntimeError, TextEditError};
use std::ops::Range;

/// The font family, size and typographic style of text.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Typeface {
    pub(super) font: usize,
    pub(super) size: f32,
    pub(super) weight: FontWeight,
    pub(super) font_style: FontStyle,
    pub(super) underline: Option<TextColor>,
    pub(super) strikethrough: Option<TextColor>,
}
impl Typeface {
    /// Undecorated text of normal weight and style.
    fn plain(font: usize, size: f32) -> Self {
        Self::formatted(font, size, TextFormat::default())
    }
    fn formatted(font: usize, size: f32, format: TextFormat) -> Self {
        Self {
            font,
            size,
            weight: format.weight(),
            font_style: format.font_style(),
            underline: format.underline(),
            strikethrough: format.strikethrough(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct ResolvedSpan {
    pub(super) range: Range<usize>,
    pub(super) face: Typeface,
    pub(super) underline_brush: Option<usize>,
    pub(super) strikethrough_brush: Option<usize>,
    pub(super) brush: usize,
    pub(super) icon: bool,
}

#[derive(Clone, PartialEq)]
pub(super) struct Resolved {
    pub(super) text: String,
    pub(super) spans: Vec<ResolvedSpan>,
    pub(super) gaps: Vec<(usize, f32)>,
    pub(super) colors: Vec<TextColor>,
    pub(super) icon_brushes: Vec<bool>,
    /// The typeface of the paragraph itself, which empty lines take their
    /// metrics from even when every visible run has another.
    pub(super) default: Typeface,
}
impl Resolved {
    pub(super) fn bytes(&self) -> usize {
        self.text.capacity()
            + self.spans.capacity() * size_of::<ResolvedSpan>()
            + self.gaps.capacity() * size_of::<(usize, f32)>()
            + self.colors.capacity() * size_of::<TextColor>()
            + self.icon_brushes.capacity() * size_of::<bool>()
    }
    /// Whether this is what plain text in the default typeface resolves to: one
    /// span in the inherited color, or none for empty text.
    pub(super) fn is_plain(&self) -> bool {
        self.gaps.is_empty()
            && match self.spans.as_slice() {
                [] => true,
                [span] => {
                    span.face == self.default
                        && !span.icon
                        && self.colors[span.brush] == TextColor::Inherit
                }
                _ => false,
            }
    }
    /// The index of the span that holds the character at `byte`.
    pub(super) fn span_at(&self, byte: usize) -> Option<usize> {
        self.spans
            .iter()
            .position(|span| span.range.contains(&byte))
    }
    /// Appends `text` within the byte limit and returns where it is.
    fn append(&mut self, text: &str) -> Result<Range<usize>, TextEditError> {
        let start = self.text.len();
        if start + text.len() > TextEditError::MAX_TEXT_BYTES {
            return Err(TextEditError::TooLarge);
        }
        self.text.push_str(text);
        Ok(start..self.text.len())
    }
    /// The brush of ordinary text in `color`, which runs of one color share.
    fn text_brush(&mut self, color: TextColor) -> usize {
        self.colors
            .iter()
            .zip(&self.icon_brushes)
            .position(|(known, icon)| *known == color && !icon)
            .unwrap_or_else(|| self.new_brush(color, false))
    }
    fn new_brush(&mut self, color: TextColor, icon: bool) -> usize {
        self.colors.push(color);
        self.icon_brushes.push(icon);
        self.colors.len() - 1
    }
}

impl TextService {
    /// The default family of the text style's font role, noted in the request's
    /// reads.
    pub(super) fn default_family(
        &mut self,
        role: crate::FontRole,
        request: TextRequest<'_>,
    ) -> Result<usize, RuntimeError> {
        request.reads.add(role.mask());
        let family = self.registry.default_family_index(&mut self.fonts, role)?;
        Ok(family.ok_or(TextError::NoFont)?)
    }
    /// The typeface of text without overrides of its own.
    pub(super) fn default_typeface(
        &mut self,
        request: TextRequest<'_>,
    ) -> Result<Typeface, RuntimeError> {
        let font = self.default_family(request.format.style().font_role(), request)?;
        Ok(Typeface::formatted(font, request.font_size, request.format))
    }
    /// The typeface of `span`, whose own choices override the request's.
    fn span_typeface(
        &mut self,
        span: &TextSpan,
        request: TextRequest<'_>,
    ) -> Result<Typeface, RuntimeError> {
        let format = request.format;
        let font = match &span.font {
            Some(FontChoice::Exact(id)) => self.registry.validate_face_family(id)?,
            Some(FontChoice::Family(id)) => self.registry.validate_family(id)?,
            Some(FontChoice::Role(role)) => self.default_family(*role, request)?,
            None => self.default_family(format.style().font_role(), request)?,
        };
        Ok(Typeface {
            font,
            size: match span.size {
                None => request.font_size,
                Some(crate::Spacing::Fixed(length)) => length.get(),
                Some(crate::Spacing::Theme(role)) => {
                    request.span_size(role).ok_or(TextError::Geometry)?
                }
            },
            weight: span.weight.unwrap_or(format.weight()),
            font_style: span.font_style.unwrap_or(format.font_style()),
            underline: span.underline.resolve(format.underline(), span.color),
            strikethrough: span
                .strikethrough
                .resolve(format.strikethrough(), span.color),
        })
    }
    pub(super) fn resolve(
        &mut self,
        content: &RichText,
        request: TextRequest<'_>,
    ) -> Result<Resolved, RuntimeError> {
        #[cfg(test)]
        self.probe.resolutions.set(self.probe.resolutions.get() + 1);
        if content.parts.len() > RichText::MAX_SEGMENTS {
            return Err(TextError::TooLarge(TextLimit::Segments).into());
        }
        let mut resolved = Resolved {
            text: String::new(),
            spans: Vec::new(),
            gaps: Vec::new(),
            colors: vec![TextColor::Inherit],
            icon_brushes: vec![false],
            default: Typeface::plain(0, request.font_size),
        };
        // The first text span sets the paragraph's typeface; an icon must not
        // change paragraph typography just because it precedes text, and
        // icon-only rich text must not require a text font.
        let mut first_text = None;
        let mut first_icon = None;
        for part in &content.parts {
            let mut buffer = [0; 4];
            let (text, face, color, icon) = match part {
                Inline::Text(span) => {
                    let face = self.span_typeface(span, request)?;
                    (span.text.as_str(), face, span.color, false)
                }
                Inline::Icon(source, color) => {
                    let (font, character, mask) = self.registry.icon(source)?;
                    request.reads.add(mask);
                    first_icon.get_or_insert(Typeface::plain(font, request.font_size));
                    if request.icon_size == 0.0 {
                        continue;
                    }
                    let text = &*character.encode_utf8(&mut buffer);
                    let face = Typeface::plain(font, request.icon_size);
                    (text, face, *color, true)
                }
                Inline::Gap => {
                    // Parley places an inline box at an object replacement
                    // character of its own in the text.
                    let text = &*OBJECT_REPLACEMENT.encode_utf8(&mut buffer);
                    let at = resolved.append(text)?.start;
                    resolved.gaps.push((at, request.gap));
                    continue;
                }
            };
            if !face.size.is_finite() || face.size <= 0.0 {
                return Err(TextError::Geometry.into());
            }
            let range = resolved.append(text)?;
            if !icon {
                first_text.get_or_insert(face);
            }
            // The text counts for validation and the paragraph's typeface, but
            // the shaper never gets an empty style range (including between
            // inline icons).
            if range.is_empty() {
                continue;
            }
            // An icon needs its own brush boundary even when a custom icon uses
            // the same font and color as adjacent text. Ordinary text can merge.
            let brush = if icon {
                resolved.new_brush(color, true)
            } else {
                resolved.text_brush(color)
            };
            let underline_brush = face.underline.map(|color| resolved.text_brush(color));
            let strikethrough_brush = face.strikethrough.map(|color| resolved.text_brush(color));
            resolved.spans.push(ResolvedSpan {
                range,
                face,
                underline_brush,
                strikethrough_brush,
                brush,
                icon,
            });
        }
        resolved.default = match first_text.or(first_icon) {
            Some(face) => face,
            None => self.default_typeface(request)?,
        };
        Ok(resolved)
    }
}
