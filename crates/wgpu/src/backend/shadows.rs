//! Analytic box-shadow pipeline: fixed-size 128-byte records for each prepared
//! [`DrawCommand::DrawShadow`], read from a dedicated storage buffer by
//! instance index. Leaves `shapes.wgsl` untouched.
//!
//! A shadow with a [`PreparedShadow::solid_box`] of at least
//! [`shapes::MIN_SOLID_BOX_PIXELS`] emits up to four perimeter strip records
//! and one [`shapes::SolidBox`] drawn through the fill pipeline; any smaller
//! shadow emits one record over its whole span.
//!
//! Record layout (eight 16-byte groups = 128 bytes, little-endian, matching
//! `Shadow` in `shadows.wgsl`):
//!
//! | Group | Contents |
//! |---|---|
//! | 0 | drawn part of the span in NDC: left, top, right, bottom |
//! | 1 | span origin x, y in attachment pixels; effective `sigma`; 0 |
//! | 2 | premultiplied linear shadow RGBA |
//! | 3 | prepared shadow-box edges `x0, y0, x1, y1` relative to span origin |
//! | 4 | corner sizes clockwise from top-left |
//! | 5, 6 | stationary inner receiver edges and corner sizes |
//! | 7 (`u32`) | packed corner kinds (2 bits each: 1 round, 2 cut), receiver kinds, inner flag, 0 |
use super::{geometry::pack_corner_kinds, layers, shapes, wgpu};
use crate::RenderError;
use pert_ui_scene::{Color, FrameMapping, LimitError, PreparedShadow, Rect, Shadow, Shape};

/// Size of one shadow record in the storage buffer.
pub(super) const RECORD_BYTES: usize = 128;

/// Appends the records of one shadow command for a frame to `records` and
/// returns how many were appended, plus an optional [`shapes::SolidBox`] for
/// large uniform interiors.
pub(super) fn append(
    (rect, shape, shadow, inner): (Rect, Shape, Shadow, bool),
    color: Color,
    clip: Option<Rect>,
    mapping: &FrameMapping,
    target: layers::TargetPlacement,
    records: &mut Vec<u8>,
) -> Result<(u32, Option<shapes::SolidBox>), RenderError> {
    let [red, green, blue, alpha] = color.channels();
    if alpha == 0.0 {
        return Ok((0, None));
    }
    let prepare = if inner {
        PreparedShadow::inner
    } else {
        PreparedShadow::new
    };
    let Some(prepared) = prepare(rect, shape, shadow, clip, mapping)? else {
        return Ok((0, None));
    };
    let premul = [red * alpha, green * alpha, blue * alpha, alpha];
    let params = prepared.parameters();
    let boundary = params.boundary();
    let mut groups = [[0.0f32; 4]; 7];
    let [x, y] = target.origin_of(prepared.span());
    groups[1] = [x, y, params.sigma(), 0.0];
    groups[2] = premul;
    groups[3] = boundary.edges();
    groups[4] = boundary.corners().map(|corner| corner.size());
    let mut meta = [pack_corner_kinds(&boundary)?, 0, 0, 0];
    if let Some(receiver) = prepared.receiver() {
        groups[5] = receiver.edges();
        groups[6] = receiver.corners().map(|corner| corner.size());
        meta[1] = pack_corner_kinds(&receiver)?;
        meta[2] = 1;
    }

    let solid_box = prepared.solid_box().filter(shapes::is_large);
    let count = shapes::push_records::<7, RECORD_BYTES>(
        records,
        prepared.span(),
        solid_box,
        target,
        groups,
        meta,
    );
    let solid_box = solid_box.map(|solid_box| shapes::SolidBox {
        ndc: target.ndc_u32(solid_box),
        color: premul,
    });
    Ok((count, solid_box))
}

/// Refuses shadow records beyond what one storage buffer binding may hold.
pub(super) fn check_records(bytes: usize, max: u64) -> Result<(), LimitError> {
    let bytes = bytes as u64;
    if bytes > max {
        return Err(LimitError::ShadowRecords { bytes, max });
    }
    Ok(())
}

/// The shadow pipeline of one surface format.
#[derive(Clone)]
pub(crate) struct Pipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) records: super::pipelines::Records,
}

impl Pipeline {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let label = "pert-ui shadows";
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/sdf.wgsl"),
                    "\n",
                    include_str!("../shaders/shadows.wgsl"),
                )
                .into(),
            ),
        });
        let records = super::pipelines::Records::new(device, "pert-ui shadow records");
        let pipeline = records.pipeline(device, format, label, &shader, "fragment", None);
        Self { pipeline, records }
    }
}

#[cfg(test)]
mod tests;
