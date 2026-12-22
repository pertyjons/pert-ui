//! Rasterizing glyphs and compositing them into coverage masks.

use super::{
    MAX_SIDE,
    cache::{CachedGlyph, PhaseGlyphKey, PhaseLineKey, RasterRun, RasterSignature, skew_bits},
    decorations,
    error::{TextError, TextLimit},
    layout::TextLayout,
    raster,
    service::{Resolved, TextService},
    tabs::TextBrush,
};
use crate::MaskImage;
use std::{collections::BTreeMap, sync::Arc};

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
    pub(super) offset: [f32; 2],
    pub(super) offset_px: [i64; 2],
    pub(super) brush: usize,
}

/// One coverage part holding every part of `parts`, laid over each other
/// on the pixels they share, for a shadow cast by the whole layout.
///
/// # Errors
/// `TooLarge` when the combined mask exceeds the raster limit.
pub(super) fn combine(parts: &[MaskPart], scale: f32) -> Result<MaskPart, TextError> {
    let too_large = || TextError::TooLarge(TextLimit::Coverage);
    let mut bounds = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
    for part in parts {
        let [x, y] = part.offset_px;
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x + i64::from(part.image.width())),
            bounds[3].max(y + i64::from(part.image.height())),
        ];
    }
    let width = usize::try_from(bounds[2] - bounds[0]).map_err(|_| too_large())?;
    let height = usize::try_from(bounds[3] - bounds[1]).map_err(|_| too_large())?;
    if width
        .checked_mul(height)
        .is_none_or(|n| n > MaskImage::MAX_PIXELS)
    {
        return Err(too_large());
    }
    let mut pixels = vec![0u8; width * height];
    for part in parts {
        let part_width = part.image.width() as usize;
        let left = (part.offset_px[0] - bounds[0]) as usize;
        let top = (part.offset_px[1] - bounds[1]) as usize;
        for (row, line) in part.image.pixels().chunks_exact(part_width).enumerate() {
            let start = (top + row) * width + left;
            for (dest, &coverage) in pixels[start..start + part_width].iter_mut().zip(line) {
                *dest = (u16::from(coverage)
                    + (u16::from(*dest) * (255 - u16::from(coverage)) + 127) / 255)
                    as u8;
            }
        }
    }
    Ok(MaskPart {
        image: MaskImage::new(width as u32, height as u32, pixels).map_err(|_| too_large())?,
        offset: [bounds[0] as f32 / scale, bounds[1] as f32 / scale],
        offset_px: [bounds[0], bounds[1]],
        brush: 0,
    })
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
    ) -> Result<(Vec<PlacedGlyph>, [i64; 4]), TextError> {
        let (phase, cache) = match pass {
            RasterPass::Phase(phase) => (phase, true),
            RasterPass::Bounds | RasterPass::Coverage => ([0, 0], false),
        };
        let [mut right, mut bottom] = signature.canvas;
        let (mut left, mut top) = (0i64, 0i64);
        let mut raster_bytes = 0usize;
        let mut glyphs = Vec::new();
        // Each icon segment owns a unique brush, including in bidi text.
        // Look up its alignment by identity instead of coupling two traversals.
        let alignments: BTreeMap<_, _> = signature
            .runs
            .iter()
            .filter_map(|run| run.alignment.map(|alignment| (run.brush, alignment)))
            .collect();
        for line in layout.lines() {
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                // A literal tab has no coverage: skip it before building a scaler.
                let TextBrush::Color(brush) = glyph_run.style().brush else {
                    continue;
                };
                let alignment = alignments.get(&brush).copied();
                let run = glyph_run.run();
                let font = run.font();
                let coordinates: Vec<i16> = run
                    .normalized_coords()
                    .iter()
                    .map(|coord| coord.to_bits())
                    .collect();
                let skew_deg = run.synthesis().skew().unwrap_or(0.0);
                let skew = skew_bits(run.synthesis().skew());
                let font_id = (font.data.id(), font.index);
                let Some(mut run_rasterizer) = self.rasterizer.run(
                    &font.data,
                    font.index,
                    run.font_size(),
                    &coordinates,
                    skew_deg,
                ) else {
                    return Err(TextError::Font);
                };
                for glyph in glyph_run.positioned_glyphs() {
                    let id = u16::try_from(glyph.id).map_err(|_| TextError::Font)?;
                    let x = if cache {
                        ((glyph.x + f32::from(phase[0]) * 0.25) * 4.0).round() * 0.25
                    } else {
                        glyph.x
                    };
                    let y = if cache {
                        ((glyph.y + f32::from(phase[1]) * 0.25) * 4.0).round() * 0.25
                    } else {
                        glyph.y
                    };
                    let key = cache.then(|| PhaseGlyphKey {
                        font: font_id,
                        size: run.font_size().to_bits(),
                        coordinates: coordinates.clone(),
                        skew,
                        glyph: id,
                        phase: [
                            ((x - x.floor()) * 4.0).round() as u8 % 4,
                            ((y - y.floor()) * 4.0).round() as u8 % 4,
                        ],
                    });
                    let cached = key.as_ref().and_then(|key| self.phase_glyphs.get(key));
                    let offset = swash::zeno::Vector::new(
                        x - x.floor(),
                        // Outline offset points upward in Y; destination
                        // coordinates point downward.
                        -(y - y.floor()),
                    );
                    let cached = if let Some(cached) = cached {
                        Some(cached)
                    } else if pass == RasterPass::Bounds {
                        run_rasterizer
                            .placement(id, offset)
                            .map(|image| CachedGlyph {
                                image: Arc::new(image),
                            })
                    } else {
                        run_rasterizer.render(id, offset).map(|image| CachedGlyph {
                            image: Arc::new(image),
                        })
                    };
                    let Some(cached) = cached else {
                        continue;
                    }; // No image at all has no ink either.
                    let image = &cached.image;
                    if let Some(key) = key
                        && !self.phase_glyphs.contains_key(&key)
                    {
                        self.phase_glyphs
                            .insert(key, cached.clone(), image.data.len());
                    }
                    // An alpha raster has one byte per pixel, rendered or not.
                    let glyph_bytes = (image.placement.width as usize)
                        .checked_mul(image.placement.height as usize)
                        .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
                    raster_bytes = raster_bytes
                        .checked_add(glyph_bytes)
                        .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
                    if raster_bytes > RASTER_BYTES {
                        return Err(TextError::TooLarge(TextLimit::Coverage));
                    }
                    // A zero-area raster, such as a space's, has no coverage and
                    // places nothing: it neither aligns nor extends the bounds.
                    // Its cache entry above stays, so the phase path does not
                    // render it again on the next line miss.
                    if image.placement.width == 0 || image.placement.height == 0 {
                        continue;
                    }
                    let x = x.floor() as i64 + i64::from(image.placement.left);
                    let mut y = y.floor() as i64 - i64::from(image.placement.top);
                    if let Some(alignment) = alignment {
                        let [center, line_top, line_bottom] = alignment.map(f32::from_bits);
                        // A phase can change the raster bounds by one pixel.
                        // Align against the unphased icon, then compensate for
                        // the new top bearing so it stays with neighboring text.
                        let unphased = (cache && phase[1] != 0)
                            .then(|| {
                                run_rasterizer.render(
                                    id,
                                    swash::zeno::Vector::new(
                                        glyph.x - glyph.x.floor(),
                                        -(glyph.y - glyph.y.floor()),
                                    ),
                                )
                            })
                            .flatten();
                        if let Some(reference) = &unphased {
                            raster_bytes = raster_bytes
                                .checked_add(reference.data.len())
                                .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
                            if raster_bytes > RASTER_BYTES {
                                return Err(TextError::TooLarge(TextLimit::Coverage));
                            }
                        }
                        // An outline absent at zero phase keeps the ordinary
                        // bounds-based alignment of the available raster.
                        let reference = unphased.as_ref().unwrap_or(image);
                        let height = reference.placement.height as f32;
                        // Keep ink inside the existing line box. Unusually large
                        // custom glyphs retain their baseline if they cannot fit.
                        let min = line_top.ceil();
                        let max = (line_bottom - height).floor();
                        if min <= max {
                            y = (center - height * 0.5).round().clamp(min, max) as i64
                                + i64::from(reference.placement.top)
                                - i64::from(image.placement.top);
                        }
                    }
                    let glyph = PlacedGlyph {
                        x,
                        y,
                        image: cached.image,
                        brush,
                    };
                    left = left.min(glyph.x);
                    top = top.min(glyph.y);
                    right = right.max(glyph.right());
                    bottom = bottom.max(glyph.bottom());
                    if right - left > MAX_SIDE || bottom - top > MAX_SIDE {
                        return Err(TextError::TooLarge(TextLimit::RasterSide));
                    }
                    if (right - left) * (bottom - top) > MaskImage::MAX_PIXELS as i64 {
                        return Err(TextError::TooLarge(TextLimit::Coverage));
                    }
                    glyphs.push(glyph);
                }
            }
        }
        Ok((glyphs, [left, top, right, bottom]))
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
            Ok(layout.canvas),
            "rendered placements match measured ones"
        );
        let parts: Arc<[MaskPart]> = composite(&glyphs, layout.canvas, layout.scale)?.into();
        Ok(layout.parts.0.get_or_init(|| parts).clone())
    }

    pub(super) fn phase_parts(
        &mut self,
        layout: &TextLayout,
        phase: [u8; 2],
    ) -> Result<Arc<[MaskPart]>, TextError> {
        let line_key = PhaseLineKey {
            signature: layout.signature.clone(),
            scale: layout.scale.to_bits(),
            phase,
            canvas_origin: [layout.canvas[0], layout.canvas[1]],
        };
        if let Some(parts) = self.phase_lines.get(&line_key) {
            return Ok(parts);
        }
        let (glyphs, bounds) =
            self.rasterize_glyphs(&layout.shaped, &layout.signature, RasterPass::Phase(phase))?;
        let original_left = layout.canvas[0];
        let original_top = layout.canvas[1];
        let mut parts = composite(&glyphs, bounds, layout.scale)?;
        let dx_px = bounds[0] - original_left;
        let dy_px = bounds[1] - original_top;
        let dx = dx_px as f32 / layout.scale;
        let dy = dy_px as f32 / layout.scale;
        for part in &mut parts {
            part.offset[0] += dx;
            part.offset[1] += dy;
            part.offset_px[0] += dx_px;
            part.offset_px[1] += dy_px;
        }
        let bytes = parts
            .iter()
            .map(|part| part.image.pixels().len() + size_of::<MaskPart>())
            .sum::<usize>();
        let parts: Arc<[MaskPart]> = parts.into();
        self.phase_lines.insert(line_key, parts.clone(), bytes);
        Ok(parts)
    }
}

