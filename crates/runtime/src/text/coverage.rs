//! Rasterizing glyphs and compositing them into coverage masks.

use super::{
    bounds::{Pixels, enclosing, raster_size, union},
    cache::{PhaseGlyphKey, PhaseLineKey, RasterRun, RasterSignature},
    decorations,
    error::{TextError, TextLimit},
    layout::TextLayout,
    raster::{FontInstance, GlyphRaster},
    resolve::Resolved,
    service::TextService,
    tabs::TextBrush,
};
use crate::MaskImage;
use std::{collections::BTreeMap, sync::Arc};
use swash::zeno::Vector;

/// The raster work of one prepared text: the glyph bitmaps it reads and the mask
/// pixels it writes are each bounded by this many bytes, the same as one mask.
pub(super) const RASTER_BYTES: usize = MaskImage::MAX_PIXELS;

/// A layout's composited coverage, rendered when first painted.
#[derive(Debug, Default)]
pub(super) struct Coverage(pub(super) std::sync::OnceLock<Arc<[MaskPart]>>);
/// Tests read prepared coverage directly; preparation renders it eagerly there.
#[cfg(test)]
impl std::ops::Deref for Coverage {
    type Target = [MaskPart];
    fn deref(&self) -> &[MaskPart] {
        self.0.get().map_or(&[], |parts| parts)
    }
}
/// How [`TextService::rasterize_glyphs`] treats each glyph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RasterPass {
    /// Placements only, from outline bounds; nothing is rendered.
    Bounds,
    /// Rendered coverage at the layout's own subpixel positions.
    Coverage,
    /// Rendered coverage at a quarter-pixel phase, through the glyph cache.
    Phase([u8; 2]),
}
#[derive(Clone, Debug)]
pub(super) struct MaskPart {
    pub(super) image: MaskImage,
    /// Where the part is in its layout's canvas, in physical pixels.
    pub(super) offset_px: [i64; 2],
    pub(super) brush: usize,
}
impl MaskPart {
    /// Where the part is in a layout prepared at `scale`, in logical pixels.
    pub(super) fn offset(&self, scale: f32) -> [f32; 2] {
        self.offset_px.map(|pixels| pixels as f32 / scale)
    }
}

/// Coverage being laid on a rectangle of pixels.
pub(super) struct Canvas {
    bounds: Pixels,
    size: [u32; 2],
    pixels: Vec<u8>,
}
impl Canvas {
    pub(super) fn new(bounds: Pixels) -> Result<Self, TextError> {
        let size = raster_size(bounds)?;
        Ok(Self {
            bounds,
            size,
            pixels: vec![0; size[0] as usize * size[1] as usize],
        })
    }
    /// Lays rows of `width` pixels over what is there, from the pixel at
    /// `[x, y]` down.
    pub(super) fn lay<'a>(
        &mut self,
        [x, y]: [i64; 2],
        rows: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<(), TextError> {
        let width = self.size[0] as usize;
        let left = (x - self.bounds[0]) as usize;
        let top = (y - self.bounds[1]) as usize;
        for (row, line) in rows.into_iter().enumerate() {
            let start = (top + row) * width + left;
            let below = self
                .pixels
                .get_mut(start..start + line.len())
                .ok_or(TextError::Geometry)?;
            for (below, &coverage) in below.iter_mut().zip(line) {
                let kept = u16::from(*below) * (255 - u16::from(coverage));
                *below = (u16::from(coverage) + (kept + 127) / 255) as u8;
            }
        }
        Ok(())
    }
    pub(super) fn into_mask(self) -> Result<MaskImage, TextError> {
        let [width, height] = self.size;
        MaskImage::new(width, height, self.pixels)
            .map_err(|_| TextError::TooLarge(TextLimit::Coverage))
    }
}

/// One coverage part holding every part of `parts`, laid over each other
/// on the pixels they share, for a shadow cast by the whole layout.
///
/// # Errors
/// `TooLarge` when the combined mask exceeds the raster limit.
pub(super) fn combine(parts: &[MaskPart]) -> Result<MaskPart, TextError> {
    let bounds = enclosing(parts.iter().map(|part| {
        let [x, y] = part.offset_px;
        let [width, height] = [part.image.width(), part.image.height()];
        [x, y, x + i64::from(width), y + i64::from(height)]
    }))
    .unwrap_or_default();
    let mut canvas = Canvas::new(bounds)?;
    for part in parts {
        let rows = part
            .image
            .pixels()
            .chunks_exact(part.image.width() as usize);
        canvas.lay(part.offset_px, rows)?;
    }
    Ok(MaskPart {
        image: canvas.into_mask()?,
        offset_px: [bounds[0], bounds[1]],
        brush: 0,
    })
}

