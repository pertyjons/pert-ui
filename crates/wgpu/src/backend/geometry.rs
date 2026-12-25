//! Turns display-list commands into vertices and the batches that draw them.

use super::{layers, shadows, shapes, strokes, wgpu};
use crate::RenderError;
use pert_ui_scene::{
    DisplayList, DrawCommand, ExternalTextureAlpha, ExternalTextureId, ImageSampling, LimitError,
    MaskBlend, PhysicalExtent, QuarterTurn,
};

// What a run of vertices samples: nothing, a mask, an image, or an external
// texture with a filter and alpha mode.
// Indices refer to the prepared scene's deduplicated resource tables. A run of
// shapes is a range of records in the shape buffer instead of vertices. A
// stroke's vertices read the coverage page of the given index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Source {
    Fill,
    Shape,
    GradientShape,
    Shadow,
    Stroke(u32),
    GradientStroke(u32),
    Mask {
        index: usize,
        variant: MaskVariant,
    },
    Image {
        index: usize,
        filter: usize,
    },
    ExternalTexture {
        id: ExternalTextureId,
        filter: usize,
        alpha: ExternalTextureAlpha,
    },
    Layer(usize),
}

/// How a mask's coverage is shaped and painted, which selects its pipeline.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct MaskVariant {
    pub(crate) blend: MaskBlend,
    pub(crate) gradient: bool,
}

impl Source {
    // Whether a batch of this source counts shape records, not vertices.
    pub(crate) const fn counts_records(self) -> bool {
        matches!(self, Self::Shape | Self::GradientShape)
    }
    // Whether a batch of this source counts shadow records, not vertices.
    pub(crate) const fn counts_shadows(self) -> bool {
        matches!(self, Self::Shadow)
    }
}

/// Packs the four corner kinds of `boundary` into two bits each (0 square,
/// 1 round, 2 cut), clockwise from top-left, matching `shaders/sdf.wgsl`.
pub(crate) fn pack_corner_kinds(boundary: &pert_ui_scene::Boundary) -> Result<u32, RenderError> {
    let mut packed = 0u32;
    for (index, corner) in boundary.corners().iter().enumerate() {
        let kind = match corner.kind() {
            pert_ui_scene::CornerKind::Square => 0,
            pert_ui_scene::CornerKind::Round => 1,
            pert_ui_scene::CornerKind::Cut => 2,
            _ => {
                return Err(RenderError::UnsupportedGraphics(
                    "unknown corner kind".into(),
                ));
            }
        };
        packed |= kind << (2 * index);
    }
    Ok(packed)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Batch {
    pub(crate) range: std::ops::Range<u32>,
    pub(crate) source: Source,
}

/// Appends `batch` to `batches`, merging it with the previous batch when both
/// share the same source and contiguous range.
pub(crate) fn push_batch(batches: &mut Vec<Batch>, batch: Batch) {
    if let Some(last) = batches.last_mut()
        && last.source == batch.source
        && last.range.end == batch.range.start
    {
        last.range.end = batch.range.end;
    } else {
        batches.push(batch);
    }
}

// Whether the scene prepared last, for the frame mapping and target placement
// it was prepared for, is still what `scene` needs under `mapping` and `target`.
// Vertices and shape/shadow/layer records bake attachment placement, so an equal
// scene is prepared again when extent, attachment size or origin changes.
pub(crate) fn prepared_for(
    current: Option<&DisplayList>,
    current_mapping: Option<pert_ui_scene::FrameMapping>,
    current_target: Option<crate::TargetSpec>,
    scene: &DisplayList,
    mapping: Option<pert_ui_scene::FrameMapping>,
    target: crate::TargetSpec,
) -> bool {
    current == Some(scene) && current_mapping == mapping && current_target == Some(target)
}

// How `scene`'s logical coordinates map onto a frame of `extent`; `None`
// when either has no extent, where nothing is drawn.
pub(crate) fn frame_mapping(
    scene: &DisplayList,
    extent: PhysicalExtent,
) -> Option<pert_ui_scene::FrameMapping> {
    pert_ui_scene::FrameMapping::new(extent.width(), extent.height(), scene.viewport()).ok()
}

#[cfg(test)]
pub(crate) fn geometry(scene: &DisplayList) -> Result<(Vec<u8>, Vec<Batch>), RenderError> {
    let (mut bytes, mut batches) = (Vec::new(), Vec::new());
    let mapping = frame_mapping(scene, scene.viewport().frame_extent());
    geometry_commands(
        scene,
        scene.commands(),
        mapping.as_ref(),
        layers::TargetPlacement::root(mapping.as_ref()),
        &mut bytes,
        &mut Vec::new(),
        &mut Vec::new(),
        &mut batches,
        &mut None,
    )?;
    Ok((bytes, batches))
}
// Appends one quad, two triangles of 32-byte vertices.
/// Vertex attributes for 32-byte gradient quads carrying a flat `u32` gradient
/// index at byte offset 8 and `uv`/offset at byte offset 24.
pub(crate) const GRADIENT_QUAD_ATTRIBUTES: [wgpu::VertexAttribute; 3] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Uint32,
        offset: 8,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 24,
        shader_location: 2,
    },
];

