//! The text service: resolving, caching, preparing and fitting text.

use super::{
    MAX_SIDE,
    cache::{
        CACHE_BYTES, CachedText, Key, LruCache, PHASE_LINE_ENTRIES, PhaseGlyphKey, PhaseLineKey,
        PlainKey,
    },
    coverage::MaskPart,
    decorations, effective_scale,
    error::{TextError, TextLimit},
    fallback,
    fit::{self, FittedText, TextOverflow},
    fonts::FontSource,
    format::TextFormat,
    layout::TextLayout,
    prepared, raster, registry, repair,
    resolve::Resolved,
    rich::RichText,
    shape::Shaped,
    tabs::TextBrush,
};
use crate::RuntimeError;
use std::{cell::RefCell, rc::Rc, sync::Arc};
#[cfg(test)]
use {super::style::TextStyle, std::cell::Cell};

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
    pub(crate) const fn span_sizes(mut self, sizes: &'a [(crate::MetricRole, f32)]) -> Self {
        self.span_sizes = sizes;
        self
    }
    /// The size noted for the spans in `role`.
    pub(super) fn span_size(&self, role: crate::MetricRole) -> Option<f32> {
        let (_, size) = self.span_sizes.iter().find(|(key, _)| *key == role)?;
        Some(*size)
    }
    /// The scale text of the given logical sizes is prepared at.
    ///
    /// # Errors
    /// Returns [`TextError::Geometry`] when a size, the scale or the width is
    /// invalid.
    pub(super) fn checked_scale(
        &self,
        sizes: impl IntoIterator<Item = f32>,
    ) -> Result<f64, TextError> {
        let mut sized = true;
        let sizes = sizes.into_iter();
        let sizes = sizes.inspect(|size| sized &= size.is_finite() && *size > 0.0);
        let scale = effective_scale(self.scale, sizes);
        let physical = scale as f32;
        if sized
            && physical.is_finite()
            && physical > 0.0
            && self
                .width
                .is_none_or(|width| width.is_finite() && width >= 0.0)
        {
            Ok(scale)
        } else {
            Err(TextError::Geometry)
        }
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
    pub(super) phase_glyphs: LruCache<PhaseGlyphKey, Arc<raster::GlyphRaster>>,
    pub(super) phase_lines: LruCache<PhaseLineKey, Arc<[MaskPart]>>,
    /// Lazily cached blank-outline checks per `(blob_id, face_index, glyph_id, coords)`
    /// for admitted discovered fonts.
    pub(super) blank_glyphs: LruCache<repair::BlankGlyphKey, bool>,
    /// Recent truncation results, so layout and paint at an unchanged width
    /// reuse their cut instead of searching again.
    pub(super) fits: LruCache<fit::FitKey, usize>,
    #[cfg(test)]
    pub(super) probe: Probe,
}
/// What unit tests count and switch in the service.
#[cfg(test)]
pub(super) struct Probe {
    /// Renders coverage at preparation, as before it became lazy, so unit
    /// tests can read it; a test of laziness turns it off.
    pub(super) eager_coverage: bool,
    /// Off for the pre-fix reference: tabs keep their ordinary brush.
    pub(super) hide_tabs: bool,
    pub(super) resolutions: Cell<usize>,
    pub(super) fit_searches: Cell<usize>,
    /// How many times text was shaped, cached or not.
    pub(super) shapings: Cell<usize>,
    /// How many Parley layouts were built: one per shaping, two when a font
    /// ligates a tab with printable text.
    pub(super) parley_builds: Cell<usize>,
    /// The longest text shaped, in bytes.
    pub(super) longest_shaped: Cell<usize>,
}
#[cfg(test)]
impl Probe {
    pub(super) fn count_shaping(&self, text: &str) {
        self.shapings.set(self.shapings.get() + 1);
        let longest = self.longest_shaped.get().max(text.len());
        self.longest_shaped.set(longest);
    }
}
#[cfg(test)]
impl Default for Probe {
    fn default() -> Self {
        Self {
            eager_coverage: true,
            hide_tabs: true,
            resolutions: Cell::default(),
            fit_searches: Cell::default(),
            shapings: Cell::default(),
            parley_builds: Cell::default(),
            longest_shaped: Cell::default(),
        }
    }
}
impl TextService {
    #[cfg(test)]
    pub(crate) fn new() -> Result<Self, TextError> {
        Self::with_test_source(&super::fonts::test_noto_fonts())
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
            rasterizer: raster::GlyphRasterizer::default(),
            paragraphs: Default::default(),
            cache: prepared::PreparedCache::default(),
            search: fallback::SearchRun::default(),
            phase_glyphs: LruCache::new(4096, CACHE_BYTES),
            phase_lines: LruCache::new(PHASE_LINE_ENTRIES, CACHE_BYTES),
            blank_glyphs: LruCache::new(4096, 128 * 1024),
            fits: fit::memory(),
            #[cfg(test)]
            probe: Probe::default(),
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
    /// The key plain text is prepared under.
    pub(super) fn plain_key<'t>(
        &mut self,
        text: &'t str,
        request: TextRequest<'_>,
    ) -> Result<PlainKey<&'t str>, RuntimeError> {
        // Invalid geometry asks no font source.
        let scale = request.checked_scale([request.font_size])?;
        Ok(PlainKey {
            text,
            face: self.default_typeface(request)?,
            width: request.width,
            scale,
            fallback_generation: self.registry.fallback_generation(),
        })
    }
    pub(super) fn prepare_plain_with_budget(
        &mut self,
        text: &str,
        request: TextRequest<'_>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<TextLayout, RuntimeError> {
        // Borrow the request until a miss. Ordinary rich controls use this path too.
        let plain = self.plain_key(text, request)?;
        if let Some(entry) = self.cache.find_plain(&plain) {
            return Ok(entry.layout.clone());
        }
        let resolved = self.resolve(&RichText::from(text), request)?;
        self.prepare_resolved(resolved, request, None, budget)
    }
    pub(crate) fn prepare_rich(
        &mut self,
        text: &RichText,
        request: TextRequest<'_>,
    ) -> Result<TextLayout, RuntimeError> {
        if !request.gap.is_finite() || request.gap < 0.0 {
            return Err(TextError::Geometry.into());
        }
        if let Some(plain) = text.as_plain() {
            return self.prepare_plain(plain, request);
        }
        let resolved = self.resolve(text, request)?;
        let mut budget = fallback::FallbackBudget::new();
        let layout = self.prepare_resolved(resolved, request, None, &mut budget)?;
        self.note_search(&budget, request.reads);
        Ok(layout)
    }
    /// The key of `resolved` under the fallback fonts there are now.
    pub(super) fn key(
        &self,
        resolved: Resolved,
        request: TextRequest<'_>,
    ) -> Result<Key, TextError> {
        let sizes = resolved.spans.iter().map(|span| span.face.size);
        Ok(Key {
            scale: request.checked_scale(sizes.chain([resolved.default.size]))?,
            width: request.width,
            fallback_generation: self.registry.fallback_generation(),
            resolved,
        })
    }
    /// Prepares resolved text through the cache; `shaped`, when given, is
    /// this very text already shaped under the same key, which a cache miss
    /// rasterizes instead of shaping again.
    pub(super) fn prepare_resolved(
        &mut self,
        resolved: Resolved,
        request: TextRequest<'_>,
        shaped: Option<Shaped>,
        budget: &mut fallback::FallbackBudget,
    ) -> Result<TextLayout, RuntimeError> {
        let mut key = self.key(resolved, request)?;
        // A gap that is not even finite at this scale does not fit either.
        let scale = key.scale as f32;
        let fits = |(_, gap): &(usize, f32)| *gap * scale <= MAX_SIDE as f32;
        if !key.resolved.gaps.iter().all(fits) {
            return Err(TextError::TooLarge(TextLimit::RasterSide).into());
        }
        if let Some(entry) = self.cache.find_key(&key) {
            return Ok(entry.layout.clone());
        }
        let shaped = match shaped {
            Some(shaped) => shaped,
            None => self.shape(&key, parley::BaseDirection::Auto, budget)?,
        };
        let layout = self.measure(&key.resolved, scale, shaped.layout)?;
        // Shaping may have admitted fallback fonts, which this text now has.
        key.fallback_generation = self.registry.fallback_generation();
        #[cfg(test)]
        if self.probe.eager_coverage {
            self.coverage(&layout)?;
        }
        if shaped.cacheable {
            // Coverage is accounted when the entry is cached, before it is
            // rendered, so the budget bounds what painting will retain.
            let bytes = layout.coverage_bytes
                + layout.decorations.len() * size_of::<decorations::DecorationLine>()
                + key.resolved.text.len() * 128
                + key.resolved.bytes()
                + layout.signature.bytes()
                + size_of::<CachedText>();
            self.cache.insert(CachedText {
                key,
                signature: layout.signature.clone(),
                layout: layout.clone(),
                bytes,
            });
        }
        Ok(layout)
    }
}
