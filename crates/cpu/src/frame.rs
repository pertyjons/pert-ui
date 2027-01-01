//! The frame, or horizontal layer band, that prepared commands draw into.

use crate::{
    CpuRenderError, ExternalTextureSnapshot,
    blend::{Blend, adds_nothing, blended, blended_repeatedly, encoded, premultiplied},
    gradients::{self, ShapePaint},
    prepare::{PreparedOp, intersect_spans},
    runs,
    sampling::{sample_image, sample_mask},
    srgb,
};
use pert_ui_scene::{
    Color, DisplayList, DrawCommand, ExternalTextureAlpha, ExternalTextureId, FrameMapping,
    ImageSampling, MaskBlend, MaskImage, Opacity, Paint, PreparedLayer, PreparedPaint,
    PreparedShadow, PreparedShape, PreparedStroke, Rect, SceneError, ShapeCoverage,
};
use std::collections::HashMap;

/// Maximum physical rows buffered at once for a CPU isolated layer.
pub(crate) const CPU_LAYER_BAND_ROWS: usize = 64;

/// What one command tints: a mask with its contrast factor, or the pixels of
/// an image or an external texture.
enum Source<'a> {
    Mask(&'a MaskImage, f32),
    Image(
        ExternalTextureSnapshot<'a>,
        ImageSampling,
        ExternalTextureAlpha,
    ),
}

/// The frame (or horizontal layer band) being drawn and its logical-to-physical mapping.
pub(crate) struct Frame {
    pub(crate) pixels: Vec<u8>,
    pub(crate) origin: [usize; 2],
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) frame_width: usize,
    pub(crate) frame_height: usize,
    pub(crate) scale_x: f64,
    pub(crate) scale_y: f64,
    pub(crate) logical: (f64, f64),
}

/// Shared read-only context threaded through band-striped layer execution.
pub(crate) struct RenderCtx<'a> {
    pub(crate) scene: &'a DisplayList,
    pub(crate) ops: &'a [PreparedOp],
    pub(crate) mapping: &'a FrameMapping,
    pub(crate) external_textures: &'a HashMap<ExternalTextureId, ExternalTextureSnapshot<'a>>,
}

