//! The text service: resolving, caching, preparing and fitting text.

use super::{
    MAX_SIDE,
    cache::{
        CACHE_BYTES, CachedGlyph, CachedText, Key, LruCache, PHASE_LINE_ENTRIES, PhaseGlyphKey,
        PhaseLineKey,
    },
    coverage::MaskPart,
    decorations, effective_scale,
    error::{TextError, TextLimit},
    fallback,
    fit::{self, FittedText, TextOverflow},
    fonts::FontSource,
    format::{FontStyle, FontWeight, TextFormat},
    layout::TextLayout,
    prepared, raster, registry,
    rich::{self, RichText, TextColor},
    tabs::TextBrush,
};
#[cfg(test)]
use super::{fonts::FontData, style::TextStyle};
use crate::RuntimeError;
#[cfg(test)]
use std::cell::Cell;
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[derive(Clone, PartialEq)]
pub(super) struct ResolvedSpan {
    pub(super) range: std::ops::Range<usize>,
    pub(super) font: usize,
    pub(super) size: f32,
    pub(super) weight: FontWeight,
    pub(super) font_style: FontStyle,
    pub(super) underline_brush: Option<usize>,
    pub(super) strikethrough_brush: Option<usize>,
    pub(super) brush: usize,
    pub(super) icon: bool,
}
/// The character that holds an inline gap's place in resolved text.
const OBJECT_REPLACEMENT: char = '\u{FFFC}';
#[derive(Clone, PartialEq)]
pub(super) struct Resolved {
    pub(super) text: String,
    pub(super) spans: Vec<ResolvedSpan>,
    pub(super) gaps: Vec<(usize, f32)>,
    pub(super) colors: Vec<TextColor>,
    pub(super) icon_brushes: Vec<bool>,
    pub(super) default_font: usize,
    pub(super) default_size: f32,
    pub(super) default_weight: FontWeight,
    pub(super) default_font_style: FontStyle,
    pub(super) default_underline: Option<TextColor>,
    pub(super) default_strikethrough: Option<TextColor>,
}
impl Resolved {
    fn bytes(&self) -> usize {
        self.text.capacity()
            + self.spans.capacity() * size_of::<ResolvedSpan>()
            + self.gaps.capacity() * size_of::<(usize, f32)>()
            + self.colors.capacity() * size_of::<TextColor>()
            + self.icon_brushes.capacity() * size_of::<bool>()
    }
}

enum TextCacheState {
    Pending(FontSource),
    Ready(Box<TextService>),
    Closed,
}

/// One UI-local cache shared by all preparation contexts.
pub(crate) struct TextCache {
    state: RefCell<TextCacheState>,
    owner: Rc<()>,
}
impl TextCache {
    pub(crate) fn new(source: FontSource) -> Self {
        Self {
            state: RefCell::new(TextCacheState::Pending(source)),
            owner: Rc::new(()),
        }
    }
    pub(crate) fn with_service<T>(
        &self,
        f: impl FnOnce(&mut TextService) -> Result<T, RuntimeError>,
    ) -> Result<T, RuntimeError> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)?;
        if let TextCacheState::Pending(source) = &*state {
            let service = TextService::with_source(self.owner.clone(), source)?;
            *state = TextCacheState::Ready(Box::new(service));
        }
        match &mut *state {
            TextCacheState::Ready(service) => f(service),
            TextCacheState::Closed => Err(RuntimeError::Closed),
            TextCacheState::Pending(_) => Err(TextError::Font.into()),
        }
    }
    /// Whether the run of font searches has anything left, and whether one of
    /// them waits to go on. Never creates the service.
    pub(crate) fn search_state(&self) -> (bool, bool) {
        self.state.try_borrow().map_or((false, false), |state| {
            if let TextCacheState::Ready(service) = &*state {
                (service.search.active(), service.search.unfinished)
            } else {
                (false, false)
            }
        })
    }
    /// Lets the unfinished searches go on in the texts prepared from now on.
    pub(crate) fn continue_search(&self) {
        self.with_search(fallback::SearchRun::next_turn);
    }
    /// Forgets the run of font searches: no component waits for one.
    pub(crate) fn end_search(&self) {
        self.with_search(fallback::SearchRun::end);
    }
    fn with_search(&self, f: impl FnOnce(&mut fallback::SearchRun)) {
        if let Ok(mut state) = self.state.try_borrow_mut()
            && let TextCacheState::Ready(service) = &mut *state
        {
            f(&mut service.search);
        }
    }
    pub(crate) fn clear(&self) {
        *self.state.borrow_mut() = TextCacheState::Closed;
    }
    pub(crate) fn prepare(
        &self,
        text: &str,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        self.with_service(|s| s.prepare_plain(text, request))
    }
    pub(crate) fn prepare_rich(
        &self,
        text: &RichText,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        self.with_service(|s| s.prepare_rich(text, request))
    }
    pub(crate) fn fit(
        &self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        overflow: TextOverflow,
    ) -> Result<FittedText, RuntimeError> {
        self.with_service(|s| s.fit_plain(text, request, width, overflow))
    }
}

