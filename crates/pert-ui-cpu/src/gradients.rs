//! Shape paints that vary across the frame. Solid-only shapes retain their run path.
use super::*;
use pert_ui_scene::{Gradient, GradientGeometry, GradientId, GradientMapping, SceneError};
use pert_ui_scene::{Inner, ShapeParameters};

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

const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Opaque<'a> {
    gradient: &'a Gradient,
    params: GradientMapping,
}

impl<'a> Opaque<'a> {
    fn new(scene: &'a DisplayList, fill: ShapePaint) -> Option<Self> {
        let ShapePaint::Gradient(id, params) = fill else {
            return None;
        };
        let gradient = &scene.gradients()[id.index()];
        gradient
            .stops()
            .iter()
            .all(|(_, c)| c.alpha() == 1.)
            .then_some(Self { gradient, params })
    }

    fn write(self, dst: &mut [u8], x: u32, y: u32) {
        for (x, pixel) in (x..).zip(dst.as_chunks_mut::<4>().0) {
            *pixel = self
                .gradient
                .sample_opaque_srgba8(self.params, x, y)
                .unwrap_or_else(|| encoded(self.gradient.sample(self.params, x, y)));
        }
    }

    // Axis-aligned ramps repeat every eight pixels along the other axis.
    fn tile(self, [left, top, right, bottom]: [u32; 4]) -> Option<[u32; 2]> {
        if !matches!(self.gradient.geometry(), GradientGeometry::Linear { .. }) {
            return None;
        }
        let [dx, dy, ..] = self.params.parameters();
        let size = match (dx, dy) {
            (_, 0.) => [right - left, (bottom - top).min(8)],
            (0., _) => [(right - left).min(8), bottom - top],
            _ => return None,
        };
        (size[0] as usize * size[1] as usize * 4 <= MAX_BYTES).then_some(size)
    }
}

// A solid box can itself consist entirely of border.
fn interior(shape: &PreparedShape) -> Option<[u32; 4]> {
    if matches!(
        shape.parameters(),
        ShapeParameters::Rect {
            inner: Inner::Filled,
            ..
        }
    ) {
        return None;
    }
    shape.solid_box()
}

/// Estimate saved samples. A horizontal or vertical panel already repeats
/// its tile within one draw, so its full area would overstate the benefit.
pub(super) fn cache_area(
    scene: &DisplayList,
    shape: &PreparedShape,
    fill: ShapePaint,
) -> Option<usize> {
    let opaque = Opaque::new(scene, fill)?;
    if !matches!(opaque.gradient.geometry(), GradientGeometry::Linear { .. }) {
        return None;
    }
    let [left, top, right, bottom] = interior(shape)?;
    let area = (right - left) as usize * (bottom - top) as usize;
    let [x, y, end_x, end_y] = shape.span();
    let bytes = (end_x - x) as usize * (end_y - y) as usize * 4;
    if bytes < 64 * 1024 {
        return None;
    }
    match opaque.tile(shape.span()) {
        Some([w, h]) => Some(area.min(w as usize * h as usize)),
        None => (bytes <= MAX_BYTES).then_some(area),
    }
}

#[derive(Default)]
pub(super) struct FillCache {
    key: Option<(PreparedShape, Gradient, GradientMapping)>,
    pixels: Vec<u8>,
}

struct Runs<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
    record: bool,
}

impl FillCache {
    // IDs are scene-local. The prepared shape determines exactly which runs
    // are populated, including clipping and the frame coordinates for dither.
    fn prepare(
        &mut self,
        shape: &PreparedShape,
        opaque: Opaque<'_>,
        span: [u32; 4],
    ) -> Option<Runs<'_>> {
        let hit = self.key.as_ref().is_some_and(|(old, gradient, mapping)| {
            old == shape && *mapping == opaque.params && gradient == opaque.gradient
        });
        let [left, top, right, bottom] = span;
        let tile = opaque.tile(span);
        let [width, height] = tile
            .unwrap_or([right - left, bottom - top])
            .map(|v| v as usize);
        if !hit {
            let bytes = width * height * 4;
            self.key = None;
            if self.pixels.capacity() > bytes * 2 {
                self.pixels = Vec::new();
            }
            if bytes > self.pixels.len() {
                self.pixels
                    .try_reserve_exact(bytes - self.pixels.len())
                    .ok()?;
            }
            self.pixels.resize(bytes, 0);
            if tile.is_some() {
                for (y, row) in (top..).zip(self.pixels.chunks_exact_mut(width * 4)) {
                    opaque.write(row, left, y);
                }
            }
            self.key = Some((*shape, opaque.gradient.clone(), opaque.params));
        }
        Some(Runs {
            pixels: &mut self.pixels,
            width,
            height,
            record: !hit && tile.is_none(),
        })
    }
}

impl Runs<'_> {
    fn draw(
        &mut self,
        dst: &mut [u8],
        [x, y]: [u32; 2],
        [left, top, ..]: [u32; 4],
        opaque: Opaque<'_>,
    ) {
        let row = (y - top) as usize % self.height * self.width * 4;
        let col = (x - left) as usize % self.width * 4;
        let saved = &mut self.pixels[row..row + self.width * 4];
        if col + dst.len() <= saved.len() {
            let run = &mut saved[col..col + dst.len()];
            if self.record {
                opaque.write(run, x, y);
            }
            dst.copy_from_slice(run);
        } else {
            // A vertical ramp repeats a short row, starting at the run's phase.
            let first = saved.len() - col;
            dst[..first].copy_from_slice(&saved[col..]);
            for chunk in dst[first..].chunks_mut(saved.len()) {
                chunk.copy_from_slice(&saved[..chunk.len()]);
            }
        }
    }
}

