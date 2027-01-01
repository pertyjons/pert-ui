//! Turns display-list commands into vertices and the batches that draw them.

use super::{layers, shadows, shapes, strokes, wgpu};
use crate::RenderError;
use pert_ui_scene::{
    Border, Boundary, CornerKind, DisplayList, DrawCommand, ExternalTextureAlpha,
    ExternalTextureId, FrameMapping, ImageSampling, LimitError, MaskBlend, Paint, PhysicalExtent,
    PreparedPaint, QuarterTurn, RecordedPaint, ShadowCaster,
};

/// The size of one vertex of every quad.
pub(super) const VERTEX_BYTES: usize = 32;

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

/// A storage record of `BYTES` bytes: four-value groups and, in its last 16
/// bytes, four `u32`, little-endian as WGSL lays host-shared values out.
pub(super) fn record_bytes<const GROUPS: usize, const BYTES: usize>(
    groups: &[[f32; 4]; GROUPS],
    flags: [u32; 4],
) -> [u8; BYTES] {
    const { assert!(BYTES == (GROUPS + 1) * 16) };
    let mut record = [0; BYTES];
    let (values, last) = record.split_at_mut(BYTES - 16);
    for (bytes, value) in values
        .as_chunks_mut()
        .0
        .iter_mut()
        .zip(groups.as_flattened())
    {
        *bytes = value.to_le_bytes();
    }
    for (bytes, flag) in last.as_chunks_mut().0.iter_mut().zip(flags) {
        *bytes = flag.to_le_bytes();
    }
    record
}

