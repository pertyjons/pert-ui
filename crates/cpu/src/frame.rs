//! The frame, or horizontal layer band, that prepared commands draw into.

use crate::{
    CpuRenderError, ExternalTextureSnapshot,
    blend::{Blend, blended, encoded, premultiplied},
    gradients::{self, ShapePaint},
    prepare::{PreparedOp, intersect_spans},
    runs,
    sampling::{sample_external_texture, sample_image, sample_mask},
    srgb,
};
use pert_ui_scene::{
    DisplayList, DrawCommand, ExternalTextureAlpha, ExternalTextureId, FrameMapping, ImageSampling,
    MaskImage, Opacity, Paint, PreparedShadow, PreparedShape, PreparedStroke, QuarterTurn,
    RasterImage, SceneError, ShapeCoverage,
};
use std::collections::HashMap;

/// Maximum physical rows buffered at once for a CPU isolated layer.
pub(crate) const CPU_LAYER_BAND_ROWS: usize = 64;

/// What one command draws: a solid fill, a tinted mask, a tinted image, or a
/// tinted external texture snapshot.
enum Source<'a> {
    Fill,
    Mask(&'a MaskImage, f32),
    Image(&'a RasterImage, ImageSampling),
    ExternalTexture(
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
    fn band_span(&self) -> [u32; 4] {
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
                PreparedOp::Stroke(Some((stroke, paint))) => match *paint {
                    ShapePaint::Solid(color) => self.draw_stroke(stroke, color),
                    ShapePaint::Gradient(id, params) => {
                        self.draw_gradient_stroke(ctx.scene, stroke, id, params)
                    }
                },
                PreparedOp::Shape(Some((shape, fill, border))) => match (*fill, *border) {
                    (ShapePaint::Solid(f), ShapePaint::Solid(b)) => self.draw_shape(shape, f, b),
                    (f, b) => {
                        let entry = cache
                            .take_if(|(index, ..)| *index == idx)
                            .map(|(_, cache)| cache);
                        self.draw_gradient_shape(ctx.scene, shape, f, b, entry);
                    }
                },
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
        layer: &pert_ui_scene::PreparedLayer,
        depth: usize,
        scratch: &mut Vec<Vec<u8>>,
    ) -> Result<(), CpuRenderError> {
        let Some([lx0, ly0, lx1, ly1]) = layer.span() else {
            return Ok(());
        };
        let Some([x0, y0, x1, y1]) = intersect_spans([lx0, ly0, lx1, ly1], self.band_span()) else {
            return Ok(());
        };
        let layer_w = (x1 - x0) as usize;
        let layer_h = (y1 - y0) as usize;
        let band_rows = layer_h.min(CPU_LAYER_BAND_ROWS);
        let band_bytes = layer_w * band_rows * 4;
        if scratch.len() <= depth {
            scratch.resize_with(depth + 1, Vec::new);
        }
        let mut band_pixels = std::mem::take(&mut scratch[depth]);
        if band_pixels.capacity() < band_bytes {
            let additional = band_bytes - band_pixels.len();
            band_pixels
                .try_reserve(additional)
                .map_err(|_| CpuRenderError::AllocationFailed {
                    bytes: band_bytes as u64,
                })?;
        }
        band_pixels.resize(band_bytes, 0u8);
        let solid_box = layer.clip().and_then(PreparedShape::solid_box);
        let mut band = Frame {
            pixels: band_pixels,
            origin: [x0 as usize, y0 as usize],
            width: layer_w,
            height: band_rows,
            frame_width: self.frame_width,
            frame_height: self.frame_height,
            scale_x: self.scale_x,
            scale_y: self.scale_y,
            logical: self.logical,
        };
        let mut cur_y = y0 as usize;
        let end_y = y1 as usize;
        let mut result = Ok(());
        while cur_y < end_y {
            let rows_here = (end_y - cur_y).min(band_rows);
            band.origin = [x0 as usize, cur_y];
            band.height = rows_here;
            let active_len = layer_w * rows_here * 4;
            band.pixels[..active_len].fill(0);
            if let Err(err) = band.execute_range(ctx, inner.clone(), depth + 1, scratch, None) {
                result = Err(err);
                break;
            }
            self.composite_band(&band, layer.clip(), solid_box, layer.opacity());
            cur_y += rows_here;
        }
        scratch[depth] = band.pixels;
        result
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
        let bx0 = band.origin[0];
        let by0 = band.origin[1];
        for local_y in 0..band.height {
            let y = by0 + local_y;
            let row_in_solid =
                solid_box.is_some_and(|[_, sy0, _, sy1]| (y as u32) >= sy0 && (y as u32) < sy1);
            let src_row_start = local_y * band.width * 4;
            let dst_row_start = ((y - self.origin[1]) * self.width + (bx0 - self.origin[0])) * 4;
            let src_row = &band.pixels[src_row_start..src_row_start + band.width * 4];
            let dst_row = &mut self.pixels[dst_row_start..dst_row_start + band.width * 4];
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
                let x = bx0 + local_x;
                let clip_cov = match clip {
                    None => 1.0,
                    Some(_)
                        if row_in_solid
                            && solid_box.is_some_and(|[sx0, _, sx1, _]| {
                                (x as u32) >= sx0 && (x as u32) < sx1
                            }) =>
                    {
                        1.0
                    }
                    Some(shape) => shape.coverage(x as u32, y as u32).outer(),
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
        let span = stroke.span();
        let band = self.band_span();
        if intersect_spans(span, band).is_none() {
            return;
        }
        let mut memo = None;
        if span[0] >= band[0] && span[1] >= band[1] && span[2] <= band[2] && span[3] <= band[3] {
            stroke.for_each_covered(|column, row, coverage| {
                let column = column as usize;
                self.fill_run(
                    row as usize,
                    column..column + 1,
                    color.map(|channel| channel * coverage),
                    &mut memo,
                );
            });
        } else {
            for [tx0, ty0, tx1, ty1] in stroke.tiles() {
                let cx0 = tx0.max(band[0]);
                let cy0 = ty0.max(band[1]);
                let cx1 = tx1.min(band[2]);
                let cy1 = ty1.min(band[3]);
                if cx1 <= cx0 || cy1 <= cy0 {
                    continue;
                }
                for row in cy0..cy1 {
                    for column in cx0..cx1 {
                        let coverage = stroke.coverage(column, row).coverage();
                        if coverage > 0.0 {
                            let col = column as usize;
                            self.fill_run(
                                row as usize,
                                col..col + 1,
                                color.map(|channel| channel * coverage),
                                &mut memo,
                            );
                        }
                    }
                }
            }
        }
    }

    /// Source-over of one linear premultiplied `source` onto the pixels
    /// `columns` of `row`. A source that adds nothing leaves them unread, an
    /// opaque one replaces them unread, and any other is blended, reusing
    /// `memo`'s result while the source and the stored bytes repeat, as they
    /// do across a uniform background.
    pub(crate) fn fill_run(
        &mut self,
        row: usize,
        columns: std::ops::Range<usize>,
        source: [f32; 4],
        memo: &mut Option<Blend>,
    ) {
        if source.iter().all(|channel| *channel <= 0.0) {
            return;
        }
        if row < self.origin[1] || row >= self.origin[1] + self.height {
            return;
        }
        let col_start = columns.start.max(self.origin[0]);
        let col_end = columns.end.min(self.origin[0] + self.width);
        if col_end <= col_start {
            return;
        }
        let start = ((row - self.origin[1]) * self.width + (col_start - self.origin[0])) * 4;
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
            let stored = *pixel;
            let result = match *memo {
                Some(Blend {
                    stored: before,
                    source: with,
                    result,
                }) if before == stored && with == source => result,
                _ => {
                    let result = blended(stored, source);
                    *memo = Some(Blend {
                        stored,
                        source,
                        result,
                    });
                    result
                }
            };
            *pixel = result;
        }
    }

    fn draw(&mut self, ctx: &RenderCtx<'_>, command: &DrawCommand) -> Result<(), CpuRenderError> {
        let scene = ctx.scene;
        let mapping = ctx.mapping;
        let (rect, color, clip, source, turn) =
            match *command {
                DrawCommand::FillRect { rect, color } => {
                    (rect, color, None, Source::Fill, QuarterTurn::None)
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
                            pert_ui_scene::PreparedPaint::Solid(color) => color,
                            pert_ui_scene::PreparedPaint::Gradient(params) => {
                                self.draw_gradient_mask(
                                    scene, mask, rect, clip, turn, blend, id, params,
                                );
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
                    (rect, tint, clip, Source::Image(image, sampling), turn)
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
                    let snapshot = ctx.external_textures.get(&texture).copied().ok_or(
                        CpuRenderError::Drawing(SceneError::UnresolvedExternalTexture(texture)),
                    )?;
                    (
                        rect,
                        tint,
                        clip,
                        Source::ExternalTexture(snapshot, sampling, alpha),
                        turn,
                    )
                }
                // Strokes are drawn by `draw_stroke`; anything else was refused.
                _ => return Err(CpuRenderError::Unsupported),
            };
        let [x, y, w, h] = rect.values().map(f64::from);
        let (width, height) = self.logical;
        let [cx, cy, cw, ch] = clip.map_or([0.0, 0.0, width, height], |clip| {
            clip.values().map(f64::from)
        });
        let left = x.max(0.0).max(cx);
        let right = (x + w).min(width).min(cx + cw);
        let top = y.max(0.0).max(cy);
        let bottom = (y + h).min(height).min(cy + ch);
        if right <= left || bottom <= top || color.alpha() == 0.0 {
            return Ok(());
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
            return Ok(());
        }
        let tint = premultiplied(color);
        if matches!(source, Source::Fill) {
            let mut memo = None;
            for row in rows {
                self.fill_run(row, columns.clone(), tint, &mut memo);
            }
            return Ok(());
        }
        for row in rows {
            let center_y = (row as f64 + 0.5) / self.scale_y;
            let v = ((center_y - y) / h) as f32;
            for column in columns.clone() {
                let source_color = match &source {
                    Source::Fill => tint,
                    Source::Mask(mask, contrast_k) => {
                        let center_x = (column as f64 + 0.5) / self.scale_x;
                        let u = ((center_x - x) / w) as f32;
                        let [su, sv] = turn.source(u, v);
                        let raw = sample_mask(mask, su, sv);
                        let coverage = pert_ui_scene::MaskBlend::apply_contrast(raw, *contrast_k);
                        tint.map(|channel| channel * coverage)
                    }
                    Source::Image(image, sampling) => {
                        let center_x = (column as f64 + 0.5) / self.scale_x;
                        let u = ((center_x - x) / w) as f32;
                        let [su, sv] = turn.source(u, v);
                        let texel = sample_image(image, *sampling, su, sv);
                        [
                            texel[0] * tint[0],
                            texel[1] * tint[1],
                            texel[2] * tint[2],
                            texel[3] * tint[3],
                        ]
                    }
                    Source::ExternalTexture(snapshot, sampling, alpha) => {
                        let center_x = (column as f64 + 0.5) / self.scale_x;
                        let u = ((center_x - x) / w) as f32;
                        let [su, sv] = turn.source(u, v);
                        let texel = sample_external_texture(snapshot, *sampling, *alpha, su, sv);
                        [
                            texel[0] * tint[0],
                            texel[1] * tint[1],
                            texel[2] * tint[2],
                            texel[3] * tint[3],
                        ]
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
                let row = y as usize;
                let x0 = x_start as usize;
                let x1 = x0 + coverages.len();
                let c_start = x0.max(self.origin[0]);
                let c_end = x1.min(self.origin[0] + self.width);
                if c_end <= c_start {
                    return;
                }
                let coverages = &coverages[c_start - x0..c_end - x0];
                let start = ((row - self.origin[1]) * self.width + (c_start - self.origin[0])) * 4;
                let pixels = &mut self.pixels[start..start + coverages.len() * 4];
                for (pixel, &cov) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(coverages) {
                    if cov <= 0.0 {
                        continue;
                    }
                    let source = color.map(|channel| channel * cov);
                    if source[3] <= 0.0 && source[..3].iter().all(|channel| *channel <= 0.0) {
                        continue;
                    }
                    let stored = *pixel;
                    let result = match memo {
                        Some(Blend {
                            stored: before,
                            source: with,
                            result,
                        }) if before == stored && with == source => result,
                        _ => {
                            let result = blended(stored, source);
                            memo = Some(Blend {
                                stored,
                                source,
                                result,
                            });
                            result
                        }
                    };
                    *pixel = result;
                }
            });
        } else {
            for y in cy0..cy1 {
                let row = y as usize;
                let in_solid_row = solid.is_some_and(|[_, sy0, _, sy1]| y >= sy0 && y < sy1);
                for x in cx0..cx1 {
                    if in_solid_row && solid.is_some_and(|[sx0, _, sx1, _]| x >= sx0 && x < sx1) {
                        continue;
                    }
                    let cov = shadow.coverage(x, y);
                    if cov <= 0.0 {
                        continue;
                    }
                    let source = color.map(|channel| channel * cov);
                    self.blend_at(x as usize, row, source);
                }
            }
        }
    }

    /// Source-over of linear premultiplied `source` onto frame pixel `(x, y)`
    /// if inside this frame/band.
    pub(crate) fn blend_at(&mut self, x: usize, y: usize, source: [f32; 4]) {
        if x < self.origin[0]
            || x >= self.origin[0] + self.width
            || y < self.origin[1]
            || y >= self.origin[1] + self.height
        {
            return;
        }
        self.blend(
            (y - self.origin[1]) * self.width + (x - self.origin[0]),
            source,
        );
    }

    /// Source-over of linear premultiplied `source` onto one stored pixel.
    fn blend(&mut self, pixel: usize, source: [f32; 4]) {
        if source[3] <= 0.0 && source[..3].iter().all(|channel| *channel <= 0.0) {
            return;
        }
        let stored = &mut self.pixels[pixel * 4..pixel * 4 + 4];
        let result = blended([stored[0], stored[1], stored[2], stored[3]], source);
        stored.copy_from_slice(&result);
    }
}
