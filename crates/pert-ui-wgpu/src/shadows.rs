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
//! | 1 | span origin x, y in frame pixels; effective `sigma`; 0 |
//! | 2 | premultiplied linear shadow RGBA |
//! | 3 | prepared shadow-box edges `x0, y0, x1, y1` relative to span origin |
//! | 4 | corner sizes clockwise from top-left |
//! | 5, 6 | stationary inner receiver edges and corner sizes |
//! | 7 (`u32`) | packed corner kinds (2 bits each: 1 round, 2 cut), receiver kinds, inner flag, 0 |
use super::*;
use pert_ui_scene::{Boundary, CornerKind, FrameMapping, PreparedShadow, Rect, Shadow, Shape};

/// Size of one shadow record in the storage buffer.
pub(super) const RECORD_BYTES: usize = 128;

fn kinds(boundary: &Boundary) -> Result<u32, RenderError> {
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
    let [x0, y0, x1, y1] = prepared.span();
    let ndc = |part: [u32; 4]| target.ndc_u32(part);
    let params = prepared.parameters();
    let boundary = params.boundary();
    let mut groups = [[0.0f32; 4]; 7];
    groups[1] = [
        (x0 as i32 + target.shift[0]) as f32,
        (y0 as i32 + target.shift[1]) as f32,
        params.sigma(),
        0.0,
    ];
    groups[2] = premul;
    groups[3] = boundary.edges();
    groups[4] = boundary.corners().map(|corner| corner.size());
    let mut meta = [kinds(&boundary)?, 0u32, 0u32, 0u32];
    if let Some(receiver) = prepared.receiver() {
        groups[5] = receiver.edges();
        groups[6] = receiver.corners().map(|corner| corner.size());
        meta[1] = kinds(&receiver)?;
        meta[2] = 1;
    }

    let mut count = 0u32;
    let mut push = |part: [u32; 4]| {
        if part[2] <= part[0] || part[3] <= part[1] {
            return;
        }
        let mut groups = groups;
        groups[0] = ndc(part);
        let mut record = [0u8; RECORD_BYTES];
        let (values, flags) = record.split_at_mut(RECORD_BYTES - 16);
        for (bytes, value) in values
            .as_chunks_mut()
            .0
            .iter_mut()
            .zip(groups.as_flattened())
        {
            *bytes = value.to_le_bytes();
        }
        for (bytes, value) in flags.as_chunks_mut().0.iter_mut().zip(meta) {
            *bytes = value.to_le_bytes();
        }
        records.extend_from_slice(&record);
        count += 1;
    };

    let large = |[left, top, right, bottom]: &[u32; 4]| {
        u64::from(right - left) * u64::from(bottom - top) >= shapes::MIN_SOLID_BOX_PIXELS
    };
    let Some([left, top, right, bottom]) = prepared.solid_box().filter(large) else {
        push([x0, y0, x1, y1]);
        return Ok((count, None));
    };
    push([x0, y0, x1, top]);
    push([x0, bottom, x1, y1]);
    push([x0, top, left, bottom]);
    push([right, top, x1, bottom]);
    let solid_box = shapes::SolidBox {
        ndc: ndc([left, top, right, bottom]),
        color: premul,
    };
    Ok((count, Some(solid_box)))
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
pub(super) struct Pipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pert-ui shadows"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/sdf.wgsl"),
                    "\n",
                    include_str!("shaders/shadows.wgsl"),
                )
                .into(),
            ),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pert-ui shadow records"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pert-ui shadows"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pert-ui shadows"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout }
    }

    pub(super) fn bind(&self, device: &wgpu::Device, buffer: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pert-ui shadow records"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pert_ui_runtime::{
        Component, DrawError, Element, Length, Painter, ReadSignal, Runtime, RuntimeError,
        UpdateContext, Viewport,
    };

    #[test]
    fn large_shadow_splits_into_perimeter_strips_and_solid_box_and_retains()
    -> Result<(), Box<dyn std::error::Error>> {
        struct TwoShadows {
            x: ReadSignal<f32>,
            current: f32,
        }
        impl Component for TwoShadows {
            fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
                self.current = cx.read_paint(&self.x)?;
                Ok(())
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                let s = Shadow::new(Length::new(4.0)?);
                // Large box: triggers solid_box (>= 256 px in test builds).
                p.shadow_shape(
                    Rect::new(20.0, 20.0, 80.0, 80.0)?,
                    Shape::rounded(Length::new(4.0)?),
                    s,
                    Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
                );
                // Small box: stays a single shadow record.
                p.shadow_shape(
                    Rect::new(self.current, 20.0, 12.0, 12.0)?,
                    Shape::RECTANGLE,
                    s,
                    Color::from_linear(0.0, 0.0, 0.0, 0.5)?,
                );
                Ok(())
            }
        }
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(200.0, 140.0, 1.0)?)?;
        let x = ui.signal(130.0f32);
        ui.mount_tree(Element::new(
            "s",
            TwoShadows {
                x: x.read_only(),
                current: 130.0,
            },
        ))?;
        ui.flush(std::time::Duration::ZERO)?;
        let scene0 = ui.paint()?;
        let mapping = frame_mapping(&scene0, scene0.viewport().frame_extent());
        let first = RetainedGeometry::default().prepare_for(&scene0, mapping, u64::MAX)?;
        assert_eq!(first.encoded_commands(), 2);
        assert!(first.batches.iter().any(|b| b.source == Source::Shadow));
        assert!(first.batches.iter().any(|b| b.source == Source::Fill));
        // Enforcing a tiny budget reports LimitError::ShadowRecords.
        let err = RetainedGeometry::default()
            .prepare_for(&scene0, mapping, (RECORD_BYTES - 1) as u64)
            .err()
            .ok_or("expected ShadowRecords limit")?;
        assert!(matches!(
            err,
            RenderError::Limit(LimitError::ShadowRecords { .. })
        ));
        // Re-encoding with only the second shadow moved reuses the first slot.
        x.set(140.0)?;
        ui.flush(std::time::Duration::ZERO)?;
        let scene1 = ui.paint()?;
        let next = first.prepare_for(&scene1, mapping, u64::MAX)?;
        assert_eq!(next.encoded_commands(), 1);
        Ok(())
    }
}
