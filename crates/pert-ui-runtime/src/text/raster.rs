//! Glyph outline hinting and alpha rasterization via `skrifa` and `zeno`.
//!
//! `swash::scale::ScaleContext` delegates hinting to `skrifa` with
//! `Engine::AutoFallback` and horizontal LCD smooth mode. Unhinted TrueType
//! fonts that carry a minimal `prep` table (such as Google Fonts variable
//! Noto Sans / Noto Sans Mono, which have no `fpgm`, no `cvt ` and zero glyph
//! bytecode) trigger `prefer_interpreter() == true` in `skrifa`, bypassing its
//! autohinter completely.
//!
//! This module drives `skrifa` directly:
//! - TrueType (`glyf`) fonts without `fpgm` or `cvt ` use `Engine::Auto` so
//!   their horizontal stems snap cleanly to the physical pixel grid.
//! - Bytecode-hinted TrueType and CFF/CFF2 fonts use `Engine::AutoFallback`.
//! - Every hinted outline uses `Target::Smooth { mode: SmoothMode::Normal,
//!   symmetric_rendering: false, preserve_linear_metrics: true }`: horizontal
//!   stems snap vertically for grayscale rendering while Parley's linear
//!   horizontal glyph advances remain unchanged.

use skrifa::{
    FontRef, GlyphId, MetadataProvider, Tag,
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{
        DrawSettings, Engine, GlyphStyles, HintingInstance, HintingOptions, OutlineGlyphCollection,
        OutlineGlyphFormat, OutlinePen, SmoothMode, Target,
    },
    raw::TableProvider,
};
use swash::zeno::{Command, Format, Mask, Origin, Placement, Scratch, Style, Vector};

/// Per-bucket LRU cache of hinting instances (same design as `swash`'s internal
/// cache, split by outline format and hinting engine so instance memory is
/// reused cleanly).
const MAX_CACHED_HINTERS: usize = 16;

/// Bounded per-font LRU cache of autohinter `GlyphStyles` (shared via `Arc`
/// across sizes and variation coordinates of the same font).
const MAX_CACHED_STYLES: usize = 64;

/// Smooth grayscale hinting target that snaps horizontal stems vertically while
/// preserving linear horizontal advance metrics for layout/caret consistency.
const SMOOTH_GRAYSCALE: Target = Target::Smooth {
    mode: SmoothMode::Normal,
    symmetric_rendering: false,
    preserve_linear_metrics: true,
};

/// One rasterized (or bounds-only) glyph coverage bitmap.
#[derive(Clone, Debug)]
pub(super) struct GlyphRaster {
    pub(super) placement: Placement,
    pub(super) data: Vec<u8>,
}

/// Whether `font` is an unhinted TrueType font lacking both `fpgm` and `cvt `
/// (which has no real stem-snapping bytecode, even if it carries a stub `prep`
/// table for dropout control) and should therefore use `skrifa`'s autohinter.
fn uses_autohinter(font: &FontRef<'_>, outlines: &OutlineGlyphCollection<'_>) -> bool {
    outlines.format() == Some(OutlineGlyphFormat::Glyf)
        && font.data_for_tag(Tag::new(b"fpgm")).is_none()
        && font.data_for_tag(Tag::new(b"cvt ")).is_none()
}

struct StyleEntry {
    font: (u64, u32),
    styles: GlyphStyles,
    serial: u64,
}

struct HintingEntry {
    font: (u64, u32),
    size: u32,
    coords: Vec<NormalizedCoord>,
    instance: Option<HintingInstance>,
    serial: u64,
}

#[derive(Default)]
struct HintingCache {
    styles: Vec<StyleEntry>,
    glyf_interp: Vec<HintingEntry>,
    glyf_auto: Vec<HintingEntry>,
    cff: Vec<HintingEntry>,
    other: Vec<HintingEntry>,
    serial: u64,
}

