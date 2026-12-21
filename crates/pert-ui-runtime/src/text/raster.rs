//! Glyph outline hinting and alpha rasterization via `skrifa` and `zeno`.
//!
//! `swash::scale::ScaleContext` delegates hinting to `skrifa` with
//! `Engine::AutoFallback` and horizontal LCD smooth mode. Unhinted TrueType
//! fonts that carry a minimal `prep` table (such as Google Fonts variable
//! Noto Sans / Noto Sans Mono, which have no `fpgm`, no `cvt ` and zero glyph
//! bytecode) make `skrifa`'s FreeType-style fallback choose the TrueType
//! interpreter, bypassing its autohinter completely.
//!
//! This module drives `skrifa`'s [`ScalerFont`] directly:
//! - TrueType (`glyf`) fonts without `fpgm` or `cvt ` use
//!   [`HintOptions::auto`] so their horizontal stems snap cleanly to the
//!   physical pixel grid.
//! - Bytecode-hinted TrueType and CFF/CFF2 fonts use
//!   [`HintOptions::auto_fallback`].
//! - A TrueType font that needs its instructions for correct contours runs
//!   them whatever is asked, as `skrifa` decides.
//! - Every hinted outline uses a grayscale target with asymmetric rendering,
//!   linear metrics preserved and classic ClearType for the interpreter:
//!   horizontal stems snap vertically while Parley's linear horizontal glyph
//!   advances remain unchanged.
//!
//! Fonts are opened once per font data and index and keep the autohinter's
//! per-font data for every size; scalers are cached per font, size and
//! variation location.

pub(super) mod tiles;

use parley::fontique::Blob;
use skrifa::{
    DrawMemory, Font, GlyphId, HintOptions, OutlineSource, PathSink, RasterTarget, ScalerFont,
    instance::NormalizedCoord, raw::TableProvider,
};
use swash::zeno::{Command, Format, Mask, Origin, Placement, Scratch, Style, Vector};

/// The number of scalers kept for reuse. A scaler holds the hinting state of
/// one font at one size and variation location; an evicted one is
/// reconfigured, which reuses its memory when the hinting engine stays the
/// same.
const MAX_CACHED_SCALERS: usize = 32;

/// The number of opened fonts kept. A font keeps its parsed tables and the
/// autohinter's per-font data, shared by all of its scalers.
const MAX_CACHED_FONTS: usize = 64;

/// One rasterized (or bounds-only) glyph coverage bitmap.
#[derive(Clone, Debug)]
pub(super) struct GlyphRaster {
    pub(super) placement: Placement,
    pub(super) data: Vec<u8>,
}

/// Whether `font` draws `glyf` outlines and lacks both `fpgm` and `cvt `
/// (so it has no real stem-snapping bytecode, even if it carries a stub
/// `prep` table for dropout control) and should therefore use `skrifa`'s
/// autohinter. A font drawing `VARC` composites keeps the fallback choice.
fn uses_autohinter(font: &Font, source: OutlineSource) -> bool {
    let tables = font.tables();
    source == OutlineSource::Glyf
        && tables.fpgm().map_or(true, <[u8]>::is_empty)
        && tables.cvt().map_or(true, <[_]>::is_empty)
}

/// The hinting a scaler of a font asks for.
fn hint_options(autohint: bool) -> HintOptions {
    if autohint {
        HintOptions::auto()
    } else {
        HintOptions::auto_fallback()
    }
    .with_target(RasterTarget::Normal)
    .with_symmetric_rendering(false)
    .with_preserve_linear_metrics(true)
    // The interpreter keeps the ClearType behavior of skrifa's earlier
    // hinting API, which grid fits whatever a `gasp` table asks.
    .with_classic_cleartype(true)
}

/// One opened font, or `None` for data that opens without outlines.
struct FontEntry {
    key: (u64, u32),
    font: Option<(Font, bool)>,
    serial: u64,
}

struct ScalerEntry {
    font: (u64, u32),
    /// The index of the font's entry in `HintingCache::fonts` when the scaler
    /// was made; checked against `font` before use, since an evicted entry
    /// is replaced in place.
    font_slot: usize,
    size: u32,
    coords: Vec<NormalizedCoord>,
    scaler: ScalerFont,
    serial: u64,
}