pub(crate) fn push_quad(bytes: &mut Vec<u8>, vertices: [[f32; 8]; 6]) {
    let mut quad = [0; 6 * 32];
    let values = quad.as_chunks_mut::<4>().0.iter_mut();
    for (bytes, value) in values.zip(vertices.as_flattened()) {
        *bytes = value.to_ne_bytes();
    }
    bytes.extend_from_slice(&quad);
}

pub(crate) fn push_gradient_quad(
    bytes: &mut Vec<u8>,
    gradient_index: u32,
    vertices: [[f32; 4]; 6],
) {
    let mut quad = [0u8; 6 * 32];
    let index = gradient_index.to_ne_bytes();
    for (slot, [x, y, u, v]) in quad.as_chunks_mut::<32>().0.iter_mut().zip(vertices) {
        slot[0..4].copy_from_slice(&x.to_ne_bytes());
        slot[4..8].copy_from_slice(&y.to_ne_bytes());
        slot[8..12].copy_from_slice(&index);
        slot[24..28].copy_from_slice(&u.to_ne_bytes());
        slot[28..32].copy_from_slice(&v.to_ne_bytes());
    }
    bytes.extend_from_slice(&quad);
}
// Encodes `commands`: vertices appended to `bytes` for quads, and records
// appended to `records` for each shape, whose batch is a range of record
// indices counted from `records`' start, as any other batch's is of vertices
// from `bytes`' start. A stroke is prepared into `stroke`, which holds the
// last one: it has neither vertices nor a batch until the frame places it.
pub(crate) fn validate_command_gradients(
    scene: &DisplayList,
    command: &DrawCommand,
) -> Result<(), RenderError> {
    let check = |paint: pert_ui_scene::RecordedPaint| -> Result<(), RenderError> {
        if let pert_ui_scene::Paint::Gradient(id) = paint
            && scene.gradient(id).is_none()
        {
            return Err(RenderError::Graphics(
                "invalid scene gradient reference".into(),
            ));
        }
        Ok(())
    };
    match command {
        DrawCommand::DrawShape { fill, border, .. } => {
            if let Some(paint) = fill {
                check(*paint)?;
            }
            if let Some(border) = border {
                check(border.paint())?;
            }
        }
        DrawCommand::DrawMask { paint, .. } | DrawCommand::DrawVector { paint, .. } => {
            check(*paint)?;
        }
        _ => {}
    }
    Ok(())
}