/// Adds `pixels` to the coverage work of one text.
fn account(total: &mut u64, pixels: u64) -> Result<(), TextError> {
    *total += pixels;
    if *total > RASTER_BYTES as u64 {
        return Err(TextError::TooLarge(TextLimit::Coverage));
    }
    Ok(())
}

/// A glyph's position on the physical pixel grid.
#[derive(Clone, Copy)]
struct Pen {
    x: f32,
    y: f32,
}
impl Pen {
    /// The nearest quarter-pixel position after a move of `phase` quarters.
    fn at_phase(self, phase: [u8; 2]) -> Self {
        let snap = |at: f32, phase: u8| ((at + f32::from(phase) * 0.25) * 4.0).round() * 0.25;
        Self {
            x: snap(self.x, phase[0]),
            y: snap(self.y, phase[1]),
        }
    }
    /// The pixel the position is in.
    fn cell(self) -> [i64; 2] {
        [self.x.floor() as i64, self.y.floor() as i64]
    }
    /// The position within its pixel. An outline's offset points upward in Y,
    /// while destination coordinates point downward.
    fn offset(self) -> Vector {
        Vector::new(self.x - self.x.floor(), -(self.y - self.y.floor()))
    }
    /// The position within its pixel in whole quarters.
    fn quarters(self) -> [u8; 2] {
        [self.x, self.y].map(|at| ((at - at.floor()) * 4.0).round() as u8 % 4)
    }
}

/// Where an icon's ink goes to be centered on its neighboring text: the ink
/// center and the top and bottom of the line box, as the bits of physical
/// coordinates.
type Alignment = [u32; 3];

/// The top of ink of the given height at `alignment`, inside the existing line
/// box. Unusually large custom glyphs retain their baseline if they cannot fit.
fn centered_top(alignment: Alignment, height: u32) -> Option<i64> {
    let [center, line_top, line_bottom] = alignment.map(f32::from_bits);
    let height = height as f32;
    let min = line_top.ceil();
    let max = (line_bottom - height).floor();
    (min <= max).then(|| (center - height * 0.5).round().clamp(min, max) as i64)
}

impl TextService {
    /// Places every drawn glyph of `layout` on the physical pixel grid, aligning
    /// icons to their neighboring text, and returns the glyphs together with the
    /// canvas grown to contain them as `[left, top, right, bottom]` physical
    /// pixels.
    ///
    /// With `pass` [`RasterPass::Bounds`], glyph placements are computed from
    /// the outlines' bounds exactly as rasterizing would place them, and no
    /// coverage is rendered: this is all measurement needs. The other passes
    /// render each glyph's coverage, at the layout's own subpixel positions or
    /// at a quarter-pixel phase through the phase glyph cache.
    pub(super) fn rasterize_glyphs(
        &mut self,
        layout: &parley::Layout<TextBrush>,
        signature: &RasterSignature,
        pass: RasterPass,
    ) -> Result<(Vec<PlacedGlyph>, Pixels), TextError> {
        let [width, height] = signature.canvas;
        let mut bounds = [0, 0, width, height];
        let mut raster_pixels = 0;
        let mut glyphs = Vec::new();
        // Each icon segment owns a unique brush, including in bidi text.
        // Look up its alignment by identity instead of coupling two traversals.
        let alignments: BTreeMap<_, _> = signature
            .runs
            .iter()
            .filter_map(|run| run.alignment.map(|alignment| (run.brush, alignment)))
            .collect();
        for line in layout.lines() {
            for glyph_run in glyph_runs(&line) {
                // A literal tab has no coverage: skip it before building a scaler.
                let TextBrush::Color(brush) = glyph_run.style().brush else {
                    continue;
                };
                let alignment = alignments.get(&brush).copied();
                let font = FontInstance::of(glyph_run.run());
                let mut rasterizer = self.rasterizer.run(&font).ok_or(TextError::Font)?;
                for glyph in glyph_run.positioned_glyphs() {
                    let id = u16::try_from(glyph.id).map_err(|_| TextError::Font)?;
                    let unphased = Pen {
                        x: glyph.x,
                        y: glyph.y,
                    };
                    let mut pen = unphased;
                    let image = match pass {
                        RasterPass::Bounds => rasterizer.placement(id, pen.offset()).map(Arc::new),
                        RasterPass::Coverage => rasterizer.render(id, pen.offset()).map(Arc::new),
                        RasterPass::Phase(phase) => {
                            pen = unphased.at_phase(phase);
                            let key = PhaseGlyphKey {
                                font: font.key.clone(),
                                glyph: id,
                                phase: pen.quarters(),
                            };
                            self.phase_glyphs.get(&key).cloned().or_else(|| {
                                let image = Arc::new(rasterizer.render(id, pen.offset())?);
                                self.phase_glyphs
                                    .insert(key, image.clone(), image.data.len());
                                Some(image)
                            })
                        }
                    };
                    let Some(image) = image else {
                        continue;
                    }; // No image at all has no ink either.
                    account(&mut raster_pixels, image.pixels())?;
                    // A zero-area raster, such as a space's, has no coverage and
                    // places nothing: it neither aligns nor extends the bounds.
                    // Its cache entry above stays, so the phase path does not
                    // render it again on the next line miss.
                    if image.pixels() == 0 {
                        continue;
                    }
                    let [x, y] = pen.cell();
                    let mut glyph = PlacedGlyph {
                        x: x + i64::from(image.placement.left),
                        y: y - i64::from(image.placement.top),
                        image,
                        brush,
                    };
                    if let Some(alignment) = alignment {
                        // A phase can change the raster bounds by one pixel.
                        // Align against the unphased icon, then compensate for
                        // the new top bearing so it stays with neighboring text.
                        let reference = match pass {
                            RasterPass::Phase([_, row]) if row != 0 => {
                                rasterizer.render(id, unphased.offset())
                            }
                            _ => None,
                        };
                        if let Some(reference) = &reference {
                            account(&mut raster_pixels, reference.pixels())?;
                        }
                        let drawn = glyph.image.placement;
                        // An outline absent at zero phase keeps the ordinary
                        // bounds-based alignment of the available raster.
                        let reference = reference.map_or(drawn, |reference| reference.placement);
                        if let Some(top) = centered_top(alignment, reference.height) {
                            glyph.y = top + i64::from(reference.top) - i64::from(drawn.top);
                        }
                    }
                    bounds = union(bounds, glyph.bounds());
                    raster_size(bounds)?;
                    glyphs.push(glyph);
                }
            }
        }
        Ok((glyphs, bounds))
    }