/// Least-recently-used caches of opened fonts and of scalers.
#[derive(Default)]
struct HintingCache {
    fonts: Vec<FontEntry>,
    scalers: Vec<ScalerEntry>,
    serial: u64,
}

/// The index of the least recently used entry, by `serial`.
fn oldest<T>(entries: &[T], serial: impl Fn(&T) -> u64) -> Option<usize> {
    entries
        .iter()
        .enumerate()
        .min_by_key(|(_, entry)| serial(entry))
        .map(|(index, _)| index)
}

impl HintingCache {
    /// The slot of the opened font for `key`, opening it from `data` on a
    /// miss. Parley's font data is shared, not copied. Data that does not
    /// open, or opens without outlines, is `None`; outline-less data is
    /// remembered so it is not parsed again.
    fn font(&mut self, key: (u64, u32), data: &Blob<u8>) -> Option<usize> {
        self.serial += 1;
        if let Some(slot) = self.fonts.iter().position(|entry| entry.key == key) {
            self.fonts[slot].serial = self.serial;
            return self.fonts[slot].font.is_some().then_some(slot);
        }
        // A scaler that outlived its font's entry still holds the opened
        // font; reopening the data would duplicate its tables.
        let kept = self
            .scalers
            .iter()
            .find(|entry| entry.font == key)
            .map(|entry| entry.scaler.font().default_instance());
        let font = match kept {
            Some(font) => font,
            None => {
                let (shared, _) = data.clone().into_raw_parts();
                Font::new(shared, key.1)?
            }
        };
        let source = font.outline_glyphs().source();
        let font = source.map(|source| {
            let autohint = uses_autohinter(&font, source);
            (font, autohint)
        });
        let opened = font.is_some();
        let entry = FontEntry {
            key,
            font,
            serial: self.serial,
        };
        let slot = if self.fonts.len() < MAX_CACHED_FONTS {
            self.fonts.push(entry);
            self.fonts.len() - 1
        } else {
            let victim = oldest(&self.fonts, |entry| entry.serial)?;
            self.fonts[victim] = entry;
            victim
        };
        for scaler in self.scalers.iter_mut().filter(|scaler| scaler.font == key) {
            scaler.font_slot = slot;
        }
        opened.then_some(slot)
    }

    /// The scaler for `font` at `size` and `coords`, created or reconfigured
    /// on a miss. A font whose hinting setup fails gets an unhinted scaler.
    fn scaler(
        &mut self,
        key: (u64, u32),
        data: &Blob<u8>,
        size: f32,
        coords: &[NormalizedCoord],
    ) -> Option<&ScalerFont> {
        let size_bits = size.to_bits();
        let hit = self.scalers.iter().position(|entry| {
            entry.font == key && entry.size == size_bits && entry.coords.as_slice() == coords
        });
        if let Some(index) = hit {
            self.serial += 1;
            let entry = &mut self.scalers[index];
            entry.serial = self.serial;
            // A font in use stays opened as long as its scalers are used.
            if let Some(font) = self
                .fonts
                .get_mut(entry.font_slot)
                .filter(|font| font.key == key)
            {
                font.serial = self.serial;
            }
            return Some(&self.scalers[index].scaler);
        }
        let font_slot = self.font(key, data)?;
        let (base, autohint) = self.fonts[font_slot].font.clone()?;
        // A location already in use keeps its variation data for every size.
        let varied = (!coords.is_empty())
            .then(|| {
                self.scalers
                    .iter()
                    .find(|entry| entry.font == key && entry.coords.as_slice() == coords)
                    .map(|entry| entry.scaler.font().clone())
            })
            .flatten();
        let font = match varied {
            Some(font) => font,
            None if coords.is_empty() => base,
            None => base
                .instance_builder()
                .normalized_coords(coords.iter().copied())
                .build(),
        };
        let options = hint_options(autohint);
        self.serial += 1;
        let index = if self.scalers.len() < MAX_CACHED_SCALERS {
            self.scalers.push(ScalerEntry {
                font: key,
                font_slot,
                size: size_bits,
                coords: coords.to_vec(),
                scaler: ScalerFont::hinted(font.clone(), size, options),
                serial: self.serial,
            });
            self.scalers.len() - 1
        } else {
            let victim = oldest(&self.scalers, |entry| entry.serial)?;
            let entry = &mut self.scalers[victim];
            entry.scaler.reconfigure(font.clone(), size, options);
            entry.font = key;
            entry.font_slot = font_slot;
            entry.size = size_bits;
            entry.coords.clear();
            entry.coords.extend_from_slice(coords);
            entry.serial = self.serial;
            victim
        };
        let entry = &mut self.scalers[index];
        if entry.scaler.hinting_error().is_some() {
            // Setup failed, so every hinted draw would fail too.
            entry.scaler = ScalerFont::force_unhinted(font, Some(size));
        }
        Some(&self.scalers[index].scaler)
    }
}