/// Everything one text preparation takes besides its content.
#[derive(Clone, Copy)]
pub(crate) struct TextRequest<'a> {
    /// Logical wrapping width, or `None` for one unwrapped line per paragraph.
    pub(crate) width: Option<f32>,
    /// Physical pixels per logical pixel wanted. Preparation lowers it for text
    /// above [`MAX_FONT_PIXELS`]; the layout records the scale it used.
    pub(crate) scale: f64,
    /// Selects the default font role and whole-text typography overrides.
    pub(crate) format: TextFormat,
    /// Logical size of text without an explicit span size.
    pub(crate) font_size: f32,
    span_sizes: &'a [(crate::MetricRole, f32)],
    /// Logical size of inline icons; zero omits them.
    pub(crate) icon_size: f32,
    /// Logical width of each inline gap.
    pub(crate) gap: f32,
    /// Receives the bits of the font and icon roles the text reads.
    pub(crate) reads: &'a crate::runtime::Roles,
}
impl<'a> TextRequest<'a> {
    /// Unwrapped text at scale 1 without inline icons or gaps.
    pub(crate) fn new(
        format: impl Into<TextFormat>,
        font_size: f32,
        reads: &'a crate::runtime::Roles,
    ) -> Self {
        Self {
            width: None,
            scale: 1.0,
            format: format.into(),
            font_size,
            span_sizes: &[],
            icon_size: 0.0,
            gap: 0.0,
            reads,
        }
    }
    pub(crate) const fn width(mut self, width: Option<f32>) -> Self {
        self.width = width;
        self
    }
    pub(crate) const fn scale(mut self, scale: f64) -> Self {
        self.scale = scale;
        self
    }
    pub(crate) fn span_sizes(mut self, sizes: &'a [(crate::MetricRole, f32)]) -> Self {
        self.span_sizes = sizes;
        self
    }
    /// Sets the logical icon size and gap width used by rich text.
    pub(crate) const fn inline(mut self, icon_size: f32, gap: f32) -> Self {
        self.icon_size = icon_size;
        self.gap = gap;
        self
    }
}
pub(crate) struct TextService {
    pub(crate) fonts: parley::FontContext,
    pub(crate) registry: registry::Registry,
    pub(super) layout: parley::LayoutContext<TextBrush>,
    pub(super) rasterizer: raster::GlyphRasterizer,
    pub(super) paragraphs: raster::tiles::ParagraphCache,
    pub(super) cache: prepared::PreparedCache,
    pub(super) search: fallback::SearchRun,
    /// Renders coverage at preparation, as before it became lazy, so unit
    /// tests can read it; a test of laziness turns it off.
    #[cfg(test)]
    pub(super) eager_coverage: bool,
    pub(super) phase_glyphs: LruCache<PhaseGlyphKey, CachedGlyph>,
    pub(super) phase_lines: LruCache<PhaseLineKey, Arc<[MaskPart]>>,
    /// Lazily cached blank-outline checks per `(blob_id, face_index, glyph_id, coords)`
    /// for admitted discovered fonts.
    pub(super) blank_glyphs: LruCache<fallback::BlankGlyphKey, bool>,
    /// Recent truncation results, so layout and paint at an unchanged width
    /// reuse their cut instead of searching again.
    pub(super) fits: LruCache<FitKey, usize>,
    #[cfg(test)]
    pub(super) resolutions: Cell<usize>,
    #[cfg(test)]
    pub(super) fit_searches: Cell<usize>,
    /// How many times text was shaped, cached or not.
    #[cfg(test)]
    pub(super) shapings: Cell<usize>,
    /// How many Parley layouts were built: one per shaping, two when a font
    /// ligates a tab with printable text.
    #[cfg(test)]
    pub(super) parley_builds: Cell<usize>,
    /// Off for the pre-fix reference: tabs keep their ordinary brush.
    #[cfg(test)]
    pub(super) hide_tabs: bool,
    /// The longest text shaped, in bytes.
    #[cfg(test)]
    pub(super) longest_shaped: Cell<usize>,
}
/// Everything that decides where plain text is cut to fit a width.
#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct FitKey {
    /// The first line, which is all a truncation shows.
    line: String,
    /// Whether more text follows the line, so the ellipsis always shows.
    more: bool,
    /// Whether `line` is the bounded cut of a longer line, whose cluster
    /// boundaries at the join differ from a text of the same bytes.
    cut: bool,
    font: usize,
    size: u32,
    weight: u32,
    font_style: FontStyle,
    underline: bool,
    strikethrough: bool,
    scale: u64,
    width: u32,
    overflow: TextOverflow,
    fallback_generation: u64,
}
/// The most truncation results the service remembers: enough for a canvas
/// that fits a name in each of many items every time it paints.
pub(super) const FIT_MEMORY: usize = 1024;
/// The most bytes of text those results keep.
const FIT_MEMORY_BYTES: usize = 1024 * 1024;
impl TextService {
    #[cfg(test)]
    pub(crate) fn noto_source() -> FontSource {
        FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid")
    }
    #[cfg(test)]
    pub(crate) fn new() -> Result<Self, TextError> {
        Self::with_source(Rc::new(()), &Self::noto_source())
    }
    #[cfg(test)]
    pub(crate) fn with_test_source(source: &FontSource) -> Result<Self, TextError> {
        Self::with_source(Rc::new(()), source)
    }
    fn with_source(owner: Rc<()>, source: &FontSource) -> Result<Self, TextError> {
        let mut fonts = parley::FontContext {
            collection: parley::fontique::Collection::new(parley::fontique::CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            source_cache: parley::fontique::SourceCache::new(Default::default()),
        };
        let registry = registry::Registry::new(owner, &mut fonts, source)?;
        Ok(Self {
            fonts,
            registry,
            layout: parley::LayoutContext::new(),
            rasterizer: raster::GlyphRasterizer::new(),
            paragraphs: Default::default(),
            cache: prepared::PreparedCache::default(),
            search: fallback::SearchRun::default(),
            #[cfg(test)]
            eager_coverage: true,
            phase_glyphs: LruCache::new(4096, CACHE_BYTES),
            phase_lines: LruCache::new(PHASE_LINE_ENTRIES, CACHE_BYTES),
            blank_glyphs: LruCache::new(4096, 128 * 1024),
            fits: LruCache::new(FIT_MEMORY, FIT_MEMORY_BYTES),
            #[cfg(test)]
            resolutions: Cell::new(0),
            #[cfg(test)]
            fit_searches: Cell::new(0),
            #[cfg(test)]
            shapings: Cell::new(0),
            #[cfg(test)]
            parley_builds: Cell::new(0),
            #[cfg(test)]
            hide_tabs: true,
            #[cfg(test)]
            longest_shaped: Cell::new(0),
        })
    }
    #[cfg(test)]
    pub(crate) fn prepare(
        &mut self,
        text: &str,
        width: Option<f32>,
        scale: f64,
        style: TextStyle,
    ) -> Result<TextLayout, RuntimeError> {
        self.prepare_plain(
            text,
            TextRequest::new(style, style.pixels(), &crate::runtime::Roles::default())
                .width(width)
                .scale(scale),
        )
    }
    pub(super) fn prepare_plain(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        let mut budget = fallback::FallbackBudget::new();
        let layout = self.prepare_plain_with_budget(text, request, &mut budget)?;
        self.note_search(&budget, request.reads);
        Ok(layout)
    }
    /// Marks the component reading `reads` for preparation when its unfinished
    /// font search goes on.
    pub(super) fn note_search(
        &mut self,
        budget: &fallback::FallbackBudget,
        reads: &crate::runtime::Roles,
    ) {
        if budget.unfinished {
            reads.add(fallback::UNFINISHED_SEARCH);
            self.search.unfinished = true;
        }
    }
    fn prepare_plain_with_budget(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<TextLayout, RuntimeError> {
        let TextRequest {
            width,
            format,
            font_size,
            reads,
            ..
        } = request;
        let scale = effective_scale(request.scale, [font_size]);
        let role = format.style().font_role();
        reads.add(role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        let generation = self.registry.fallback_generation();
        // Borrow the request until a miss. Ordinary rich controls use this path too.
        if format.underline().is_none()
            && format.strikethrough().is_none()
            && let Some(entry) = self.cached_plain(
                text,
                width,
                scale,
                font,
                font_size,
                format.weight(),
                format.font_style(),
                generation,
            )
        {
            return Ok(entry.layout.clone());
        }
        let request = TextRequest::new(format, font_size, reads);
        let resolved = self.resolve(&RichText::from(text), request)?;
        self.prepare_resolved(resolved, request.width(width).scale(scale), None, budget)
    }
    /// The cached layout of plain undecorated `text` in the role's default font,
    /// exactly as `prepare_plain` would prepare it.
    #[allow(clippy::too_many_arguments)]
    fn cached_plain(
        &mut self,
        text: &str,
        width: Option<f32>,
        scale: f64,
        font: usize,
        font_size: f32,
        weight: FontWeight,
        font_style: FontStyle,
        fallback_generation: u64,
    ) -> Option<&CachedText> {
        self.cache.find_plain(
            text,
            width,
            scale,
            font,
            font_size,
            weight,
            font_style,
            fallback_generation,
        )
    }
    pub(super) fn resolve(
        &mut self,
        content: &RichText,
        request: TextRequest<'_>,
    ) -> Result<Resolved, RuntimeError> {
        let TextRequest {
            format,
            font_size,
            icon_size,
            gap,
            reads,
            ..
        } = request;
        #[cfg(test)]
        self.resolutions.set(self.resolutions.get() + 1);
        if content.parts.len() > RichText::MAX_SEGMENTS {
            return Err(TextError::TooLarge(TextLimit::Segments).into());
        }
        let role = format.style().font_role();
        let default_weight = format.weight();
        let default_font_style = format.font_style();
        let mut resolved = Resolved {
            text: String::new(),
            spans: Vec::new(),
            gaps: Vec::new(),
            colors: vec![TextColor::Inherit],
            icon_brushes: vec![false],
            default_font: 0,
            default_size: font_size,
            default_weight,
            default_font_style,
            default_underline: format.underline(),
            default_strikethrough: format.strikethrough(),
        };
        let intern_color = |resolved: &mut Resolved, color: TextColor| -> usize {
            if let Some(i) = resolved
                .colors
                .iter()
                .zip(&resolved.icon_brushes)
                .position(|(c, is_icon)| *c == color && !is_icon)
            {
                i
            } else {
                resolved.colors.push(color);
                resolved.icon_brushes.push(false);
                resolved.colors.len() - 1
            }
        };
        // The paragraph's empty-line metrics use the default font even when every
        // visible run overrides it. The first text span sets that default; an icon
        // must not change paragraph typography just because it precedes text, and
        // icon-only rich text must not require a text font.
        let mut first = true;
        let mut first_icon_font = None;
        for part in &content.parts {
            let (text, font, size, weight, font_style, underline, strikethrough, color, icon) =
                match part {
                    rich::Inline::Text(span) => {
                        let font = match &span.font {
                            Some(rich::FontChoice::Exact(id)) => {
                                self.registry.validate_face_family(id)?
                            }
                            Some(rich::FontChoice::Family(id)) => {
                                self.registry.validate_family(id)?
                            }
                            choice => {
                                let r = if let Some(rich::FontChoice::Role(r)) = choice {
                                    *r
                                } else {
                                    role
                                };
                                reads.add(r.mask());
                                self.registry
                                    .default_family_index(&mut self.fonts, r)?
                                    .ok_or(TextError::NoFont)?
                            }
                        };
                        (
                            std::borrow::Cow::Borrowed(span.text.as_str()),
                            font,
                            match span.size {
                                None => font_size,
                                Some(crate::Spacing::Fixed(length)) => length.get(),
                                Some(crate::Spacing::Theme(role)) => {
                                    request
                                        .span_sizes
                                        .iter()
                                        .find(|(key, _)| *key == role)
                                        .ok_or(TextError::Geometry)?
                                        .1
                                }
                            },
                            span.weight.unwrap_or(default_weight),
                            span.font_style.unwrap_or(default_font_style),
                            span.underline.resolve(format.underline(), span.color),
                            span.strikethrough
                                .resolve(format.strikethrough(), span.color),
                            span.color,
                            false,
                        )
                    }
                    rich::Inline::Icon(source, color) => {
                        let (font, ch, mask) = self.registry.icon(source)?;
                        reads.add(mask);
                        if first_icon_font.is_none() {
                            first_icon_font = Some(font);
                        }
                        (
                            std::borrow::Cow::Owned(ch.to_string()),
                            font,
                            icon_size,
                            FontWeight::NORMAL,
                            FontStyle::Normal,
                            None,
                            None,
                            *color,
                            true,
                        )
                    }
                    rich::Inline::Gap => {
                        // Parley places an inline box at an object replacement
                        // character of its own in the text.
                        if resolved.text.len() + OBJECT_REPLACEMENT.len_utf8()
                            > crate::TextEditError::MAX_TEXT_BYTES
                        {
                            return Err(crate::TextEditError::TooLarge.into());
                        }
                        resolved.gaps.push((resolved.text.len(), gap));
                        resolved.text.push(OBJECT_REPLACEMENT);
                        continue;
                    }
                };
            if icon && size == 0.0 {
                continue;
            }
            if !size.is_finite() || size <= 0.0 {
                return Err(TextError::Geometry.into());
            }
            if resolved.text.len() + text.len() > crate::TextEditError::MAX_TEXT_BYTES {
                return Err(crate::TextEditError::TooLarge.into());
            }
            if first && !icon {
                resolved.default_font = font;
                resolved.default_size = size;
                resolved.default_weight = weight;
                resolved.default_font_style = font_style;
                resolved.default_underline = underline;
                resolved.default_strikethrough = strikethrough;
                first = false;
            }
            // Keep validation and paragraph defaults above, but never pass an
            // empty style range to the shaper (including between inline icons).
            if text.is_empty() {
                continue;
            }
            let start = resolved.text.len();
            resolved.text.push_str(&text);
            // An icon needs its own brush boundary even when a custom icon uses
            // the same font and color as adjacent text. Ordinary text can merge.
            let brush = if icon {
                resolved.colors.push(color);
                resolved.icon_brushes.push(true);
                resolved.colors.len() - 1
            } else {
                intern_color(&mut resolved, color)
            };
            let underline_brush = underline.map(|c| intern_color(&mut resolved, c));
            let strikethrough_brush = strikethrough.map(|c| intern_color(&mut resolved, c));
            resolved.spans.push(ResolvedSpan {
                range: start..resolved.text.len(),
                font,
                size,
                weight,
                font_style,
                underline_brush,
                strikethrough_brush,
                brush,
                icon,
            });
        }
        if first {
            if let Some(icon_font) = first_icon_font {
                resolved.default_font = icon_font;
                resolved.default_weight = FontWeight::NORMAL;
                resolved.default_font_style = FontStyle::Normal;
                resolved.default_underline = None;
                resolved.default_strikethrough = None;
            } else {
                reads.add(role.mask());
                resolved.default_font = self
                    .registry
                    .default_family_index(&mut self.fonts, role)?
                    .ok_or(TextError::NoFont)?;
            }
        }
        Ok(resolved)
    }
    pub(crate) fn prepare_rich(
        &mut self,
        text: &RichText,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        if request.gap.is_finite()
            && request.gap >= 0.0
            && let Some(plain) = text.as_plain()
        {
            return self.prepare_plain(plain, request);
        }
        let resolved = self.resolve(text, request)?;
        let mut budget = fallback::FallbackBudget::new();
        let layout = self.prepare_resolved(resolved, request, None, &mut budget)?;
        self.note_search(&budget, request.reads);
        Ok(layout)
    }
    /// Unwrapped logical width of plain text, shaped without rasterizing.
    pub(super) fn plain_width(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<f32, RuntimeError> {
        Ok(self.plain_shape(text, request, budget)?.0)
    }
    /// Shapes plain text unwrapped without rasterizing, under the key
    /// `prepare_plain` would prepare it with, and returns its logical width
    /// with the key, the shaped layout and whether it may be cached.
    fn plain_shape(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<(f32, Key, parley::Layout<TextBrush>, bool), RuntimeError> {
        let scale = effective_scale(request.scale, [request.font_size]);
        let plain = TextRequest::new(request.format, request.font_size, request.reads);
        let resolved = self.resolve(&RichText::from(text), plain)?;
        let mut key = Key {
            resolved,
            width: None,
            scale,
            fallback_generation: self.registry.fallback_generation(),
        };
        let (layout, cacheable) = self.build_layout(&key, budget)?;
        key.fallback_generation = self.registry.fallback_generation();
        Ok((layout.width() / scale as f32, key, layout, cacheable))
    }
    /// Prepares plain text to fit `width` as `overflow` asks. A truncated
    /// result is searched once per text, font, size, scale and width: the
    /// search shapes candidates without rasterizing them, and the cut is
    /// remembered so later layout passes prepare only the shown text.
    pub(crate) fn fit_plain(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        overflow: TextOverflow,
    ) -> Result<FittedText, RuntimeError> {
        if !width.is_finite() || width < 0.0 {
            return Err(TextError::Geometry.into());
        }
        if overflow == TextOverflow::Wrap {
            return Ok(FittedText {
                layout: self.prepare_plain(text, request.width(Some(width)))?,
                shown: None,
            });
        }
        let request = request.width(None);
        // A line too long to prepare is cut first; the cut always shows the
        // ellipsis, as a line followed by a line break does.
        let bounded = fit::bounded(text, overflow);
        let (line, bounds, broken) = match &bounded {
            Some((cut, bounds)) => (cut.as_str(), bounds.clone(), true),
            None => fit::clusters(text),
        };
        let role = request.format.style().font_role();
        request.reads.add(role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        // One aggregate operation budget shared across fit retries; each
        // restart requires `fallback_generation` to advance (bounded by
        // `MAX_DISCOVERED_FAMILIES` + `MAX_DISCOVERED_FACES`), proving termination.
        let mut budget = fallback::FallbackBudget::new();
        loop {
            let gen_before = self.registry.fallback_generation();
            let key = FitKey {
                line: line.to_owned(),
                more: broken,
                cut: bounded.is_some(),
                font,
                size: request.font_size.to_bits(),
                weight: request.format.weight().get().to_bits(),
                font_style: request.format.font_style(),
                underline: request.format.underline().is_some(),
                strikethrough: request.format.strikethrough().is_some(),
                scale: effective_scale(request.scale, [request.font_size]).to_bits(),
                width: width.to_bits(),
                overflow,
                fallback_generation: gen_before,
            };
            // A cut is remembered only for a text that did not fit at this key,
            // so with one the whole text is not measured again.
            let remembered = self.fits.get(&key);
            if remembered.is_none()
                && !broken
                && let Some(full) = self.fit_whole(text, request, width, &mut budget)?
            {
                self.note_search(&budget, request.reads);
                return Ok(FittedText {
                    layout: full,
                    shown: None,
                });
            }
            if self.registry.fallback_generation() != gen_before {
                continue;
            }
            let count = bounds.len() - 1;
            // Without a line break the whole line did not fit, so at least one
            // cluster goes; after a break the whole first line may stay.
            let most = if broken {
                count
            } else {
                count.saturating_sub(1)
            };
            let mut restarted = false;
            let mut kept = match remembered {
                Some(kept) => kept,
                None => {
                    #[cfg(test)]
                    self.fit_searches.set(self.fit_searches.get() + 1);
                    let (mut low, mut high) = (0, most);
                    while low < high {
                        let middle = (low + high).div_ceil(2);
                        let shown = fit::candidate(line, &bounds, middle, overflow);
                        // A candidate is longer with every kept cluster, so one
                        // beyond the byte limit is treated as too wide.
                        if shown.len() <= crate::TextEditError::MAX_TEXT_BYTES
                            && self.plain_width(&shown, request, &mut budget)? <= width
                        {
                            low = middle;
                        } else {
                            high = middle - 1;
                        }
                        if self.registry.fallback_generation() != gen_before {
                            restarted = true;
                            break;
                        }
                    }
                    low
                }
            };
            if restarted {
                continue;
            }
            // The search measures advances; the prepared layout also counts glyph
            // overhangs, so step back while the result is still too wide.
            loop {
                let shown = fit::candidate(line, &bounds, kept, overflow);
                if shown.len() > crate::TextEditError::MAX_TEXT_BYTES && kept > 0 {
                    kept -= 1;
                    continue;
                }
                let layout = self.prepare_plain_with_budget(&shown, request, &mut budget)?;
                if self.registry.fallback_generation() != gen_before {
                    restarted = true;
                    break;
                }
                if layout.size().width() <= width || kept == 0 {
                    if !budget.hit_limit && remembered != Some(kept) {
                        // The cache holds the line as the key and in its order.
                        let bytes = 2 * (size_of::<FitKey>() + key.line.capacity());
                        self.fits.insert(key, kept, bytes);
                    }
                    self.note_search(&budget, request.reads);
                    return Ok(FittedText {
                        layout,
                        shown: Some(shown),
                    });
                }
                kept -= 1;
            }
            if restarted {
                continue;
            }
        }
    }
    /// The whole unwrapped plain text prepared, if it fits `width`.
    ///
    /// Its advance width is read from a cached layout under the key
    /// `prepare_plain` uses, or else measured by shaping without rasterizing
    /// first: text far wider than `width` may exceed the raster limit as a
    /// whole, though a truncation fits. A fitting text then reuses that
    /// shaping for its raster, so it is shaped once. The prepared layout also
    /// counts glyph overhangs, which can still make it too wide.
    fn fit_whole(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        width: f32,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<Option<TextLayout>, RuntimeError> {
        let TextRequest {
            format,
            font_size,
            reads,
            ..
        } = request;
        let scale = effective_scale(request.scale, [font_size]);
        let role = format.style().font_role();
        reads.add(role.mask());
        let font = self
            .registry
            .default_family_index(&mut self.fonts, role)?
            .ok_or(TextError::NoFont)?;
        let generation = self.registry.fallback_generation();
        let full = if format.underline().is_none()
            && format.strikethrough().is_none()
            && let Some(entry) = self.cached_plain(
                text,
                None,
                scale,
                font,
                font_size,
                format.weight(),
                format.font_style(),
                generation,
            ) {
            reads.add(role.mask());
            if entry.layout.shaped.width() / scale as f32 > width {
                return Ok(None);
            }
            entry.layout.clone()
        } else {
            let (advance, key, shaped, cacheable) = self.plain_shape(text, request, budget)?;
            if advance > width {
                return Ok(None);
            }
            let plain = TextRequest::new(format, font_size, reads);
            self.prepare_resolved(
                key.resolved,
                plain.width(None).scale(scale),
                Some((shaped, cacheable)),
                budget,
            )?
        };
        Ok((full.size().width() <= width).then_some(full))
    }
    /// Prepares resolved text through the cache; `shaped`, when given, is
    /// this very text already shaped under the same key, which a cache miss
    /// rasterizes instead of shaping again.
    fn prepare_resolved(
        &mut self,
        resolved: Resolved,
        request: TextRequest<'_>,
        shaped: Option<(parley::Layout<TextBrush>, bool)>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<TextLayout, RuntimeError> {
        let TextRequest { width, gap, .. } = request;
        let scale = effective_scale(
            request.scale,
            std::iter::once(resolved.default_size).chain(resolved.spans.iter().map(|s| s.size)),
        );
        if !scale.is_finite()
            || scale <= 0.0
            || !(scale as f32).is_finite()
            || scale as f32 <= 0.0
            || width.is_some_and(|w| !w.is_finite() || w < 0.0)
            || !gap.is_finite()
            || gap < 0.0
        {
            return Err(TextError::Geometry.into());
        }
        if resolved.gaps.iter().any(|(_, gap)| {
            !(*gap * scale as f32).is_finite() || *gap * scale as f32 > MAX_SIDE as f32
        }) {
            return Err(TextError::TooLarge(TextLimit::RasterSide).into());
        }
        let mut key = Key {
            resolved,
            width,
            scale,
            fallback_generation: self.registry.fallback_generation(),
        };
        if let Some(entry) = self.cache.find_key(&key) {
            return Ok(entry.layout.clone());
        }
        let (signature, result, cacheable) = self.shape(&key, shaped, budget)?;
        key.fallback_generation = self.registry.fallback_generation();
        #[cfg(test)]
        if self.eager_coverage {
            self.coverage(&result)?;
        }
        if cacheable {
            // Coverage is accounted when the entry is cached, before it is
            // rendered, so the budget bounds what painting will retain.
            let bytes = result.coverage_bytes
                + result.decorations.len() * size_of::<decorations::DecorationLine>()
                + key.resolved.text.len() * 128
                + key.resolved.bytes()
                + signature.bytes()
                + size_of::<CachedText>();
            self.cache.insert(CachedText {
                key,
                signature: result.signature.clone(),
                layout: result.clone(),
                bytes,
            });
        }
        Ok(result)
    }
}