/// Whether `paint` is a gradient outside its numeric range whose last stop,
/// drawn in its place, is transparent. The CPU renderer skips it as it does a
/// transparent color.
pub(crate) fn gradient_draws_nothing(
    scene: &DisplayList,
    paint: pert_ui_scene::RecordedPaint,
    mapping: &pert_ui_scene::FrameMapping,
) -> bool {
    let pert_ui_scene::Paint::Gradient(id) = paint else {
        return false;
    };
    scene.gradient(id).is_some_and(|gradient| {
        matches!(
            gradient.prepare_paint(mapping),
            Ok(pert_ui_scene::PreparedPaint::Solid(color)) if color.alpha() == 0.0
        )
    })
}

fn push_solid_box(
    solid_box: shapes::SolidBox,
    bytes: &mut Vec<u8>,
    batches: &mut Vec<Batch>,
) -> Result<(), LimitError> {
    let [l, t, r, b] = solid_box.ndc;
    let [red, green, blue, alpha] = solid_box.straight();
    let start = u32::try_from(bytes.len() / 32).map_err(|_| LimitError::VertexCount)?;
    let end = start.checked_add(6).ok_or(LimitError::VertexCount)?;
    push_quad(
        bytes,
        [[l, t], [l, b], [r, t], [r, t], [l, b], [r, b]]
            .map(|[x, y]| [x, y, red, green, blue, alpha, 0.0, 0.0]),
    );
    push_batch(
        batches,
        Batch {
            range: start..end,
            source: Source::Fill,
        },
    );
    Ok(())
}