/// Converts a clockwise skew angle in degrees into `tan(angle)` for baseline
/// x-shear (`x' = x + y * tan(angle)` in y-up outline coordinates).
pub(super) fn skew_tan(skew_degrees: f32) -> f32 {
    if !skew_degrees.is_finite() || skew_degrees == 0.0 || skew_degrees.abs() >= 89.0 {
        0.0
    } else {
        skew_degrees.to_radians().tan()
    }
}

/// Reusable pen translating `skrifa` outline callbacks into `zeno` commands,
/// applying an optional baseline x-shear for synthetic oblique runs.
#[derive(Default)]
struct ZenoPen {
    commands: Vec<Command>,
    skew_tan: f32,
}

impl ZenoPen {
    #[inline]
    fn point(&self, x: f32, y: f32) -> Vector {
        if self.skew_tan == 0.0 {
            Vector::new(x, y)
        } else {
            Vector::new(x + y * self.skew_tan, y)
        }
    }
}

impl PathSink for ZenoPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::MoveTo(self.point(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::LineTo(self.point(x, y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.commands
            .push(Command::QuadTo(self.point(cx0, cy0), self.point(x, y)));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.commands.push(Command::CurveTo(
            self.point(cx0, cy0),
            self.point(cx1, cy1),
            self.point(x, y),
        ));
    }
    fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

/// Reusable hinting cache and outline/mask scratch buffers owned by one
/// `TextService`.
pub(super) struct GlyphRasterizer {
    hinters: HintingCache,
    pen: ZenoPen,
    scratch: Scratch,
    coords: Vec<NormalizedCoord>,
}

impl Default for GlyphRasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl GlyphRasterizer {
    pub(super) fn new() -> Self {
        Self {
            hinters: HintingCache::default(),
            pen: ZenoPen::default(),
            scratch: Scratch::new(),
            coords: Vec::new(),
        }
    }

    /// Prepares one font run for repeated glyph placement or rasterization.
    ///
    /// `data` and `index` are Parley's font data and collection index; the
    /// data's id identifies the font in the caches. `normalized_coords` is
    /// the run's variation location, and `skew_degrees` is the clockwise
    /// synthetic oblique angle in degrees (`0.0` for upright or true italic).
    /// Returns `None` for a font without outlines.
    pub(super) fn run<'a>(
        &'a mut self,
        data: &Blob<u8>,
        index: u32,
        size: f32,
        normalized_coords: &[i16],
        skew_degrees: f32,
    ) -> Option<RunRasterizer<'a>> {
        self.coords.clear();
        self.coords.extend(
            normalized_coords
                .iter()
                .copied()
                .map(NormalizedCoord::from_bits),
        );
        let scaler = self
            .hinters
            .scaler((data.id(), index), data, size, &self.coords)?;
        self.pen.skew_tan = skew_tan(skew_degrees);
        Some(RunRasterizer {
            scaler,
            pen: &mut self.pen,
            scratch: &mut self.scratch,
        })
    }

    /// Returns `true` when `glyph_id` in `(data, index)` produces no drawable
    /// outline commands in this rasterizer (including fonts without outlines or
    /// glyphs whose `glyf`/`CFF` contour list is empty).
    pub(super) fn is_glyph_outline_empty(
        &mut self,
        data: &Blob<u8>,
        index: u32,
        size: f32,
        normalized_coords: &[i16],
        skew_degrees: f32,
        glyph_id: u16,
    ) -> bool {
        let Some(mut run) = self.run(data, index, size, normalized_coords, skew_degrees) else {
            return true;
        };
        !run.extract_outline(glyph_id) || run.pen.commands.is_empty()
    }
}

/// Per-run rasterizer holding the resolved scaler and scratch memory.
pub(super) struct RunRasterizer<'a> {
    scaler: &'a ScalerFont,
    pen: &'a mut ZenoPen,
    scratch: &'a mut Scratch,
}

