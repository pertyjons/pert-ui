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

use super::tabs::TextBrush;
use parley::fontique::Blob;
use skrifa::{
    DrawMemory, Font, GlyphId, HintOptions, OutlineSource, PathSink, RasterTarget, ScalerFont,
    instance::NormalizedCoord, raw::TableProvider,
};
use std::sync::Arc;
use swash::zeno::{Command, Format, Mask, Origin, Placement, Scratch, Style, Vector};

/// The number of scalers kept for reuse. A scaler holds the hinting state of
/// one font at one size and variation location; an evicted one is
/// reconfigured, which reuses its memory when the hinting engine stays the
/// same.
const MAX_CACHED_SCALERS: usize = 32;

/// The number of opened fonts kept. A font keeps its parsed tables and the
/// autohinter's per-font data, shared by all of its scalers.
const MAX_CACHED_FONTS: usize = 64;

/// What tells one font instance's glyphs from another's.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct InstanceKey {
    /// The identity of the font data and the face's index in it.
    pub(super) font: (u64, u32),
    /// The bits of the size in physical pixels per em.
    pub(super) size: u32,
    /// The normalized variation coordinates.
    pub(super) coordinates: Arc<[i16]>,
    /// The bits of the synthesized slant in degrees: zero for upright.
    pub(super) skew: u32,
}

/// One face at a size, variation and slant.
pub(super) struct FontInstance<'a> {
    data: &'a Blob<u8>,
    pub(super) key: InstanceKey,
}
impl<'a> FontInstance<'a> {
    pub(super) fn new(
        data: &'a Blob<u8>,
        index: u32,
        size: f32,
        coordinates: &[i16],
        skew_degrees: f32,
    ) -> Self {
        let slanted = skew_degrees.is_finite() && skew_degrees != 0.0;
        Self {
            data,
            key: InstanceKey {
                font: (data.id(), index),
                size: size.to_bits(),
                coordinates: coordinates.into(),
                skew: if slanted { skew_degrees.to_bits() } else { 0 },
            },
        }
    }
    /// The instance that shaped `run`.
    pub(super) fn of(run: &'a parley::Run<'_, TextBrush>) -> Self {
        let font = run.font();
        let coordinates: Vec<_> = run
            .normalized_coords()
            .iter()
            .map(|coordinate| coordinate.to_bits())
            .collect();
        let skew = run.synthesis().skew().unwrap_or_default();
        Self::new(&font.data, font.index, run.font_size(), &coordinates, skew)
    }
}

/// One rasterized (or bounds-only) glyph coverage bitmap.
#[derive(Clone, Debug)]
pub(super) struct GlyphRaster {
    pub(super) placement: Placement,
    pub(super) data: Vec<u8>,
}

impl GlyphRaster {
    /// The pixels the glyph covers, rendered or not.
    pub(super) fn pixels(&self) -> u64 {
        u64::from(self.placement.width) * u64::from(self.placement.height)
    }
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
fn skew_tan(skew_degrees: f32) -> f32 {
    if skew_degrees.abs() >= 89.0 {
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
        Vector::new(x + y * self.skew_tan, y)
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
#[derive(Default)]
pub(super) struct GlyphRasterizer {
    hinters: HintingCache,
    pen: ZenoPen,
    scratch: Scratch,
    coords: Vec<NormalizedCoord>,
}

impl GlyphRasterizer {
    /// Prepares a font instance for repeated glyph placement or rasterization,
    /// or returns `None` for a font without outlines.
    pub(super) fn run(&mut self, instance: &FontInstance<'_>) -> Option<RunRasterizer<'_>> {
        let key = &instance.key;
        self.coords.clear();
        self.coords.extend(
            key.coordinates
                .iter()
                .copied()
                .map(NormalizedCoord::from_bits),
        );
        let scaler = self.hinters.scaler(
            key.font,
            instance.data,
            f32::from_bits(key.size),
            &self.coords,
        )?;
        self.pen.skew_tan = skew_tan(f32::from_bits(key.skew));
        Some(RunRasterizer {
            scaler,
            pen: &mut self.pen,
            scratch: &mut self.scratch,
        })
    }

    /// Whether `glyph_id` draws no outline commands (including fonts without
    /// outlines or glyphs whose `glyf`/`CFF` contour list is empty).
    pub(super) fn is_glyph_outline_empty(
        &mut self,
        instance: &FontInstance<'_>,
        glyph_id: u16,
    ) -> bool {
        self.run(instance)
            .is_none_or(|mut run| !run.extract_outline(glyph_id) || run.pen.commands.is_empty())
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
mod tests;
