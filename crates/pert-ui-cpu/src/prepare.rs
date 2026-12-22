//! Checks and prepares commands before any pixel is written.

use crate::{CpuRenderError, blend::premultiplied, gradients::ShapePaint};
use pert_ui_scene::{
    DisplayList, DrawCommand, FrameMapping, ImageSampling, Opacity, PreparedShadow, PreparedShape,
    PreparedStroke,
};

/// A shape ready to draw with its premultiplied fill and border paints, or
/// `None` for one that draws nothing.
pub(crate) type Shape = Option<(PreparedShape, ShapePaint, ShapePaint)>;

/// A shadow ready to draw with its premultiplied linear color, or `None` for
/// one that draws nothing.
type ShadowOp = Option<(PreparedShadow, [f32; 4])>;

/// A stroke ready to draw with its paint, or `None` for one that draws nothing.
pub(crate) type Stroke = Option<(PreparedStroke, ShapePaint)>;

pub(crate) struct PreparedLayer {
    pub(crate) span: Option<[u32; 4]>,
    pub(crate) clip: Option<PreparedShape>,
    pub(crate) opacity: Opacity,
}

pub(crate) enum PreparedOp {
    Shape(Shape),
    Shadow(ShadowOp),
    Stroke(Stroke),
    PushLayer {
        pop_index: usize,
        layer: PreparedLayer,
    },
    PopLayer,
    Other,
}

pub(crate) enum Checked {
    Other,
    Shape(Shape),
    Shadow(ShadowOp),
    PushLayer {
        bounds: pert_ui_scene::Rect,
        clip: Option<PreparedShape>,
        clip_empty: bool,
        opacity: Opacity,
    },
    PopLayer,
}

pub(crate) fn intersect_spans(a: [u32; 4], b: [u32; 4]) -> Option<[u32; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = a[2].min(b[2]);
    let y1 = a[3].min(b[3]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

pub(crate) fn layer_rect_span(
    bounds: pert_ui_scene::Rect,
    sx: f64,
    sy: f64,
    width: u32,
    height: u32,
) -> Option<[u32; 4]> {
    let [x, y, w, h] = bounds.values().map(f64::from);
    let x0 = (x * sx - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
    let x1 = ((x + w) * sx - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
    let y0 = (y * sy - 0.5).ceil().clamp(0.0, f64::from(height)) as u32;
    let y1 = ((y + h) * sy - 0.5).ceil().clamp(0.0, f64::from(height)) as u32;
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// Rejects a command this renderer cannot draw or whose resource is missing.
/// Prepares `DrawShape` and `DrawShadow` commands up front so any refusal
/// happens before pixels are written.
pub(crate) fn check(
    scene: &DisplayList,
    command: &DrawCommand,
    mapping: &FrameMapping,
) -> Result<Checked, CpuRenderError> {
    match command {
        DrawCommand::FillRect { .. } => Ok(()),
        DrawCommand::DrawShape {
            geometry,
            fill,
            border,
            clip,
            ..
        } => {
            let fill = ShapePaint::new(scene, *fill, mapping)?;
            let paint = ShapePaint::new(scene, border.map(|b| b.paint()), mapping)?;
            let shape = PreparedShape::new(geometry, border.as_ref(), *clip, mapping)?;
            let visible = fill.visible() || paint.visible();
            return Ok(Checked::Shape(
                shape.filter(|_| visible).map(|shape| (shape, fill, paint)),
            ));
        }
        DrawCommand::DrawShadow {
            caster,
            shadow,
            color,
            clip,
            ..
        } => {
            match *caster {
                pert_ui_scene::ShadowCaster::Shape { rect, shape, .. }
                | pert_ui_scene::ShadowCaster::InnerShape { rect, shape, .. } => {
                    if color.alpha() == 0.0 {
                        return Ok(Checked::Shadow(None));
                    }
                    let prepare =
                        if matches!(caster, pert_ui_scene::ShadowCaster::InnerShape { .. }) {
                            PreparedShadow::inner
                        } else {
                            PreparedShadow::new
                        };
                    let prepared = prepare(rect, shape, *shadow, *clip, mapping)?;
                    return Ok(Checked::Shadow(
                        prepared.map(|prepared| (prepared, premultiplied(*color))),
                    ));
                }
                // Lowered to masks with the vectors; here only checked.
                pert_ui_scene::ShadowCaster::Mask { mask, .. } => {
                    scene.mask(mask).ok_or(CpuRenderError::InvalidReference)?;
                }
                pert_ui_scene::ShadowCaster::Vector { vector, .. } => {
                    scene
                        .vector(vector)
                        .ok_or(CpuRenderError::InvalidReference)?;
                }
                _ => return Err(CpuRenderError::Unsupported),
            }
            Ok(())
        }
        DrawCommand::DrawMask {
            mask, paint, blend, ..
        } => {
            scene.mask(*mask).ok_or(CpuRenderError::InvalidReference)?;
            ShapePaint::new(scene, Some(*paint), mapping)?;
            match blend {
                pert_ui_scene::MaskBlend::Linear
                | pert_ui_scene::MaskBlend::Text
                | pert_ui_scene::MaskBlend::Squared => Ok(()),
                _ => Err(CpuRenderError::Unsupported),
            }
        }
        DrawCommand::DrawImage {
            image, sampling, ..
        } => {
            scene
                .image(*image)
                .ok_or(CpuRenderError::InvalidReference)?;
            match sampling {
                ImageSampling::Linear | ImageSampling::Nearest => Ok(()),
                _ => Err(CpuRenderError::Unsupported),
            }
        }
        DrawCommand::DrawVector { vector, paint, .. } => {
            scene
                .vector(*vector)
                .ok_or(CpuRenderError::InvalidReference)?;
            ShapePaint::new(scene, Some(*paint), mapping)?;
            Ok(())
        }
        DrawCommand::PushLayer {
            bounds,
            clip,
            opacity,
            ..
        } => {
            let (prepared, clip_empty) = match clip {
                Some(layer_clip) => {
                    let prepared = PreparedShape::new(
                        &layer_clip.as_geometry(),
                        None,
                        Some(*bounds),
                        mapping,
                    )?;
                    let empty = prepared.is_none();
                    (prepared, empty)
                }
                None => (None, false),
            };
            return Ok(Checked::PushLayer {
                bounds: *bounds,
                clip: prepared,
                clip_empty,
                opacity: *opacity,
            });
        }
        DrawCommand::PopLayer => return Ok(Checked::PopLayer),
        _ => Err(CpuRenderError::Unsupported),
    }
    .map(|()| Checked::Other)
}
