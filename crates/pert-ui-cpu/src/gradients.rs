//! Shape paints that vary across the frame. Solid-only shapes retain their run path.
use super::*;
use pert_ui_scene::{Gradient, GradientGeometry, GradientId, GradientMapping, SceneError};

#[derive(Clone, Copy)]
pub(super) enum ShapePaint {
    Solid([f32; 4]),
    Gradient(GradientId, GradientMapping),
}
impl ShapePaint {
    pub(super) fn new(
        scene: &DisplayList,
        paint: Option<pert_ui_scene::RecordedPaint>,
        mapping: &FrameMapping,
    ) -> Result<Self, CpuRenderError> {
        Ok(match paint {
            None => Self::Solid([0.; 4]),
            Some(Paint::Solid(color)) => Self::Solid(premultiplied(color)),
            Some(Paint::Gradient(id)) => match scene
                .gradient(id)
                .ok_or(CpuRenderError::InvalidReference)?
                .prepare_paint(mapping)
                .map_err(SceneError::from)?
            {
                pert_ui_scene::PreparedPaint::Gradient(params) => Self::Gradient(id, params),
                pert_ui_scene::PreparedPaint::Solid(color) => Self::Solid(premultiplied(color)),
            },
            _ => return Err(CpuRenderError::Unsupported),
        })
    }
    pub(super) fn visible(self) -> bool {
        !matches!(self,Self::Solid(c) if c[3]==0.)
    }
}
pub(super) enum Samples<'a> {
    Solid([f32; 4]),
    Direct(&'a Gradient, GradientMapping),
    Rows {
        pixels: Vec<[f32; 4]>,
        left: u32,
        top: u32,
        width: usize,
    },
    Columns {
        gradient: &'a Gradient,
        params: GradientMapping,
        row: Option<u32>,
        colors: [[f32; 4]; 8],
    },
}
impl<'a> Samples<'a> {
    pub(super) fn new(
        scene: &'a DisplayList,
        paint: ShapePaint,
        [left, top, right, bottom]: [u32; 4],
    ) -> Self {
        match paint {
            ShapePaint::Solid(c) => Self::Solid(c),
            ShapePaint::Gradient(id, params) => {
                let gradient = &scene.gradients()[id.index()];
                let is_linear = matches!(gradient.geometry(), GradientGeometry::Linear { .. });
                if is_linear && params.coefficients()[3] == 0. {
                    let pixels = (top..bottom.min(top.saturating_add(8)))
                        .flat_map(|y| (left..right).map(move |x| gradient.sample(params, x, y)))
                        .collect();
                    Self::Rows {
                        pixels,
                        left,
                        top,
                        width: (right - left) as usize,
                    }
                } else if is_linear && params.coefficients()[2] == 0. {
                    Self::Columns {
                        gradient,
                        params,
                        row: None,
                        colors: [[0.; 4]; 8],
                    }
                } else {
                    Self::Direct(gradient, params)
                }
            }
        }
    }
    pub(super) fn at(&mut self, x: u32, y: u32) -> [f32; 4] {
        match self {
            Self::Solid(c) => *c,
            Self::Direct(g, p) => g.sample(*p, x, y),
            Self::Rows {
                pixels,
                left,
                top,
                width,
            } => pixels[((y - *top) % 8) as usize * *width + (x - *left) as usize],
            Self::Columns {
                gradient,
                params,
                row,
                colors,
            } => {
                if *row != Some(y) {
                    *colors = std::array::from_fn(|x| gradient.sample(*params, x as u32, y));
                    *row = Some(y);
                }
                colors[(x % 8) as usize]
            }
        }
    }
}
/// Pick a single large panel outside isolated layers. Smaller controls should
/// neither evict the panel nor pay for retaining their pixels.
pub(super) fn cache_size(
    scene: &DisplayList,
    shape: &PreparedShape,
    fill: ShapePaint,
) -> Option<usize> {
    let ShapePaint::Gradient(id, _) = fill else {
        return None;
    };
    let [left, top, right, bottom] = shape.span();
    let bytes = (right - left) as usize * (bottom - top) as usize * 4;
    let gradient = &scene.gradients()[id.index()];
    ((64 * 1024..=8 * 1024 * 1024).contains(&bytes)
        && matches!(gradient.geometry(), GradientGeometry::Linear { .. })
        && gradient.stops().iter().all(|(_, c)| c.alpha() == 1.)
        && shape.solid_box().is_some())
    .then_some(bytes)
}

