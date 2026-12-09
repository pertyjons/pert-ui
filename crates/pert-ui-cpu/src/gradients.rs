//! Shape paints that vary across the frame. Solid-only shapes retain their run path.
use super::*;
use pert_ui_runtime::{Gradient, GradientGeometry, GradientId, GradientMapping};

#[derive(Clone, Copy)]
pub(super) enum ShapePaint {
    Solid([f32; 4]),
    Gradient(GradientId, GradientMapping),
}
impl ShapePaint {
    pub(super) fn new(
        scene: &DisplayList,
        paint: Option<pert_ui_runtime::RecordedPaint>,
        mapping: &FrameMapping,
    ) -> Result<Self, CpuRenderError> {
        Ok(match paint {
            None => Self::Solid([0.; 4]),
            Some(Paint::Solid(color)) => Self::Solid(premultiplied(color)),
            Some(Paint::Gradient(id)) => match scene
                .gradient(id)
                .ok_or(CpuRenderError::InvalidReference)?
                .prepare_paint(mapping)
                .map_err(DrawError::from)?
            {
                pert_ui_runtime::PreparedPaint::Gradient(params) => Self::Gradient(id, params),
                pert_ui_runtime::PreparedPaint::Solid(color) => Self::Solid(premultiplied(color)),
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
impl Frame {
    pub(super) fn draw_gradient_shape(
        &mut self,
        scene: &DisplayList,
        shape: &PreparedShape,
        fill: ShapePaint,
        border: ShapePaint,
    ) {
        let span = shape.span();
        let mut fill = Samples::new(scene, fill, span);
        let mut border = Samples::new(scene, border, span);
        runs::for_each(shape, |y, columns, coverage| {
            let (outer, band) = (coverage.outer(), coverage.border());
            for x in columns {
                let f = fill.at(x, y);
                let b = border.at(x, y);
                let inside = outer - b[3] * band;
                let source = std::array::from_fn(|i| b[i] * band + f[i] * inside);
                self.blend(y as usize * self.width + x as usize, source);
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
        let mut samples = Samples::new(scene, ShapePaint::Gradient(id, params), stroke.span());
        stroke.for_each_covered(|column, row, coverage| {
            let source = samples.at(column, row).map(|channel| channel * coverage);
            self.blend(row as usize * self.width + column as usize, source);
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_gradient_mask(
        &mut self,
        scene: &DisplayList,
        mask: &MaskImage,
        rect: pert_ui_runtime::Rect,
        clip: Option<pert_ui_runtime::Rect>,
        turn: QuarterTurn,
        blend: pert_ui_runtime::MaskBlend,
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
        let columns = span(left, right, self.scale_x, self.width);
        let rows = span(top, bottom, self.scale_y, self.height);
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
        let is_text = matches!(blend, pert_ui_runtime::MaskBlend::Text);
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
                            let k = pert_ui_runtime::MaskBlend::Text.contrast_factor(color);
                            pert_ui_runtime::MaskBlend::apply_contrast(raw, k)
                        }
                        Err(_) => raw,
                    }
                } else {
                    raw
                };
                for channel in &mut source {
                    *channel *= coverage;
                }
                self.blend(row * self.width + column, source);
            }
        }
    }
}