impl HintingCache {
    fn glyph_styles(
        &mut self,
        font_id: (u64, u32),
        outlines: &OutlineGlyphCollection<'_>,
    ) -> GlyphStyles {
        if let Some(index) = self.styles.iter().position(|entry| entry.font == font_id) {
            self.serial += 1;
            self.styles[index].serial = self.serial;
            return self.styles[index].styles.clone();
        }
        let styles = GlyphStyles::new(outlines);
        self.serial += 1;
        if self.styles.len() < MAX_CACHED_STYLES {
            self.styles.push(StyleEntry {
                font: font_id,
                styles: styles.clone(),
                serial: self.serial,
            });
        } else if let Some(victim) = self
            .styles
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| entry.serial)
            .map(|(index, _)| index)
        {
            self.styles[victim] = StyleEntry {
                font: font_id,
                styles: styles.clone(),
                serial: self.serial,
            };
        }
        styles
    }

    fn get(
        &mut self,
        font_id: (u64, u32),
        font: &FontRef<'_>,
        outlines: &OutlineGlyphCollection<'_>,
        size: f32,
        coords: &[NormalizedCoord],
    ) -> Option<&HintingInstance> {
        let format = outlines.format()?;
        let auto = uses_autohinter(font, outlines);
        let size_bits = size.to_bits();
        let hit = {
            let entries = match (format, auto) {
                (OutlineGlyphFormat::Glyf, true) => &self.glyf_auto,
                (OutlineGlyphFormat::Glyf, false) => &self.glyf_interp,
                (OutlineGlyphFormat::Cff | OutlineGlyphFormat::Cff2, _) => &self.cff,
                _ => &self.other,
            };
            entries.iter().position(|entry| {
                entry.font == font_id
                    && entry.size == size_bits
                    && entry.coords.as_slice() == coords
            })
        };
        let index = if let Some(index) = hit {
            self.serial += 1;
            let entries = match (format, auto) {
                (OutlineGlyphFormat::Glyf, true) => &mut self.glyf_auto,
                (OutlineGlyphFormat::Glyf, false) => &mut self.glyf_interp,
                (OutlineGlyphFormat::Cff | OutlineGlyphFormat::Cff2, _) => &mut self.cff,
                _ => &mut self.other,
            };
            entries[index].serial = self.serial;
            index
        } else {
            let engine = if auto {
                Engine::Auto(Some(self.glyph_styles(font_id, outlines)))
            } else {
                Engine::AutoFallback
            };
            let options = HintingOptions {
                engine,
                target: SMOOTH_GRAYSCALE,
            };
            let skrifa_size = Size::new(size);
            let location = LocationRef::new(coords);
            let entries = match (format, auto) {
                (OutlineGlyphFormat::Glyf, true) => &mut self.glyf_auto,
                (OutlineGlyphFormat::Glyf, false) => &mut self.glyf_interp,
                (OutlineGlyphFormat::Cff | OutlineGlyphFormat::Cff2, _) => &mut self.cff,
                _ => &mut self.other,
            };
            if entries.len() < MAX_CACHED_HINTERS {
                let instance = HintingInstance::new(outlines, skrifa_size, location, options).ok();
                self.serial += 1;
                entries.push(HintingEntry {
                    font: font_id,
                    size: size_bits,
                    coords: coords.to_vec(),
                    instance,
                    serial: self.serial,
                });
                entries.len() - 1
            } else {
                let victim = entries
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, entry)| entry.serial)
                    .map(|(index, _)| index)?;
                let entry = &mut entries[victim];
                let reconfigured = match entry.instance.as_mut() {
                    Some(instance) => instance
                        .reconfigure(outlines, skrifa_size, location, options.clone())
                        .is_ok(),
                    None => false,
                };
                if !reconfigured {
                    entry.instance =
                        HintingInstance::new(outlines, skrifa_size, location, options).ok();
                }
                self.serial += 1;
                entry.font = font_id;
                entry.size = size_bits;
                entry.coords.clear();
                entry.coords.extend_from_slice(coords);
                entry.serial = self.serial;
                victim
            }
        };
        let entries = match (format, auto) {
            (OutlineGlyphFormat::Glyf, true) => &self.glyf_auto,
            (OutlineGlyphFormat::Glyf, false) => &self.glyf_interp,
            (OutlineGlyphFormat::Cff | OutlineGlyphFormat::Cff2, _) => &self.cff,
            _ => &self.other,
        };
        entries[index].instance.as_ref()
    }
}

/// Reusable pen translating `skrifa` outline callbacks into `zeno` commands.
#[derive(Default)]
struct ZenoPen {
    commands: Vec<Command>,
}