#[derive(Default)]
pub(super) struct FillCache {
    key: Option<(PreparedShape, Gradient, GradientMapping)>,
    pixels: Vec<u8>,
}

impl FillCache {
    // The prepared shape determines exactly which runs are populated, including
    // clipping and the frame coordinates used for dither. IDs are scene-local.
    fn prepare(
        &mut self,
        bytes: usize,
        shape: &PreparedShape,
        gradient: &Gradient,
        params: GradientMapping,
    ) -> Option<bool> {
        if let Some((old_shape, old_gradient, old_params)) = &self.key
            && old_shape == shape
            && *old_params == params
            && old_gradient == gradient
        {
            return Some(true);
        }
        self.pixels.clear();
        self.key = None;
        self.pixels.try_reserve_exact(bytes).ok()?;
        self.pixels.resize(bytes, 0);
        self.key = Some((*shape, gradient.clone(), params));
        Some(false)
    }
}

impl Frame {
    pub(super) fn draw_gradient_shape(
        &mut self,
        scene: &DisplayList,
        shape: &PreparedShape,
        fill: ShapePaint,
        border: ShapePaint,
        cache: Option<(usize, &mut FillCache)>,
    ) {
        let span = shape.span();
        let band_x0 = self.origin[0] as u32;
        let band_y0 = self.origin[1] as u32;
        let band_x1 = (self.origin[0] + self.width) as u32;
        let band_y1 = (self.origin[1] + self.height) as u32;
        let clipped = [
            span[0].max(band_x0),
            span[1].max(band_y0),
            span[2].min(band_x1),
            span[3].min(band_y1),
        ];
        if clipped[2] <= clipped[0] || clipped[3] <= clipped[1] {
            return;
        }
        let mut cached = cache.and_then(|(bytes, cache)| {
            let ShapePaint::Gradient(id, params) = fill else {
                return None;
            };
            let hit = cache.prepare(bytes, shape, &scene.gradients()[id.index()], params)?;
            Some((&mut cache.pixels, hit))
        });
        // On a hit only the edges need samples. Avoid rebuilding eight
        // complete rows for a horizontal gradient.
        let mut fill = match (&cached, fill) {
            (Some((_, true)), ShapePaint::Gradient(id, params)) => {
                Samples::Direct(&scene.gradients()[id.index()], params)
            }
            _ => Samples::new(scene, fill, clipped),
        };
        let mut border = Samples::new(scene, border, clipped);
        runs::for_each_in_rows(shape, band_y0..band_y1, |y, columns, coverage| {
            let start = columns.start.max(band_x0);
            let end = columns.end.min(band_x1);
            if end <= start {
                return;
            }
            let (outer, band) = (coverage.outer(), coverage.border());
            // Only a fully covered opaque fill replaces the destination
            // independently of the background and border.
            if outer == 1.
                && band == 0.
                && let Some((pixels, hit)) = &mut cached
            {
                let offset = ((y - span[1]) * (span[2] - span[0]) + start - span[0]) as usize * 4;
                let len = (end - start) as usize * 4;
                let saved = &mut pixels[offset..offset + len];
                let pos = (y as usize * self.width + start as usize) * 4;
                let dst = &mut self.pixels[pos..pos + len];
                if !*hit {
                    for (x, pixel) in (start..end).zip(saved.as_chunks_mut::<4>().0) {
                        *pixel = encoded(fill.at(x, y));
                    }
                }
                dst.copy_from_slice(saved);
                return;
            }
            for x in start..end {
                let f = fill.at(x, y);
                let b = border.at(x, y);
                let inside = outer - b[3] * band;
                let source = std::array::from_fn(|i| b[i] * band + f[i] * inside);
                self.blend_at(x as usize, y as usize, source);
            }
        });
    }