impl Frame {
    /// Pixel centers inside the rectangle, clip, viewport and current layer band.
    pub(crate) fn pixel_bounds(
        &self,
        rect: Rect,
        clip: Option<Rect>,
    ) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        let [x, y, w, h] = rect.values().map(f64::from);
        let (width, height) = self.logical;
        let [cx, cy, cw, ch] = clip.map_or([0.0, 0.0, width, height], |clip| {
            clip.values().map(f64::from)
        });
        let left = x.max(0.0).max(cx);
        let right = (x + w).min(width).min(cx + cw);
        let top = y.max(0.0).max(cy);
        let bottom = (y + h).min(height).min(cy + ch);
        if right <= left || bottom <= top {
            return None;
        }
        // Pixel `i` is covered when its center `i + 0.5` lies in the half-open
        // physical span: a center on the leading edge is in, one on the
        // trailing edge out.
        let span = |start: f64, end: f64, scale: f64, limit: usize| {
            let first = (start * scale - 0.5).ceil().clamp(0.0, limit as f64) as usize;
            let past = (end * scale - 0.5).ceil().clamp(0.0, limit as f64) as usize;
            first..past
        };
        let columns = span(left, right, self.scale_x, self.frame_width);
        let rows = span(top, bottom, self.scale_y, self.frame_height);
        let columns =
            columns.start.max(self.origin[0])..columns.end.min(self.origin[0] + self.width);
        let rows = rows.start.max(self.origin[1])..rows.end.min(self.origin[1] + self.height);
        if columns.is_empty() || rows.is_empty() {
            return None;
        }
        Some((columns, rows))
    }

    pub(crate) fn band_span(&self) -> [u32; 4] {
        [
            self.origin[0] as u32,
            self.origin[1] as u32,
            (self.origin[0] + self.width) as u32,
            (self.origin[1] + self.height) as u32,
        ]
    }

    pub(crate) fn execute_range(
        &mut self,
        ctx: &RenderCtx<'_>,
        range: std::ops::Range<usize>,
        depth: usize,
        scratch: &mut Vec<Vec<u8>>,
        mut cache: Option<(usize, &mut gradients::FillCache)>,
    ) -> Result<(), CpuRenderError> {
        let mut idx = range.start;
        while idx < range.end {
            match &ctx.ops[idx] {
                PreparedOp::Stroke(Some((stroke, ShapePaint::Solid(color)))) => {
                    self.draw_stroke(stroke, *color);
                }
                PreparedOp::Stroke(Some((stroke, gradient))) => {
                    self.draw_gradient_stroke(ctx.scene, stroke, *gradient);
                }
                PreparedOp::Shape(Some((
                    shape,
                    ShapePaint::Solid(fill),
                    ShapePaint::Solid(border),
                ))) => self.draw_shape(shape, *fill, *border),
                PreparedOp::Shape(Some((shape, fill, border))) => {
                    let entry = cache
                        .take_if(|(index, _)| *index == idx)
                        .map(|(_, cache)| cache);
                    self.draw_gradient_shape(ctx.scene, shape, *fill, *border, entry);
                }
                PreparedOp::Shadow(Some((shadow, color))) => self.draw_shadow(shadow, *color),
                PreparedOp::PushLayer { pop_index, layer } => {
                    self.draw_layer(ctx, idx + 1..*pop_index, layer, depth, scratch)?;
                    idx = *pop_index + 1;
                    continue;
                }
                PreparedOp::Stroke(None)
                | PreparedOp::Shape(None)
                | PreparedOp::Shadow(None)
                | PreparedOp::PopLayer => {}
                PreparedOp::Other => {
                    self.draw(ctx, &ctx.scene.commands()[idx])?;
                }
            }
            idx += 1;
        }
        Ok(())
    }

    fn draw_layer(
        &mut self,
        ctx: &RenderCtx<'_>,
        inner: std::ops::Range<usize>,
        layer: &PreparedLayer,
        depth: usize,
        scratch: &mut Vec<Vec<u8>>,
    ) -> Result<(), CpuRenderError> {
        let Some([x0, y0, x1, y1]) = layer
            .span()
            .and_then(|span| intersect_spans(span, self.band_span()))
        else {
            return Ok(());
        };
        let (top, bottom) = (y0 as usize, y1 as usize);
        let layer_w = (x1 - x0) as usize;
        let band_rows = (bottom - top).min(CPU_LAYER_BAND_ROWS);
        let band_bytes = layer_w * band_rows * 4;
        if scratch.len() <= depth {
            scratch.resize_with(depth + 1, Vec::new);
        }
        let mut band_pixels = std::mem::take(&mut scratch[depth]);
        band_pixels
            .try_reserve(band_bytes.saturating_sub(band_pixels.len()))
            .map_err(|_| CpuRenderError::AllocationFailed {
                bytes: band_bytes as u64,
            })?;
        band_pixels.resize(band_bytes, 0u8);
        let solid_box = layer.clip().and_then(PreparedShape::solid_box);
        let mut band = Frame {
            pixels: band_pixels,
            origin: [x0 as usize, top],
            width: layer_w,
            height: band_rows,
            ..*self
        };
        for y in (top..bottom).step_by(CPU_LAYER_BAND_ROWS) {
            band.origin[1] = y;
            band.height = (bottom - y).min(band_rows);
            band.pixels[..layer_w * band.height * 4].fill(0);
            band.execute_range(ctx, inner.clone(), depth + 1, scratch, None)?;
            self.composite_band(&band, layer.clip(), solid_box, layer.opacity());
        }
        scratch[depth] = band.pixels;
        Ok(())
    }

    fn composite_band(
        &mut self,
        band: &Frame,
        clip: Option<&PreparedShape>,
        solid_box: Option<[u32; 4]>,
        opacity: Opacity,
    ) {
        let opaque = opacity.is_opaque();
        let alpha_scale = opacity.get();
        let [left, top] = band.origin;
        for y in top..top + band.height {
            let solid = solid_columns(solid_box, y as u32);
            let src_start = band.offset(left, y);
            let dst_start = self.offset(left, y);
            let src_row = &band.pixels[src_start..src_start + band.width * 4];
            let dst_row = &mut self.pixels[dst_start..dst_start + band.width * 4];
            for (local_x, (src_px, dst_px)) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
                .enumerate()
            {
                if *src_px == [0, 0, 0, 0] {
                    continue;
                }
                let x = (left + local_x) as u32;
                let clip_cov = match clip {
                    Some(shape) if !solid.contains(&x) => shape.coverage(x, y as u32).outer(),
                    _ => 1.0,
                };
                if clip_cov <= 0.0 {
                    continue;
                }
                if opaque && clip_cov >= 1.0 && src_px[3] == 255 {
                    *dst_px = *src_px;
                    continue;
                }
                let factor = alpha_scale * clip_cov;
                let source = [
                    srgb::decode(src_px[0]) * factor,
                    srgb::decode(src_px[1]) * factor,
                    srgb::decode(src_px[2]) * factor,
                    (f32::from(src_px[3]) / 255.0) * factor,
                ];
                *dst_px = blended(*dst_px, source);
            }
        }
    }

    /// Draws a shape from its prepared coverage: with the silhouette's
    /// coverage `c_o`, the border's share `c_b` and premultiplied paints `F`
    /// and `B`, the source is `B·c_b + F·(c_o − B.a·c_b)`, blended once.
    fn draw_shape(&mut self, shape: &PreparedShape, fill: [f32; 4], border: [f32; 4]) {
        let band = self.band_span();
        if intersect_spans(shape.span(), band).is_none() {
            return;
        }
        let source = |coverage: ShapeCoverage| -> [f32; 4] {
            let (outer, band) = (coverage.outer(), coverage.border());
            let inside = outer - border[3] * band;
            std::array::from_fn(|channel| border[channel] * band + fill[channel] * inside)
        };
        let mut memo = None;
        runs::for_each_in_rows(shape, band[1]..band[3], |row, columns, coverage| {
            self.fill_run(
                row as usize,
                columns.start as usize..columns.end as usize,
                source(coverage),
                &mut memo,
            );
        });
    }

    /// Draws a stroke from its prepared coverage: the premultiplied color
    /// times the coverage, blended once per pixel of the tiles that can
    /// hold any.
    fn draw_stroke(&mut self, stroke: &PreparedStroke, color: [f32; 4]) {
        let Some(clipped) = intersect_spans(stroke.span(), self.band_span()) else {
            return;
        };
        let mut memo = None;
        stroke_pixels(stroke, clipped, |column, row, coverage| {
            let column = column as usize;
            self.fill_run(
                row as usize,
                column..column + 1,
                color.map(|channel| channel * coverage),
                &mut memo,
            );
        });
    }

    /// Source-over of one linear premultiplied `source` onto the pixels
    /// `columns` of `row`, a row of this frame or band; columns outside it are
    /// left out. A source that adds nothing leaves the pixels unread, an
    /// opaque one replaces them unread, and any other is blended with `memo`.
    pub(crate) fn fill_run(
        &mut self,
        row: usize,
        columns: std::ops::Range<usize>,
        source: [f32; 4],
        memo: &mut Option<Blend>,
    ) {
        if adds_nothing(source) {
            return;
        }
        let col_start = columns.start.max(self.origin[0]);
        let col_end = columns.end.min(self.origin[0] + self.width);
        if col_end <= col_start {
            return;
        }
        let start = self.offset(col_start, row);
        let pixels = &mut self.pixels[start..start + (col_end - col_start) * 4];
        if source[3] >= 1.0 {
            // Nothing of the destination remains: `blended` would return
            // these bytes for any stored pixel.
            let bytes = encoded(source);
            for pixel in pixels.as_chunks_mut::<4>().0 {
                *pixel = bytes;
            }
            return;
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            *pixel = blended_repeatedly(*pixel, source, memo);
        }
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) {
        if color.alpha() == 0.0 {
            return;
        }
        let Some((columns, rows)) = self.pixel_bounds(rect, None) else {
            return;
        };
        let tint = premultiplied(color);
        let mut memo = None;
        for row in rows {
            self.fill_run(row, columns.clone(), tint, &mut memo);
        }
    }

    fn draw(&mut self, ctx: &RenderCtx<'_>, command: &DrawCommand) -> Result<(), CpuRenderError> {
        let scene = ctx.scene;
        let mapping = ctx.mapping;
        let (rect, color, clip, source, turn) = match *command {
            DrawCommand::FillRect { rect, color } => {
                self.fill_rect(rect, color);
                return Ok(());
            }
            DrawCommand::DrawMask {
                rect,
                mask,
                paint,
                turn,
                blend,
                clip,
            } => {
                let mask = scene.mask(mask).ok_or(CpuRenderError::InvalidReference)?;
                let color = match paint {
                    Paint::Solid(color) => color,
                    Paint::Gradient(id) => match scene
                        .gradient(id)
                        .ok_or(CpuRenderError::InvalidReference)?
                        .prepare_paint(mapping)
                        .map_err(SceneError::from)?
                    {
                        PreparedPaint::Solid(color) => color,
                        PreparedPaint::Gradient(params) => {
                            let gradient = ShapePaint::Gradient(id, params);
                            self.draw_gradient_mask(scene, mask, rect, clip, turn, blend, gradient);
                            return Ok(());
                        }
                    },
                    _ => return Err(CpuRenderError::Unsupported),
                };
                let contrast_k = blend.contrast_factor(color);
                (rect, color, clip, Source::Mask(mask, contrast_k), turn)
            }
            DrawCommand::DrawImage {
                rect,
                image,
                tint,
                sampling,
                turn,
                clip,
            } => {
                let image = scene.image(image).ok_or(CpuRenderError::InvalidReference)?;
                let source = Source::Image(
                    ExternalTextureSnapshot::from_raster_image(image),
                    sampling,
                    ExternalTextureAlpha::Premultiplied,
                );
                (rect, tint, clip, source, turn)
            }
            DrawCommand::DrawExternalTexture {
                rect,
                texture,
                sampling,
                turn,
                alpha,
                tint,
                clip,
                ..
            } => {
                let snapshot = *ctx
                    .external_textures
                    .get(&texture)
                    .ok_or(SceneError::UnresolvedExternalTexture(texture))?;
                (
                    rect,
                    tint,
                    clip,
                    Source::Image(snapshot, sampling, alpha),
                    turn,
                )
            }
            // Vectors, shapes, shadows and layers have operations of their
            // own; anything else was refused.
            _ => return Err(CpuRenderError::Unsupported),
        };
        if color.alpha() == 0.0 {
            return Ok(());
        }
        let Some((columns, rows)) = self.pixel_bounds(rect, clip) else {
            return Ok(());
        };
        let [x, y, w, h] = rect.values().map(f64::from);
        let tint = premultiplied(color);
        for row in rows {
            let center_y = (row as f64 + 0.5) / self.scale_y;
            let v = ((center_y - y) / h) as f32;
            for column in columns.clone() {
                let center_x = (column as f64 + 0.5) / self.scale_x;
                let u = ((center_x - x) / w) as f32;
                let [su, sv] = turn.source(u, v);
                let source_color = match &source {
                    Source::Mask(mask, contrast_k) => {
                        let raw = sample_mask(mask, su, sv);
                        let coverage = MaskBlend::apply_contrast(raw, *contrast_k);
                        tint.map(|channel| channel * coverage)
                    }
                    Source::Image(image, sampling, alpha) => {
                        let texel = sample_image(image, *sampling, *alpha, su, sv);
                        std::array::from_fn(|channel| texel[channel] * tint[channel])
                    }
                };
                self.blend_at(column, row, source_color);
            }
        }
        Ok(())
    }

    /// Draws one prepared analytic box shadow, using the uniform-run blender
    /// across its `solid_box` interior and the 1D-separable row evaluator on
    /// its perimeter strips.
    fn draw_shadow(&mut self, shadow: &PreparedShadow, color: [f32; 4]) {
        let span = shadow.span();
        let band = self.band_span();
        let Some([cx0, cy0, cx1, cy1]) = intersect_spans(span, band) else {
            return;
        };
        let mut memo = None;
        let solid = shadow.solid_box();
        if let Some([x0, y0, x1, y1]) = solid {
            let ry0 = y0.max(band[1]);
            let ry1 = y1.min(band[3]);
            for row in ry0..ry1 {
                self.fill_run(row as usize, x0 as usize..x1 as usize, color, &mut memo);
            }
        }
        if span[1] >= band[1] && span[3] <= band[3] {
            shadow.for_each_row(|y, x_start, coverages| {
                let x0 = x_start as usize;
                let x1 = x0 + coverages.len();
                let c_start = x0.max(self.origin[0]);
                let c_end = x1.min(self.origin[0] + self.width);
                if c_end <= c_start {
                    return;
                }
                let coverages = &coverages[c_start - x0..c_end - x0];
                let start = self.offset(c_start, y as usize);
                let pixels = &mut self.pixels[start..start + coverages.len() * 4];
                for (pixel, &cov) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(coverages) {
                    if cov <= 0.0 {
                        continue;
                    }
                    let source = color.map(|channel| channel * cov);
                    if !adds_nothing(source) {
                        *pixel = blended_repeatedly(*pixel, source, &mut memo);
                    }
                }
            });
        } else {
            for y in cy0..cy1 {
                let solid = solid_columns(solid, y);
                for x in cx0..cx1 {
                    if solid.contains(&x) {
                        continue;
                    }
                    let cov = shadow.coverage(x, y);
                    if cov <= 0.0 {
                        continue;
                    }
                    let source = color.map(|channel| channel * cov);
                    self.blend_at(x as usize, y as usize, source);
                }
            }
        }
    }

    /// Where frame pixel `(x, y)`, which lies in this frame or band, starts in
    /// its bytes.
    pub(crate) fn offset(&self, x: usize, y: usize) -> usize {
        let [left, top] = self.origin;
        debug_assert!((left..left + self.width).contains(&x));
        debug_assert!((top..top + self.height).contains(&y));
        ((y - top) * self.width + (x - left)) * 4
    }

    /// Source-over of linear premultiplied `source` onto frame pixel `(x, y)`,
    /// which lies in this frame or band.
    pub(crate) fn blend_at(&mut self, x: usize, y: usize, source: [f32; 4]) {
        if adds_nothing(source) {
            return;
        }
        let start = self.offset(x, y);
        let stored = &mut self.pixels[start..start + 4];
        let result = blended([stored[0], stored[1], stored[2], stored[3]], source);
        stored.copy_from_slice(&result);
    }
}

/// The columns of row `y` inside `solid_box`; empty when the row misses it.
fn solid_columns(solid_box: Option<[u32; 4]>, y: u32) -> std::ops::Range<u32> {
    match solid_box {
        Some([left, top, right, bottom]) if (top..bottom).contains(&y) => left..right,
        _ => 0..0,
    }
}

/// Calls `visit` with each covered pixel of `stroke` inside `clipped`, the part
/// of its span to draw, and its coverage.
pub(crate) fn stroke_pixels(
    stroke: &PreparedStroke,
    clipped: [u32; 4],
    mut visit: impl FnMut(u32, u32, f32),
) {
    // Keep the fast whole-stroke walk when no layer band cuts the stroke.
    if clipped == stroke.span() {
        return stroke.for_each_covered(visit);
    }
    for tile in stroke.tiles() {
        let Some([left, top, right, bottom]) = intersect_spans(tile, clipped) else {
            continue;
        };
        for row in top..bottom {
            for column in left..right {
                let coverage = stroke.coverage(column, row).coverage();
                if coverage > 0.0 {
                    visit(column, row, coverage);
                }
            }
        }
    }
}