impl Frame {
    pub(super) fn draw_gradient_shape(
        &mut self,
        scene: &DisplayList,
        shape: &PreparedShape,
        fill: ShapePaint,
        border: ShapePaint,
        cache: Option<&mut FillCache>,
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
        let opaque = Opaque::new(scene, fill);
        let mut scratch = FillCache::default();
        let mut cached = opaque.and_then(|paint| {
            let cache = match cache {
                Some(cache) => {
                    debug_assert_eq!(clipped, span);
                    cache
                }
                None if paint.tile(clipped).is_some() && interior(shape).is_some() => &mut scratch,
                None => return None,
            };
            cache.prepare(shape, paint, clipped)
        });
        // Only antialiased edges need individual samples unless the border
        // itself lets the fill show through.
        let mut fill = match opaque {
            Some(paint)
                if !border.visible() || matches!(border, ShapePaint::Solid(c) if c[3] == 1.) =>
            {
                Samples::Direct(paint.gradient, paint.params)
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
            if outer == 1.
                && band == 1.
                && let Samples::Solid(color) = &border
                && color[3] == 1.
            {
                self.fill_run(y as usize, start as usize..end as usize, *color, &mut None);
                return;
            }
            if outer == 1.
                && band == 0.
                && let Some(paint) = opaque
            {
                let pos = ((y - band_y0) as usize * self.width + (start - band_x0) as usize) * 4;
                let dst = &mut self.pixels[pos..pos + (end - start) as usize * 4];
                if let Some(runs) = &mut cached {
                    runs.draw(dst, [start, y], clipped, paint);
                } else {
                    paint.write(dst, start, y);
                }
                return;
            }
            for x in start..end {
                let b = border.at(x, y);
                let inside = outer - b[3] * band;
                let source = if inside == 0. {
                    b.map(|v| v * band)
                } else {
                    let f = fill.at(x, y);
                    std::array::from_fn(|i| b[i] * band + f[i] * inside)
                };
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

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui_scene::{Border, Length, Point, Rect, Shape, ShapeGeometry, Viewport};

    #[test]
    fn retained_fill_prefers_saved_samples_over_outer_area()
    -> Result<(), Box<dyn std::error::Error>> {
        let viewport = Viewport::new(320., 256., 1.)?;
        let mut scene = DisplayList::new(viewport, Color::WHITE);
        let gradient = Gradient::linear(
            Point::default(),
            Point::new(144., 128.)?,
            [(0., Color::WHITE), (1., Color::from_srgb8(12, 34, 56, 255))],
        )?;
        let fill = Some(Paint::Gradient(scene.intern_gradient(&gradient)));
        let panel = |size| -> Result<_, Box<dyn std::error::Error>> {
            Ok(ShapeGeometry::Rect {
                rect: Rect::new(0., 0., size, size)?,
                shape: Shape::RECTANGLE,
            })
        };
        scene.push(DrawCommand::draw_shape(
            panel(256.)?,
            fill,
            Some(Border::new(Length::from(128), Paint::Solid(Color::WHITE))),
            None,
        ));
        let horizontal =
            Gradient::linear(Point::default(), Point::new(220., 0.)?, gradient.stops())?;
        let stripe = Paint::Gradient(scene.intern_gradient(&horizontal));
        scene.push(DrawCommand::draw_shape(
            panel(220.)?,
            Some(stripe),
            None,
            None,
        ));
        scene.push(DrawCommand::draw_shape(panel(160.)?, fill, None, None));
        let mut renderer = CpuRenderer::new();
        let first = renderer.render(&scene)?;
        assert_eq!(
            renderer.gradient.key.as_ref().unwrap().0.solid_box(),
            Some([0, 0, 160, 160])
        );
        // A sentinel in a fully covered run proves that the next render
        // reads the retained bytes rather than recomputing the same color.
        renderer.gradient.pixels[0] ^= 1;
        let second = renderer.render(&scene)?;
        assert_eq!(first.pixels()[0] ^ 1, second.pixels()[0]);
        scene.commands_mut().truncate(2);
        renderer.render(&scene)?;
        assert_eq!(renderer.gradient.key.as_ref().unwrap().1, horizontal);
        assert!(renderer.gradient.pixels.capacity() < 64 * 1024);
        scene.commands_mut().truncate(1);
        renderer.render(&scene)?;
        assert_eq!(renderer.gradient.pixels.capacity(), 0);
        assert!(renderer.gradient.key.is_none());
        Ok(())
    }

    #[test]
    fn opaque_bytes_match_linear_sampling_at_seams_and_hard_stops()
    -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui_scene::{GradientExtend, GradientSpace};
        let frame = FrameMapping::new(256, 32, Viewport::new(256., 32., 1.)?)?;
        let dark = Color::from_srgb8(4, 17, 47, 255);
        let light = Color::from_srgb8(245, 220, 193, 255);
        let ramp = Gradient::linear(
            Point::new(0.5, 0.5)?,
            Point::new(32.5, 16.5)?,
            [(0., dark), (0.5, light), (0.5, dark), (1., Color::WHITE)],
        )?;
        for space in [
            GradientSpace::Oklab,
            GradientSpace::Linear,
            GradientSpace::Srgb,
        ] {
            for extend in [
                GradientExtend::Pad,
                GradientExtend::Repeat,
                GradientExtend::Reflect,
            ] {
                let ramp = ramp.clone().with_space(space).with_extend(extend);
                let params = ramp.prepare(&frame)?;
                for y in 0..32 {
                    for x in 0..256 {
                        assert_eq!(
                            ramp.sample_opaque_srgba8(params, x, y),
                            Some(encoded(ramp.sample(params, x, y)))
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