    pub(super) fn draw_gradient_stroke(
        &mut self,
        scene: &DisplayList,
        stroke: &PreparedStroke,
        id: GradientId,
        params: GradientMapping,
    ) {
        let span = stroke.span();
        let band_x0 = self.origin[0] as u32;
        let band_y0 = self.origin[1] as u32;
        let band_x1 = (self.origin[0] + self.width) as u32;
        let band_y1 = (self.origin[1] + self.height) as u32;
        let clipped = [
            span[0].max(band_x0),
            span[1].max(band_y0),
            span[2].min(band_x1),
            span[3].min(band_y1),
        ];
        if clipped[2] <= clipped[0] || clipped[3] <= clipped[1] {
            return;
        }
        let mut samples = Samples::new(scene, ShapePaint::Gradient(id, params), clipped);
        if span[0] >= band_x0 && span[1] >= band_y0 && span[2] <= band_x1 && span[3] <= band_y1 {
            stroke.for_each_covered(|column, row, coverage| {
                let source = samples.at(column, row).map(|channel| channel * coverage);
                self.blend_at(column as usize, row as usize, source);
            });
        } else {
            for [tx0, ty0, tx1, ty1] in stroke.tiles() {
                let cx0 = tx0.max(band_x0);
                let cy0 = ty0.max(band_y0);
                let cx1 = tx1.min(band_x1);
                let cy1 = ty1.min(band_y1);
                if cx1 <= cx0 || cy1 <= cy0 {
                    continue;
                }
                for row in cy0..cy1 {
                    for column in cx0..cx1 {
                        let coverage = stroke.coverage(column, row).coverage();
                        if coverage > 0.0 {
                            let source = samples.at(column, row).map(|channel| channel * coverage);
                            self.blend_at(column as usize, row as usize, source);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_gradient_mask(
        &mut self,
        scene: &DisplayList,
        mask: &MaskImage,
        rect: pert_ui_scene::Rect,
        clip: Option<pert_ui_scene::Rect>,
        turn: QuarterTurn,
        blend: pert_ui_scene::MaskBlend,
        id: GradientId,
        params: GradientMapping,
    ) {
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
            return;
        }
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
            return;
        }
        let mut samples = Samples::new(
            scene,
            ShapePaint::Gradient(id, params),
            [
                columns.start as u32,
                rows.start as u32,
                columns.end as u32,
                rows.end as u32,
            ],
        );
        let is_text = matches!(blend, pert_ui_scene::MaskBlend::Text);
        for row in rows {
            let center_y = (row as f64 + 0.5) / self.scale_y;
            let v = ((center_y - y) / h) as f32;
            for column in columns.clone() {
                let mut source = samples.at(column as u32, row as u32);
                if source[3] <= 0.0 {
                    continue;
                }
                let center_x = (column as f64 + 0.5) / self.scale_x;
                let u = ((center_x - x) / w) as f32;
                let [su, sv] = turn.source(u, v);
                let raw = sample_mask(mask, su, sv);
                let coverage = if is_text {
                    let a = source[3];
                    let straight = Color::from_linear(
                        (source[0] / a).clamp(0.0, 1.0),
                        (source[1] / a).clamp(0.0, 1.0),
                        (source[2] / a).clamp(0.0, 1.0),
                        a.clamp(0.0, 1.0),
                    );
                    match straight {
                        Ok(color) => {
                            let k = pert_ui_scene::MaskBlend::Text.contrast_factor(color);
                            pert_ui_scene::MaskBlend::apply_contrast(raw, k)
                        }
                        Err(_) => raw,
                    }
                } else if blend == pert_ui_scene::MaskBlend::Squared {
                    raw * raw
                } else {
                    raw
                };
                for channel in &mut source {
                    *channel *= coverage;
                }
                self.blend_at(column, row, source);
            }
        }
    }
}