    /// The composited coverage of `layout`, rendered on first use and then
    /// shared by every clone of it and every layout of the same signature.
    ///
    /// # Errors
    /// `Font` or `TooLarge` as preparation would have returned them, which
    /// cannot happen for a layout this service prepared.
    pub(super) fn coverage(&mut self, layout: &TextLayout) -> Result<Arc<[MaskPart]>, TextError> {
        if let Some(parts) = layout.parts.0.get() {
            return Ok(parts.clone());
        }
        let (glyphs, bounds) =
            self.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Coverage)?;
        debug_assert_eq!(
            decorations::extend_bounds(bounds, &layout.decorations),
            layout.canvas,
            "rendered placements match measured ones"
        );
        let [left, top, ..] = layout.canvas;
        let parts = composite(&glyphs, layout.canvas, [left, top])?.into();
        Ok(layout.parts.0.get_or_init(|| parts).clone())
    }

    pub(super) fn phase_parts(
        &mut self,
        layout: &TextLayout,
        phase: [u8; 2],
    ) -> Result<Arc<[MaskPart]>, TextError> {
        let [left, top, ..] = layout.canvas;
        let line_key = PhaseLineKey {
            signature: layout.signature.clone(),
            scale: layout.scale.to_bits(),
            phase,
            canvas_origin: [left, top],
        };
        if let Some(parts) = self.phase_lines.get(&line_key) {
            return Ok(parts.clone());
        }
        let (glyphs, bounds) =
            self.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Phase(phase))?;
        let parts: Arc<[MaskPart]> = composite(&glyphs, bounds, [left, top])?.into();
        let bytes = parts
            .iter()
            .map(|part| part.image.pixels().len() + size_of::<MaskPart>())
            .sum();
        self.phase_lines.insert(line_key, parts.clone(), bytes);
        Ok(parts)
    }
}

/// The glyph runs of a line in visual order, without its inline boxes.
pub(super) fn glyph_runs<'a>(
    line: &parley::Line<'a, TextBrush>,
) -> impl Iterator<Item = parley::GlyphRun<'a, TextBrush>> {
    line.items().filter_map(|item| match item {
        parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
        parley::PositionedLayoutItem::InlineBox(_) => None,
    })
}

/// One rendered glyph with its top-left corner at a physical canvas pixel.
pub(super) struct PlacedGlyph {
    pub(super) x: i64,
    pub(super) y: i64,
    pub(super) image: Arc<GlyphRaster>,
    pub(super) brush: usize,
}
impl PlacedGlyph {
    fn bounds(&self) -> Pixels {
        let placement = self.image.placement;
        [
            self.x,
            self.y,
            self.x + i64::from(placement.width),
            self.y + i64::from(placement.height),
        ]
    }
}