/// Validates every [`DrawCommand::DrawExternalTexture`] in `scene` (including
/// inside skipped or zero-opacity layers) and returns all unique referenced
/// [`ExternalTextureId`]s in first-seen command order.
pub(crate) fn collect_external_textures(
    scene: &DisplayList,
) -> Result<Vec<ExternalTextureId>, RenderError> {
    let mut ids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for command in scene.commands() {
        if let DrawCommand::DrawExternalTexture {
            texture,
            sampling,
            alpha,
            ..
        } = *command
        {
            if !matches!(sampling, ImageSampling::Linear | ImageSampling::Nearest) {
                return Err(RenderError::UnsupportedGraphics(
                    "unknown image sampling mode".into(),
                ));
            }
            if !matches!(
                alpha,
                ExternalTextureAlpha::Premultiplied | ExternalTextureAlpha::Opaque
            ) {
                return Err(RenderError::UnsupportedGraphics(
                    "unknown external texture alpha mode".into(),
                ));
            }
            if seen.insert(texture) {
                ids.push(texture);
            }
        }
    }
    Ok(ids)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn geometry_commands(
    scene: &DisplayList,
    commands: &[DrawCommand],
    mapping: Option<&pert_ui_scene::FrameMapping>,
    target: layers::TargetPlacement,
    bytes: &mut Vec<u8>,
    records: &mut Vec<u8>,
    shadow_records: &mut Vec<u8>,
    batches: &mut Vec<Batch>,
    stroke: &mut Option<strokes::Encoded>,
) -> Result<(), RenderError> {
    let width = f64::from(scene.viewport().width());
    let height = f64::from(scene.viewport().height());
    if width == 0.0 || height == 0.0 {
        return Ok(());
    }
    let frame_size = mapping.map(|m| [m.frame_width(), m.frame_height()]);
    for command in commands {
        validate_command_gradients(scene, command)?;
        if let DrawCommand::DrawShape {
            geometry,
            fill,
            border,
            clip,
            ..
        } = command
        {
            // Without a frame mapping the frame has no extent to draw into.
            let start = u32::try_from(records.len() / shapes::RECORD_BYTES)
                .map_err(|_| LimitError::VertexCount)?;
            let (count, solid_box) = match mapping {
                Some(mapping) => {
                    shapes::append(geometry, *fill, *border, *clip, mapping, target, records)?
                }
                None => (0, None),
            };
            let source = if matches!(fill, Some(pert_ui_scene::Paint::Gradient(_)))
                || matches!(
                    border.map(|b| b.paint()),
                    Some(pert_ui_scene::Paint::Gradient(_))
                ) {
                Source::GradientShape
            } else {
                Source::Shape
            };
            if count > 0 {
                let end = start.checked_add(count).ok_or(LimitError::VertexCount)?;
                push_batch(
                    batches,
                    Batch {
                        range: start..end,
                        source,
                    },
                );
            }
            // A rectangle's solid box, one color, through the fill pipeline:
            // after its strips, which it does not overlap.
            if let Some(solid_box) = solid_box {
                push_solid_box(solid_box, bytes, batches)?;
            }
            continue;
        }
        if let DrawCommand::DrawShadow {
            caster,
            shadow,
            color,
            clip,
            ..
        } = *command
        {
            // Lowering turned every coverage shadow into masks.
            let (rect, shape, inner) = match caster {
                pert_ui_scene::ShadowCaster::Shape { rect, shape, .. } => (rect, shape, false),
                pert_ui_scene::ShadowCaster::InnerShape { rect, shape, .. } => (rect, shape, true),
                _ => {
                    return Err(RenderError::UnsupportedGraphics(
                        "unlowered coverage shadow".into(),
                    ));
                }
            };
            let start = u32::try_from(shadow_records.len() / shadows::RECORD_BYTES)
                .map_err(|_| LimitError::VertexCount)?;
            let (count, solid_box) = match mapping {
                Some(mapping) => shadows::append(
                    (rect, shape, shadow, inner),
                    color,
                    clip,
                    mapping,
                    target,
                    shadow_records,
                )?,
                None => (0, None),
            };
            if count > 0 {
                let end = start.checked_add(count).ok_or(LimitError::VertexCount)?;
                push_batch(
                    batches,
                    Batch {
                        range: start..end,
                        source: Source::Shadow,
                    },
                );
            }
            if let Some(solid_box) = solid_box {
                push_solid_box(solid_box, bytes, batches)?;
            }
            continue;
        }
        if let DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            paint,
            clip,
        } = *command
        {
            let vector = scene
                .vector(vector)
                .ok_or_else(|| RenderError::Graphics("invalid scene vector reference".into()))?;
            // Without a frame mapping the frame has no extent to draw into.
            if let Some(mapping) = mapping
                && !gradient_draws_nothing(scene, paint, mapping)
            {
                *stroke = strokes::encode(vector, origin, scale, paint, clip, mapping)?;
            }
            continue;
        }
        let (rect, paint, clip, source, turn) = match *command {
            DrawCommand::FillRect { rect, color } => (
                rect,
                pert_ui_scene::Paint::Solid(color),
                None,
                Source::Fill,
                QuarterTurn::None,
            ),
            DrawCommand::DrawMask {
                rect,
                paint,
                clip,
                mask,
                turn,
                blend,
            } => {
                scene
                    .mask(mask)
                    .ok_or_else(|| RenderError::Graphics("invalid scene mask reference".into()))?;
                if !matches!(
                    blend,
                    MaskBlend::Linear | MaskBlend::Text | MaskBlend::Squared
                ) {
                    return Err(RenderError::UnsupportedGraphics(
                        "unknown mask blend mode".into(),
                    ));
                }
                let gradient = match paint {
                    pert_ui_scene::Paint::Solid(_) => false,
                    pert_ui_scene::Paint::Gradient(_) => true,
                    _ => {
                        return Err(RenderError::UnsupportedGraphics(
                            "unknown mask paint".into(),
                        ));
                    }
                };
                let source = Source::Mask {
                    index: mask.index(),
                    variant: MaskVariant { blend, gradient },
                };
                (rect, paint, clip, source, turn)
            }
            DrawCommand::DrawImage {
                rect,
                image,
                tint,
                sampling,
                clip,
                turn,
            } => {
                scene
                    .image(image)
                    .ok_or_else(|| RenderError::Graphics("invalid scene image reference".into()))?;
                // Index into the image cache's filters, in `textures::IMAGES` order.
                let filter = match sampling {
                    ImageSampling::Linear => 0,
                    ImageSampling::Nearest => 1,
                    _ => {
                        return Err(RenderError::UnsupportedGraphics(
                            "unknown image sampling mode".into(),
                        ));
                    }
                };
                let source = Source::Image {
                    index: image.index(),
                    filter,
                };
                (rect, pert_ui_scene::Paint::Solid(tint), clip, source, turn)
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
                let filter = match sampling {
                    ImageSampling::Linear => 0,
                    ImageSampling::Nearest => 1,
                    _ => {
                        return Err(RenderError::UnsupportedGraphics(
                            "unknown image sampling mode".into(),
                        ));
                    }
                };
                if !matches!(
                    alpha,
                    ExternalTextureAlpha::Premultiplied | ExternalTextureAlpha::Opaque
                ) {
                    return Err(RenderError::UnsupportedGraphics(
                        "unknown external texture alpha mode".into(),
                    ));
                }
                let source = Source::ExternalTexture {
                    id: texture,
                    filter,
                    alpha,
                };
                (rect, pert_ui_scene::Paint::Solid(tint), clip, source, turn)
            }
            _ => {
                return Err(RenderError::UnsupportedGraphics(
                    "unknown drawing command".into(),
                ));
            }
        };
        let [x, y, w, h] = rect.values().map(f64::from);
        let [cx, cy, cw, ch] = clip.map_or([0.0, 0.0, width, height], |clip| {
            clip.values().map(f64::from)
        });
        let left = x.max(0.0).max(cx);
        let right = (x + w).min(width).min(cx + cw);
        let top = y.max(0.0).max(cy);
        let bottom = (y + h).min(height).min(cy + ch);
        if right <= left
            || bottom <= top
            || matches!(paint, pert_ui_scene::Paint::Solid(color) if color.alpha() == 0.0)
        {
            continue;
        }
        let [l, t, r, b] =
            target.ndc_logical([left, top, right, bottom], [width, height], frame_size);
        let u0 = ((left - x) / w) as f32;
        let u1 = ((right - x) / w) as f32;
        let v0 = ((top - y) / h) as f32;
        let v1 = ((bottom - y) / h) as f32;
        let start = u32::try_from(bytes.len() / 32).map_err(|_| LimitError::VertexCount)?;
        let end = start.checked_add(6).ok_or(LimitError::VertexCount)?;
        // `u`/`v` are fractions of the destination; a quarter turn maps them to
        // the upright source, so a clip crops the turned picture consistently.
        let corners = [
            [l, t, u0, v0],
            [l, b, u0, v1],
            [r, t, u1, v0],
            [r, t, u1, v0],
            [l, b, u0, v1],
            [r, b, u1, v1],
        ];
        match paint {
            pert_ui_scene::Paint::Solid(color) => {
                let [red, green, blue, alpha] = color.channels();
                push_quad(
                    bytes,
                    corners.map(|[x, y, u, v]| {
                        let [u, v] = turn.source(u, v);
                        [x, y, red, green, blue, alpha, u, v]
                    }),
                );
            }
            pert_ui_scene::Paint::Gradient(id) => {
                let index = u32::try_from(id.index()).map_err(|_| LimitError::VertexCount)?;
                push_gradient_quad(
                    bytes,
                    index,
                    corners.map(|[x, y, u, v]| {
                        let [u, v] = turn.source(u, v);
                        [x, y, u, v]
                    }),
                );
            }
            _ => {
                return Err(RenderError::UnsupportedGraphics("unknown paint".into()));
            }
        }
        push_batch(
            batches,
            Batch {
                range: start..end,
                source,
            },
        );
    }
    Ok(())
}