/// Packs the four corner kinds of `boundary` into two bits each (0 square,
/// 1 round, 2 cut), clockwise from top-left, matching `shaders/sdf.wgsl`.
pub(crate) fn pack_corner_kinds(boundary: &Boundary) -> Result<u32, RenderError> {
    let mut packed = 0u32;
    for (index, corner) in boundary.corners().iter().enumerate() {
        let kind = match corner.kind() {
            CornerKind::Square => 0,
            CornerKind::Round => 1,
            CornerKind::Cut => 2,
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

/// Appends a batch of the `count` vertices or records from `start`, if any.
fn push_range(
    batches: &mut Vec<Batch>,
    start: u32,
    count: u32,
    source: Source,
) -> Result<(), LimitError> {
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
    Ok(())
}

/// How many vertices or records of `size` bytes `bytes` hold.
pub(super) fn count(bytes: usize, size: usize) -> Result<u32, LimitError> {
    u32::try_from(bytes / size).map_err(|_| LimitError::VertexCount)
}

// Whether the scene prepared last, for the frame mapping and target placement
// it was prepared for, is still what `scene` needs under `mapping` and `target`.
// Vertices and shape/shadow/layer records bake attachment placement, so an equal
// scene is prepared again when extent, attachment size or origin changes.
pub(crate) fn prepared_for(
    current: Option<&DisplayList>,
    current_mapping: Option<FrameMapping>,
    current_target: Option<crate::TargetSpec>,
    scene: &DisplayList,
    mapping: Option<FrameMapping>,
    target: crate::TargetSpec,
) -> bool {
    current == Some(scene) && current_mapping == mapping && current_target == Some(target)
}

// How `scene`'s logical coordinates map onto a frame of `extent`; `None`
// when either has no extent, where nothing is drawn.
pub(crate) fn frame_mapping(scene: &DisplayList, extent: PhysicalExtent) -> Option<FrameMapping> {
    FrameMapping::new(extent.width(), extent.height(), scene.viewport()).ok()
}

#[cfg(test)]
pub(crate) fn geometry(scene: &DisplayList) -> Result<(Vec<u8>, Vec<Batch>), RenderError> {
    let (mut bytes, mut batches) = (Vec::new(), Vec::new());
    let (mut records, mut shadow_records) = (Vec::new(), Vec::new());
    let Some(mapping) = frame_mapping(scene, scene.viewport().frame_extent()) else {
        return Ok((bytes, batches));
    };
    for command in scene.commands() {
        validate_command_gradients(scene, command)?;
        encode_command(
            scene,
            command,
            &mapping,
            layers::TargetPlacement::root(Some(&mapping)),
            Output {
                bytes: &mut bytes,
                records: &mut records,
                shadow_records: &mut shadow_records,
                batches: &mut batches,
            },
        )?;
    }
    Ok((bytes, batches))
}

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

/// The corners of the two triangles that cover a rectangle.
pub(super) fn quad_corners([left, top, right, bottom]: [f32; 4]) -> [[f32; 2]; 6] {
    [
        [left, top],
        [left, bottom],
        [right, top],
        [right, top],
        [left, bottom],
        [right, bottom],
    ]
}

/// Appends one quad, two triangles of 32-byte vertices.
fn push_quad(bytes: &mut Vec<u8>, vertices: [[f32; 8]; 6]) {
    let mut quad = [0; 6 * VERTEX_BYTES];
    let values = quad.as_chunks_mut::<4>().0.iter_mut();
    for (bytes, value) in values.zip(vertices.as_flattened()) {
        *bytes = value.to_ne_bytes();
    }
    bytes.extend_from_slice(&quad);
}

/// Appends the quad of a rectangle, its corners in normalized device
/// coordinates, with one color and one `uv` at every corner.
pub(super) fn push_color_quad(
    bytes: &mut Vec<u8>,
    ndc: [f32; 4],
    [red, green, blue, alpha]: [f32; 4],
    [u, v]: [f32; 2],
) {
    push_quad(
        bytes,
        quad_corners(ndc).map(|[x, y]| [x, y, red, green, blue, alpha, u, v]),
    );
}

/// Appends one quad as [`GRADIENT_QUAD_ATTRIBUTES`] read it, each vertex an
/// `x`, `y`, `u` and `v`.
pub(crate) fn push_gradient_quad(
    bytes: &mut Vec<u8>,
    gradient_index: u32,
    vertices: [[f32; 4]; 6],
) {
    let mut quad = [0u8; 6 * VERTEX_BYTES];
    let index = gradient_index.to_ne_bytes();
    for (slot, [x, y, u, v]) in quad
        .as_chunks_mut::<VERTEX_BYTES>()
        .0
        .iter_mut()
        .zip(vertices)
    {
        slot[0..4].copy_from_slice(&x.to_ne_bytes());
        slot[4..8].copy_from_slice(&y.to_ne_bytes());
        slot[8..12].copy_from_slice(&index);
        slot[24..28].copy_from_slice(&u.to_ne_bytes());
        slot[28..32].copy_from_slice(&v.to_ne_bytes());
    }
    bytes.extend_from_slice(&quad);
}

/// Refuses a command whose paints name a gradient `scene` does not hold.
pub(crate) fn validate_command_gradients(
    scene: &DisplayList,
    command: &DrawCommand,
) -> Result<(), RenderError> {
    let paints = match command {
        DrawCommand::DrawShape { fill, border, .. } => [*fill, border.map(Border::paint)],
        DrawCommand::DrawMask { paint, .. } | DrawCommand::DrawVector { paint, .. } => {
            [Some(*paint), None]
        }
        _ => return Ok(()),
    };
    for paint in paints.into_iter().flatten() {
        if let Paint::Gradient(id) = paint
            && scene.gradient(id).is_none()
        {
            return Err(RenderError::Graphics(
                "invalid scene gradient reference".into(),
            ));
        }
    }
    Ok(())
}

/// Whether `paint` is a gradient outside its numeric range whose last stop,
/// drawn in its place, is transparent. The CPU renderer skips it as it does a
/// transparent color.
pub(crate) fn gradient_draws_nothing(
    scene: &DisplayList,
    paint: RecordedPaint,
    mapping: &FrameMapping,
) -> bool {
    let Paint::Gradient(id) = paint else {
        return false;
    };
    scene.gradient(id).is_some_and(|gradient| {
        matches!(
            gradient.prepare_paint(mapping),
            Ok(PreparedPaint::Solid(color)) if color.alpha() == 0.0
        )
    })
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
            filter_index(sampling)?;
            check_external_alpha(alpha)?;
            if seen.insert(texture) {
                ids.push(texture);
            }
        }
    }
    Ok(ids)
}

/// The place of `sampling` among an image's filters, in `textures::IMAGES` order.
fn filter_index(sampling: ImageSampling) -> Result<usize, RenderError> {
    match sampling {
        ImageSampling::Linear => Ok(0),
        ImageSampling::Nearest => Ok(1),
        _ => Err(RenderError::UnsupportedGraphics(
            "unknown image sampling mode".into(),
        )),
    }
}

fn check_external_alpha(alpha: ExternalTextureAlpha) -> Result<(), RenderError> {
    match alpha {
        ExternalTextureAlpha::Premultiplied | ExternalTextureAlpha::Opaque => Ok(()),
        _ => Err(RenderError::UnsupportedGraphics(
            "unknown external texture alpha mode".into(),
        )),
    }
}

/// Where commands are encoded to: `bytes` takes a quad's vertices, `records`
/// a shape's records and `shadow_records` a shadow's. A batch in `batches` is
/// a range of what its source counts, from the start of that buffer.
pub(crate) struct Output<'a> {
    pub(crate) bytes: &'a mut Vec<u8>,
    pub(crate) records: &'a mut Vec<u8>,
    pub(crate) shadow_records: &'a mut Vec<u8>,
    pub(crate) batches: &'a mut Vec<Batch>,
}

impl Output<'_> {
    fn push_solid_box(&mut self, solid_box: shapes::SolidBox) -> Result<(), LimitError> {
        let start = count(self.bytes.len(), VERTEX_BYTES)?;
        push_color_quad(self.bytes, solid_box.ndc, solid_box.straight(), [0.0, 0.0]);
        push_range(self.batches, start, 6, Source::Fill)
    }
}