impl OutlinePen for ZenoPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::MoveTo(Vector::new(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::LineTo(Vector::new(x, y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.commands
            .push(Command::QuadTo(Vector::new(cx0, cy0), Vector::new(x, y)));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.commands.push(Command::CurveTo(
            Vector::new(cx0, cy0),
            Vector::new(cx1, cy1),
            Vector::new(x, y),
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
    pub(super) fn run<'a>(
        &'a mut self,
        font_id: (u64, u32),
        data: &'a [u8],
        index: u32,
        size: f32,
        normalized_coords: &[i16],
    ) -> Option<RunRasterizer<'a>> {
        let font = FontRef::from_index(data, index).ok()?;
        let outlines = font.outline_glyphs();
        outlines.format()?;
        self.coords.clear();
        self.coords.extend(
            normalized_coords
                .iter()
                .copied()
                .map(NormalizedCoord::from_bits),
        );
        let hinting = self
            .hinters
            .get(font_id, &font, &outlines, size, &self.coords);
        Some(RunRasterizer {
            outlines,
            hinting,
            size: Size::new(size),
            coords: &self.coords,
            pen: &mut self.pen,
            scratch: &mut self.scratch,
        })
    }
}

/// Per-run rasterizer holding the resolved hinting instance and scratch memory.
pub(super) struct RunRasterizer<'a> {
    outlines: OutlineGlyphCollection<'a>,
    hinting: Option<&'a HintingInstance>,
    size: Size,
    coords: &'a [NormalizedCoord],
    pen: &'a mut ZenoPen,
    scratch: &'a mut Scratch,
}

impl RunRasterizer<'_> {
    fn extract_outline(&mut self, glyph_id: u16) -> bool {
        self.pen.commands.clear();
        let Some(glyph) = self.outlines.get(GlyphId::from(glyph_id)) else {
            return false;
        };
        let location = LocationRef::new(self.coords);
        if let Some(instance) = self.hinting {
            if glyph
                .draw(DrawSettings::hinted(instance, false), self.pen)
                .is_ok()
            {
                return true;
            }
            // If hinting fails for one glyph (for example malformed bytecode
            // or a broken instruction), fall back to the unhinted outline
            // rather than dropping the glyph.
            self.pen.commands.clear();
        }
        glyph
            .draw(DrawSettings::unhinted(self.size, location), self.pen)
            .is_ok()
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

    #[test]
    fn hinting_cache_reuses_glyph_styles_and_evicts_cleanly() {
        let mut rasterizer = GlyphRasterizer::new();
        let data = crate::text::fonts::BundledFont::Body.bytes();
        let font = FontRef::from_index(data, 0).expect("bundled Noto Sans must parse");
        let gid = font
            .charmap()
            .map('H')
            .expect("bundled Noto Sans must map 'H'")
            .to_u32() as u16;
        // Cycle through more distinct sizes than MAX_CACHED_HINTERS to force
        // LRU eviction and reconfigure on the autohinted bucket.
        for step in 0..(MAX_CACHED_HINTERS + 6) {
            let size = 10.0 + step as f32;
            let mut run = rasterizer
                .run((1, 0), data, 0, size, &[])
                .expect("run must build");
            let glyph = run.render(gid, Vector::ZERO).expect("glyph must rasterize");
            assert!(glyph.placement.width > 0 && glyph.placement.height > 0);
        }
        // Only one GlyphStyles entry should have been computed for font (1, 0)
        // across all sizes, and the hinter bucket must stay bounded.
        assert_eq!(rasterizer.hinters.styles.len(), 1);
        assert_eq!(rasterizer.hinters.glyf_auto.len(), MAX_CACHED_HINTERS);
    }

    #[test]
    fn extract_outline_falls_back_when_hinting_is_absent() {
        let data = crate::text::fonts::BundledFont::Body.bytes();
        let font = FontRef::from_index(data, 0).expect("bundled Noto Sans must parse");
        let gid = font
            .charmap()
            .map('H')
            .expect("bundled Noto Sans must map 'H'")
            .to_u32() as u16;
        let mut pen = ZenoPen::default();
        let mut scratch = Scratch::new();
        let mut run = RunRasterizer {
            outlines: font.outline_glyphs(),
            hinting: None,
            size: Size::new(14.0),
            coords: &[],
            pen: &mut pen,
            scratch: &mut scratch,
        };
        let glyph = run
            .render(gid, Vector::ZERO)
            .expect("unhinted fallback must render");
        assert!(glyph.placement.width > 0 && glyph.placement.height > 0);
    }
}