/// What decides a layout's coverage: its canvas and every positioned glyph, with
/// the alignment target of each icon run. Equal signatures rasterize equally.
///
/// Hidden tab runs have no coverage and are left out entirely, so a tab never
/// shares a signature with a missing character that shapes to the same glyph.
/// They still count as text when an icon looks for its nearest text run.
pub(super) fn raster_signature(
    resolved: &Resolved,
    layout: &parley::Layout<TextBrush>,
    canvas: [i64; 2],
) -> RasterSignature {
    let is_icon = |run: &parley::GlyphRun<'_, TextBrush>| match run.style().brush {
        TextBrush::Color(index) => resolved.icon_brushes[index],
        TextBrush::HiddenTab => false,
    };
    let mut signature = RasterSignature {
        canvas,
        runs: Vec::new(),
    };
    let mut line_bottom = 0.0;
    for line in layout.lines() {
        let line_top = line_bottom;
        line_bottom += line.metrics().line_height;
        let runs: Vec<_> = glyph_runs(&line).collect();
        for (index, glyph_run) in runs.iter().enumerate() {
            let TextBrush::Color(brush) = glyph_run.style().brush else {
                continue;
            };
            let alignment = is_icon(glyph_run).then(|| {
                // Use the nearest text run on this visual line, including
                // its actual fallback font and size. Keep icons inside the
                // nominal line box, without extra icon-font leading.
                let text = runs
                    .iter()
                    .enumerate()
                    .filter(|(_, other)| !is_icon(other))
                    .min_by_key(|(other, _)| index.abs_diff(*other));
                let center = text.map_or((line_top + line_bottom) * 0.5, |(_, text)| {
                    let cap = text.run().font_metrics().cap_height;
                    let cap = cap
                        .filter(|height| height.is_finite() && *height > 0.0)
                        .unwrap_or(text.run().font_size() * 0.7);
                    text.baseline() - cap * 0.5
                });
                [center, line_top, line_bottom].map(f32::to_bits)
            });
            signature.runs.push(RasterRun {
                font: FontInstance::of(glyph_run.run()).key,
                brush,
                alignment,
                glyphs: glyph_run
                    .positioned_glyphs()
                    .map(|glyph| (glyph.id, glyph.x.to_bits(), glyph.y.to_bits()))
                    .collect(),
            });
        }
    }
    signature
}

/// The logical bounds of all ink relative to the canvas's top-left corner, or
/// `None` when no glyph has ink.
pub(super) fn ink_bounds(glyphs: &[PlacedGlyph], canvas: Pixels, scale: f32) -> Option<[f32; 4]> {
    let [left, top, ..] = canvas;
    let [l, t, r, b] = enclosing(glyphs.iter().map(PlacedGlyph::bounds))?;
    Some([l - left, t - top, r - left, b - top].map(|pixels| pixels as f32 / scale))
}

/// One composited coverage mask: a run of consecutive glyphs with one brush
/// and the physical rectangle it covers.
pub(super) struct CompositeRun<'a> {
    glyphs: &'a [PlacedGlyph],
    bounds: Pixels,
}
impl CompositeRun<'_> {
    pub(super) fn pixels(&self) -> u64 {
        let [left, top, right, bottom] = self.bounds;
        (right - left).unsigned_abs() * (bottom - top).unsigned_abs()
    }
}

/// The masks [`composite`] makes of `glyphs` in `canvas`, without their
/// pixels: one per run of consecutive glyphs with one brush, bounding the
/// run. A single run keeps the whole canvas, so plain text preserves its
/// layout geometry.
///
/// # Errors
/// `TooLarge(Coverage)` when the masks together exceed the raster limit.
pub(super) fn composite_runs(
    glyphs: &[PlacedGlyph],
    canvas: Pixels,
) -> Result<Vec<CompositeRun<'_>>, TextError> {
    let mut total = 0;
    glyphs
        .chunk_by(|a, b| a.brush == b.brush)
        .map(|run| {
            let bounds = if run.len() == glyphs.len() {
                canvas
            } else {
                enclosing(run.iter().map(PlacedGlyph::bounds)).unwrap_or(canvas)
            };
            let run = CompositeRun {
                glyphs: run,
                bounds,
            };
            account(&mut total, run.pixels())?;
            Ok(run)
        })
        .collect()
}

/// Blends each run of consecutive glyphs with one brush into one coverage
/// mask, as [`composite_runs`] lays the masks out.
/// The parts are placed from the canvas pixel `origin`.
pub(super) fn composite(
    glyphs: &[PlacedGlyph],
    canvas: Pixels,
    origin: [i64; 2],
) -> Result<Vec<MaskPart>, TextError> {
    composite_runs(glyphs, canvas)?
        .into_iter()
        .map(|run| {
            let mut mask = Canvas::new(run.bounds)?;
            for glyph in run.glyphs {
                let width = glyph.image.placement.width as usize;
                mask.lay([glyph.x, glyph.y], glyph.image.data.chunks_exact(width))?;
            }
            Ok(MaskPart {
                image: mask.into_mask()?,
                offset_px: [run.bounds[0] - origin[0], run.bounds[1] - origin[1]],
                brush: run.glyphs[0].brush,
            })
        })
        .collect()
}