/// Encodes `command`, whose gradients are valid, for the frame `mapping`
/// describes and the attachment of `target`. A stroke has neither vertices nor
/// a batch until the frame places it, so it is prepared and returned.
pub(crate) fn encode_command(
    scene: &DisplayList,
    command: &DrawCommand,
    mapping: &FrameMapping,
    target: layers::TargetPlacement,
    mut out: Output<'_>,
) -> Result<Option<strokes::Encoded>, RenderError> {
    match *command {
        DrawCommand::DrawShape {
            ref geometry,
            fill,
            border,
            clip,
            ..
        } => {
            let start = count(out.records.len(), shapes::RECORD_BYTES)?;
            let (records, solid_box) =
                shapes::append(geometry, fill, border, clip, mapping, target, out.records)?;
            let is_gradient = |paint| matches!(paint, Some(Paint::Gradient(_)));
            let source = if is_gradient(fill) || is_gradient(border.map(Border::paint)) {
                Source::GradientShape
            } else {
                Source::Shape
            };
            push_range(out.batches, start, records, source)?;
            // A rectangle's solid box, one color, through the fill pipeline:
            // after its strips, which it does not overlap.
            if let Some(solid_box) = solid_box {
                out.push_solid_box(solid_box)?;
            }
            Ok(None)
        }
        DrawCommand::DrawShadow {
            caster,
            shadow,
            color,
            clip,
            ..
        } => {
            // Lowering turned every coverage shadow into masks.
            let (rect, shape, inner) = match caster {
                ShadowCaster::Shape { rect, shape, .. } => (rect, shape, false),
                ShadowCaster::InnerShape { rect, shape, .. } => (rect, shape, true),
                _ => {
                    return Err(RenderError::UnsupportedGraphics(
                        "unlowered coverage shadow".into(),
                    ));
                }
            };
            let start = count(out.shadow_records.len(), shadows::RECORD_BYTES)?;
            let (records, solid_box) = shadows::append(
                (rect, shape, shadow, inner),
                color,
                clip,
                mapping,
                target,
                out.shadow_records,
            )?;
            push_range(out.batches, start, records, Source::Shadow)?;
            if let Some(solid_box) = solid_box {
                out.push_solid_box(solid_box)?;
            }
            Ok(None)
        }
        DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            paint,
            clip,
        } => {
            let vector = scene
                .vector(vector)
                .ok_or_else(|| RenderError::Graphics("invalid scene vector reference".into()))?;
            if gradient_draws_nothing(scene, paint, mapping) {
                return Ok(None);
            }
            strokes::encode(vector, origin, scale, paint, clip, mapping)
        }
        _ => {
            encode_quad(scene, command, mapping, target, out)?;
            Ok(None)
        }
    }
}

/// Encodes a filled rectangle, mask, image or external texture as one quad.
fn encode_quad(
    scene: &DisplayList,
    command: &DrawCommand,
    mapping: &FrameMapping,
    target: layers::TargetPlacement,
    out: Output<'_>,
) -> Result<(), RenderError> {
    let (rect, paint, clip, source, turn) = match *command {
        DrawCommand::FillRect { rect, color } => (
            rect,
            Paint::Solid(color),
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
                Paint::Solid(_) => false,
                Paint::Gradient(_) => true,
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
            let source = Source::Image {
                index: image.index(),
                filter: filter_index(sampling)?,
            };
            (rect, Paint::Solid(tint), clip, source, turn)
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
            let filter = filter_index(sampling)?;
            check_external_alpha(alpha)?;
            let source = Source::ExternalTexture {
                id: texture,
                filter,
                alpha,
            };
            (rect, Paint::Solid(tint), clip, source, turn)
        }
        _ => {
            return Err(RenderError::UnsupportedGraphics(
                "unknown drawing command".into(),
            ));
        }
    };
    let width = f64::from(scene.viewport().width());
    let height = f64::from(scene.viewport().height());
    let [x, y, w, h] = rect.values().map(f64::from);
    let [cx, cy, cw, ch] = clip.map_or([0.0, 0.0, width, height], |clip| {
        clip.values().map(f64::from)
    });
    let left = x.max(0.0).max(cx);
    let right = (x + w).min(width).min(cx + cw);
    let top = y.max(0.0).max(cy);
    let bottom = (y + h).min(height).min(cy + ch);
    let transparent = matches!(paint, Paint::Solid(color) if color.alpha() == 0.0);
    if right <= left || bottom <= top || transparent {
        return Ok(());
    }
    let [l, t, r, b] = target.ndc_logical(
        [left, top, right, bottom],
        [width, height],
        [mapping.frame_width(), mapping.frame_height()],
    );
    let u0 = ((left - x) / w) as f32;
    let u1 = ((right - x) / w) as f32;
    let v0 = ((top - y) / h) as f32;
    let v1 = ((bottom - y) / h) as f32;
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
    let start = count(out.bytes.len(), VERTEX_BYTES)?;
    match paint {
        Paint::Solid(color) => {
            let [red, green, blue, alpha] = color.channels();
            push_quad(
                out.bytes,
                corners.map(|[x, y, u, v]| {
                    let [u, v] = turn.source(u, v);
                    [x, y, red, green, blue, alpha, u, v]
                }),
            );
        }
        Paint::Gradient(id) => {
            let index = u32::try_from(id.index()).map_err(|_| LimitError::VertexCount)?;
            push_gradient_quad(
                out.bytes,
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
    push_range(out.batches, start, 6, source)?;
    Ok(())
}