/// One rendered glyph with its top-left corner at a physical canvas pixel.
pub(super) struct PlacedGlyph {
    pub(super) x: i64,
    pub(super) y: i64,
    pub(super) image: Arc<raster::GlyphRaster>,
    pub(super) brush: usize,
}
impl PlacedGlyph {
    fn right(&self) -> i64 {
        self.x + i64::from(self.image.placement.width)
    }
    fn bottom(&self) -> i64 {
        self.y + i64::from(self.image.placement.height)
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
    let is_icon = |brush: TextBrush| match brush {
        TextBrush::Color(index) => resolved.icon_brushes[index],
        TextBrush::HiddenTab => false,
    };
    let mut line_top = 0.0;
    RasterSignature {
        canvas,
        runs: layout
            .lines()
            .flat_map(|line| {
                let line_start = line_top;
                line_top += line.metrics().line_height;
                let line_end = line_top;
                let runs: Vec<_> = line
                    .items()
                    .filter_map(|item| {
                        if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                            Some(run)
                        } else {
                            None
                        }
                    })
                    .collect();
                runs.iter()
                    .enumerate()
                    .filter_map(|(index, glyph_run)| {
                        let run = glyph_run.run();
                        let TextBrush::Color(brush) = glyph_run.style().brush else {
                            return None;
                        };
                        let alignment = resolved.icon_brushes[brush].then(|| {
                            // Use the nearest text run on this visual line, including
                            // its actual fallback font and size. Keep icons inside the
                            // nominal line box, without extra icon-font leading.
                            runs.iter()
                                .enumerate()
                                .filter(|(_, other)| !is_icon(other.style().brush))
                                .min_by_key(|(other, _)| index.abs_diff(*other))
                                .map(|(_, other)| {
                                    let metrics = other.run().font_metrics();
                                    let cap = metrics
                                        .cap_height
                                        .filter(|h| h.is_finite() && *h > 0.0)
                                        .unwrap_or(other.run().font_size() * 0.7);
                                    [other.baseline() - cap * 0.5, line_start, line_end]
                                        .map(f32::to_bits)
                                })
                                .unwrap_or_else(|| {
                                    [(line_start + line_end) * 0.5, line_start, line_end]
                                        .map(f32::to_bits)
                                })
                        });
                        Some(RasterRun {
                            font: (run.font().data.id(), run.font().index),
                            brush,
                            alignment,
                            size: run.font_size().to_bits(),
                            coordinates: run
                                .normalized_coords()
                                .iter()
                                .map(|coord| coord.to_bits())
                                .collect(),
                            skew: skew_bits(run.synthesis().skew()),
                            glyphs: glyph_run
                                .positioned_glyphs()
                                .map(|glyph| (glyph.id, glyph.x.to_bits(), glyph.y.to_bits()))
                                .collect(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .collect(),
    }
}

/// The logical bounds of all ink relative to the canvas's top-left corner, or
/// `None` when no glyph has ink.
pub(super) fn ink_bounds(glyphs: &[PlacedGlyph], canvas: [i64; 4], scale: f32) -> Option<[f32; 4]> {
    let [left, top, right, bottom] = canvas;
    if glyphs.is_empty() {
        return None;
    }
    let mut bounds = [right, bottom, left, top];
    for glyph in glyphs {
        bounds[0] = bounds[0].min(glyph.x);
        bounds[1] = bounds[1].min(glyph.y);
        bounds[2] = bounds[2].max(glyph.right());
        bounds[3] = bounds[3].max(glyph.bottom());
    }
    Some([
        (bounds[0] - left) as f32 / scale,
        (bounds[1] - top) as f32 / scale,
        (bounds[2] - left) as f32 / scale,
        (bounds[3] - top) as f32 / scale,
    ])
}

/// One composited coverage mask: a run of consecutive glyphs with one brush,
/// as a range of the placed glyphs, and the physical rectangle it covers.
pub(super) struct CompositeRun {
    glyphs: std::ops::Range<usize>,
    rect: [i64; 4],
}
impl CompositeRun {
    fn width(&self) -> usize {
        (self.rect[2] - self.rect[0]) as usize
    }
    pub(super) fn pixels(&self) -> usize {
        self.width() * (self.rect[3] - self.rect[1]) as usize
    }
}

/// The masks [`composite`] makes of `glyphs` in `canvas`, without their
/// pixels: one per run of consecutive glyphs with one brush, bounding the
/// run. A single run keeps the whole canvas, so plain text preserves its
/// layout geometry. Runs without area make no mask.
///
/// # Errors
/// `TooLarge(Coverage)` when the masks together exceed the raster limit.
pub(super) fn composite_runs(
    glyphs: &[PlacedGlyph],
    canvas: [i64; 4],
) -> Result<Vec<CompositeRun>, TextError> {
    let [left, top, right, bottom] = canvas;
    let mut runs = Vec::new();
    let mut total = 0usize;
    let mut start = 0;
    for run in glyphs.chunk_by(|a, b| a.brush == b.brush) {
        let range = start..start + run.len();
        start = range.end;
        let (mut l, mut t, mut r, mut b) = (right, bottom, left, top);
        for glyph in run {
            l = l.min(glyph.x);
            t = t.min(glyph.y);
            r = r.max(glyph.right());
            b = b.max(glyph.bottom());
        }
        if run.len() == glyphs.len() {
            (l, t, r, b) = (left, top, right, bottom);
        }
        if r > l && b > t {
            let run = CompositeRun {
                glyphs: range,
                rect: [l, t, r, b],
            };
            total = total
                .checked_add(run.pixels())
                .ok_or(TextError::TooLarge(TextLimit::Coverage))?;
            if total > RASTER_BYTES {
                return Err(TextError::TooLarge(TextLimit::Coverage));
            }
            runs.push(run);
        }
    }
    Ok(runs)
}

/// Blends each run of consecutive glyphs with one brush into one coverage
/// mask, as [`composite_runs`] lays the masks out.
pub(super) fn composite(
    glyphs: &[PlacedGlyph],
    canvas: [i64; 4],
    scale: f32,
) -> Result<Vec<MaskPart>, TextError> {
    let [left, top, ..] = canvas;
    let mut parts = Vec::new();
    for run in composite_runs(glyphs, canvas)? {
        let [l, t, ..] = run.rect;
        let w = run.width();
        let mut pixels = vec![0u8; run.pixels()];
        let brush = glyphs[run.glyphs.start].brush;
        for glyph in &glyphs[run.glyphs.clone()] {
            let gw = glyph.image.placement.width as usize;
            if gw == 0 {
                continue;
            }
            for (index, coverage) in glyph.image.data.iter().copied().enumerate() {
                let px = (glyph.x - l) as usize + index % gw;
                let py = (glyph.y - t) as usize + index / gw;
                let dest = pixels.get_mut(py * w + px).ok_or(TextError::Geometry)?;
                *dest = (u16::from(coverage)
                    + (u16::from(*dest) * (255 - u16::from(coverage)) + 127) / 255)
                    as u8;
            }
        }
        parts.push(MaskPart {
            image: MaskImage::new(w as u32, (run.rect[3] - t) as u32, pixels)
                .map_err(|_| TextError::TooLarge(TextLimit::Coverage))?,
            offset: [(l - left) as f32 / scale, (t - top) as f32 / scale],
            offset_px: [l - left, t - top],
            brush,
        });
    }
    Ok(parts)
}