impl RunRasterizer<'_> {
    fn extract_outline(&mut self, glyph_id: u16) -> bool {
        self.pen.commands.clear();
        let glyph = GlyphId::from(glyph_id);
        let Some(outline) = self.scaler.outline(glyph) else {
            return false;
        };
        if outline.draw(DrawMemory::Scratch, self.pen).is_ok() {
            return true;
        }
        if !self.scaler.is_hinted() {
            return false;
        }
        // If hinting fails for one glyph (for example malformed bytecode or a
        // broken instruction), fall back to the unhinted outline rather than
        // dropping the glyph.
        self.pen.commands.clear();
        let unhinted = ScalerFont::force_unhinted(self.scaler.font().clone(), self.scaler.ppem());
        unhinted
            .outline(glyph)
            .is_some_and(|outline| outline.draw(DrawMemory::Scratch, self.pen).is_ok())
    }

    /// Computes exact raster placement from hinted outline bounds without
    /// rendering pixels (matching [`Self::render`]).
    pub(super) fn placement(&mut self, glyph_id: u16, offset: Vector) -> Option<GlyphRaster> {
        if !self.extract_outline(glyph_id) {
            return None;
        }
        let bounds = self
            .scratch
            .bounds(&self.pen.commands, Style::default(), None);
        let min = (bounds.min + offset).floor();
        let max = (bounds.max + offset).ceil();
        Some(GlyphRaster {
            placement: Placement {
                left: min.x as i32,
                top: (min.y.floor() + (max.y - min.y)) as i32,
                width: (max.x - min.x) as u32,
                height: (max.y - min.y) as u32,
            },
            data: Vec::new(),
        })
    }

    /// Rasterizes one hinted glyph into an 8-bit alpha coverage mask at
    /// subpixel `offset`.
    pub(super) fn render(&mut self, glyph_id: u16, offset: Vector) -> Option<GlyphRaster> {
        if !self.extract_outline(glyph_id) {
            return None;
        }
        let mut data = Vec::new();
        let placement = Mask::with_scratch(&self.pen.commands, self.scratch)
            .format(Format::Alpha)
            .origin(Origin::BottomLeft)
            .style(Style::default())
            .offset(offset)
            .render_offset(offset)
            .inspect(|fmt, w, h| {
                data.resize(fmt.buffer_size(w, h), 0);
            })
            .render_into(&mut data[..], None);
        Some(GlyphRaster { placement, data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::MetadataProvider;

    fn bundled_body() -> (Blob<u8>, u16) {
        let bytes = pert_ui_noto::SANS;
        let font = skrifa::FontRef::from_index(bytes, 0).expect("bundled Noto Sans must parse");
        let gid = font
            .charmap()
            .map('H')
            .expect("bundled Noto Sans must map 'H'")
            .to_u32() as u16;
        (Blob::new(std::sync::Arc::new(bytes)), gid)
    }

    fn render(
        rasterizer: &mut GlyphRasterizer,
        data: &Blob<u8>,
        size: f32,
        coords: &[i16],
        gid: u16,
    ) -> GlyphRaster {
        rasterizer
            .run(data, 0, size, coords, 0.0)
            .and_then(|mut run| run.render(gid, Vector::ZERO))
            .expect("glyph must rasterize")
    }

    #[test]
    fn hinting_cache_opens_a_font_once_and_evicts_scalers_cleanly() {
        let mut rasterizer = GlyphRasterizer::new();
        let (data, gid) = bundled_body();
        // Cycle through more distinct sizes than MAX_CACHED_SCALERS to force
        // LRU eviction and reconfiguration.
        for step in 0..(MAX_CACHED_SCALERS + 6) {
            let glyph = render(&mut rasterizer, &data, 10.0 + step as f32, &[], gid);
            assert!(glyph.placement.width > 0 && glyph.placement.height > 0);
        }
        // The font is opened once for every size, keeping the autohinter's
        // per-font data, and the scalers stay bounded.
        assert_eq!(rasterizer.hinters.fonts.len(), 1);
        assert!(matches!(rasterizer.hinters.fonts[0].font, Some((_, true))));
        assert_eq!(rasterizer.hinters.scalers.len(), MAX_CACHED_SCALERS);
        // A reconfigured scaler draws as a new one does.
        let size = 10.0 + MAX_CACHED_SCALERS as f32 + 5.0;
        let reused = render(&mut rasterizer, &data, size, &[], gid);
        let fresh = render(&mut GlyphRasterizer::new(), &data, size, &[], gid);
        assert_eq!(reused.data, fresh.data);
    }

    #[test]
    fn a_used_scaler_keeps_its_font_opened() {
        let mut rasterizer = GlyphRasterizer::new();
        let (data, gid) = bundled_body();
        render(&mut rasterizer, &data, 14.0, &[], gid);
        // Fill the font cache with other data while the scaler stays in use.
        let others: Vec<_> = (0..MAX_CACHED_FONTS)
            .map(|_| Blob::new(std::sync::Arc::new(pert_ui_noto::SANS_MONO)))
            .collect();
        for other in &others {
            render(&mut rasterizer, &data, 14.0, &[], gid);
            render(&mut rasterizer, other, 14.0, &[], gid);
        }
        assert!(
            rasterizer
                .hinters
                .fonts
                .iter()
                .any(|entry| entry.key == (data.id(), 0)),
            "the font of a scaler in use must not be evicted"
        );
    }

    #[test]
    fn a_font_evicted_under_a_live_scaler_is_not_opened_twice() {
        let mut rasterizer = GlyphRasterizer::new();
        let (data, gid) = bundled_body();
        render(&mut rasterizer, &data, 14.0, &[], gid);
        // Outline-less data fills the font cache without taking scalers, so
        // the font's entry goes while its scaler stays.
        let empty: &'static [u8] = &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for _ in 0..MAX_CACHED_FONTS {
            let other = Blob::new(std::sync::Arc::new(empty));
            assert!(rasterizer.run(&other, 0, 14.0, &[], 0.0).is_none());
        }
        let key = (data.id(), 0);
        assert!(
            rasterizer
                .hinters
                .fonts
                .iter()
                .all(|entry| entry.key != key)
        );
        render(&mut rasterizer, &data, 18.0, &[], gid);
        let slot = rasterizer
            .hinters
            .fonts
            .iter()
            .position(|entry| entry.key == key)
            .expect("the font is cached again");
        let Some((reopened, _)) = &rasterizer.hinters.fonts[slot].font else {
            panic!("the font has outlines");
        };
        // Both scalers point at the new entry and share its opened font,
        // whose metrics live with the shared tables.
        for scaler in &rasterizer.hinters.scalers {
            assert_eq!(scaler.font_slot, slot);
            assert!(std::ptr::eq(
                scaler.scaler.font().metrics(),
                reopened.metrics()
            ));
        }
    }

    #[test]
    fn sizes_at_one_variation_location_share_its_font_instance() {
        let mut rasterizer = GlyphRasterizer::new();
        let (data, gid) = bundled_body();
        let bold = [8192_i16];
        let default = render(&mut rasterizer, &data, 14.0, &[], gid);
        let varied = render(&mut rasterizer, &data, 14.0, &bold, gid);
        assert_ne!(
            default.data, varied.data,
            "the location must change the glyph"
        );
        render(&mut rasterizer, &data, 18.0, &bold, gid);
        let [_, first, second] = &rasterizer.hinters.scalers[..] else {
            panic!("three scalers expected");
        };
        // A location's metrics live with its instance, so equal addresses
        // mean one shared instance.
        assert!(std::ptr::eq(
            first.scaler.font().metrics(),
            second.scaler.font().metrics()
        ));
        // The shared instance draws as a separately built one does.
        let fresh = render(&mut GlyphRasterizer::new(), &data, 18.0, &bold, gid);
        assert_eq!(
            render(&mut rasterizer, &data, 18.0, &bold, gid).data,
            fresh.data
        );
    }

    #[test]
    fn postscript_outlines_take_the_fallback_hinting() {
        let bytes = crate::text::fonts::MATERIAL_ICONS;
        let (shared, _) = Blob::new(std::sync::Arc::new(bytes)).into_raw_parts();
        let font = Font::new(shared, 0).expect("bundled icons must open");
        let source = font.outline_glyphs().source().expect("icons have outlines");
        assert!(matches!(source, OutlineSource::Cff | OutlineSource::Cff2));
        assert!(!uses_autohinter(&font, source));
    }

    #[test]
    fn data_without_outlines_is_remembered_and_takes_no_scaler() {
        // An SFNT header with no tables: it opens, but has no outlines.
        let empty: &'static [u8] = &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let data = Blob::new(std::sync::Arc::new(empty));
        let mut rasterizer = GlyphRasterizer::new();
        for _ in 0..2 {
            assert!(rasterizer.run(&data, 0, 14.0, &[], 0.0).is_none());
        }
        assert_eq!(rasterizer.hinters.fonts.len(), 1);
        assert!(rasterizer.hinters.fonts[0].font.is_none());
        assert!(rasterizer.hinters.scalers.is_empty());
    }

    #[test]
    fn extract_outline_draws_with_an_unhinted_scaler() {
        let (data, gid) = bundled_body();
        let (shared, _) = data.into_raw_parts();
        let font = Font::new(shared, 0).expect("bundled Noto Sans must open");
        let scaler = ScalerFont::force_unhinted(font, Some(14.0));
        let mut pen = ZenoPen::default();
        let mut scratch = Scratch::new();
        let mut run = RunRasterizer {
            scaler: &scaler,
            pen: &mut pen,
            scratch: &mut scratch,
        };
        let glyph = run
            .render(gid, Vector::ZERO)
            .expect("unhinted outline must render");
        assert!(glyph.placement.width > 0 && glyph.placement.height > 0);
    }

    #[test]
    fn synthetic_skew_placement_matches_render_and_slants_clockwise() {
        let mut rasterizer = GlyphRasterizer::new();
        let (noto, gid_h) = bundled_body();
        let icons = Blob::new(std::sync::Arc::new(crate::text::fonts::MATERIAL_ICONS));
        let icon_font = skrifa::FontRef::from_index(crate::text::fonts::MATERIAL_ICONS, 0).unwrap();
        let icon_gid = icon_font
            .charmap()
            .map('\u{e5ca}') // check icon
            .unwrap()
            .to_u32() as u16;

        // Check TrueType (default + variable bold) and CFF across subpixel offsets.
        for (data, coords, gid) in [
            (&noto, &[][..], gid_h),
            (&noto, &[8192_i16][..], gid_h),
            (&icons, &[][..], icon_gid),
        ] {
            for offset in [
                Vector::ZERO,
                Vector::new(0.25, 0.0),
                Vector::new(0.5, -0.25),
            ] {
                let placed = rasterizer
                    .run(data, 0, 24.0, coords, 14.0)
                    .unwrap()
                    .placement(gid, offset)
                    .unwrap();
                let rendered = rasterizer
                    .run(data, 0, 24.0, coords, 14.0)
                    .unwrap()
                    .render(gid, offset)
                    .unwrap();
                assert_eq!(
                    (
                        placed.placement.left,
                        placed.placement.top,
                        placed.placement.width,
                        placed.placement.height,
                    ),
                    (
                        rendered.placement.left,
                        rendered.placement.top,
                        rendered.placement.width,
                        rendered.placement.height,
                    ),
                );
                assert_eq!(
                    rendered.data.len(),
                    (rendered.placement.width * rendered.placement.height) as usize
                );
            }
        }

        // Verify clockwise lean: top rows of sheared 'H' shift strictly right
        // compared to its bottom rows (and further right than upright 'H').
        let upright = rasterizer
            .run(&noto, 0, 32.0, &[], 0.0)
            .unwrap()
            .render(gid_h, Vector::ZERO)
            .unwrap();
        let skewed = rasterizer
            .run(&noto, 0, 32.0, &[], 14.0)
            .unwrap()
            .render(gid_h, Vector::ZERO)
            .unwrap();
        assert!(
            skewed.placement.width > upright.placement.width,
            "14° sheared 'H' must be wider than upright"
        );
        let row_center = |glyph: &GlyphRaster, row: usize| -> f64 {
            let w = glyph.placement.width as usize;
            let slice = &glyph.data[row * w..(row + 1) * w];
            let (mut sum_x, mut sum_w) = (0.0, 0.0);
            for (x, &a) in slice.iter().enumerate() {
                sum_x += (f64::from(glyph.placement.left) + x as f64) * f64::from(a);
                sum_w += f64::from(a);
            }
            assert!(sum_w > 0.0);
            sum_x / sum_w
        };
        let top_x = row_center(&skewed, 1);
        let bottom_x = row_center(&skewed, skewed.placement.height as usize - 2);
        assert!(
            top_x > bottom_x + 2.0,
            "clockwise italic must lean top right of bottom: top={top_x}, bottom={bottom_x}"
        );
    }
}
