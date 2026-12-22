//! The analytic shape pipeline: fixed-size records for each prepared
//! [`DrawCommand::DrawShape`], read from a storage buffer by instance index.
//!
//! An arc or a triangle has one record, drawn over its span. A rectangle
//! with a [`PreparedShape::solid_box`] of at least [`MIN_SOLID_BOX_PIXELS`]
//! has one record for each strip of the span around the box (above, below,
//! left and right, where they have pixels), which differ only in group 0, and
//! its box is a [`SolidBox`]: one color, drawn by the fill pipeline and left
//! out when fully transparent. Most of a large frame or fill is then not
//! evaluated per pixel, and its pixels do not run the shape shader at all.
//! Any other rectangle has one record over its span, so a run of small
//! shapes stays one draw.
//!
//! A record is nine 16-byte groups, 144 bytes, little-endian as WGSL lays
//! host-shared values out (the
//! `Shape` struct of `shapes.wgsl`). Values are those of
//! [`pert_ui_scene::ShapeParameters`], in physical pixels relative to the
//! span's origin:
//!
//! | Group | Rectangle | Arc | Triangle |
//! |---|---|---|---|
//! | 0 | the drawn part of the span, its corners in normalized device coordinates: left, top, right, bottom | the span | the span |
//! | 1 | span origin x, y in frame pixels; 1; 0 | origin; thin-stroke factor; 0 | origin; 1; 0 |
//! | 2 | premultiplied linear fill | the arc's paint | the triangle's paint |
//! | 3 | premultiplied linear border paint | 0 | 0 |
//! | 4 | outer edges x0, y0, x1, y1 | center x, y; radius; half width | vertices 0 and 1 |
//! | 5 | outer corner sizes, clockwise from the top left | middle cos, sin; half sweep cos, sin | vertex 2; winding sign; 0 |
//! | 6 | inner edges | 0 | 0 |
//! | 7 | inner corner sizes | 0 | 0 |
//! | 8 (`u32`) | 0; inner (0 no border, 1 all border, 2 inner area); corner kinds, two bits each (1 round, 2 cut); 0 | 1; 1 for a full circle; 0; 0 | 2; 0; 0; 0 |
use crate::{RenderError, geometry::pack_corner_kinds, layers};
use pert_ui_scene::LimitError;
use pert_ui_scene::{
    Border, FrameMapping, Inner, Paint, PreparedShape, Rect, ShapeGeometry, ShapeParameters,
};

/// The size of one record in the storage buffer.
pub(super) const RECORD_BYTES: usize = 144;

/// The fewest pixels a solid box has to be drawn as a fill quad of its own.
/// A smaller box would cost more as its own draw, which splits the run of
/// consecutive shapes into separate draws and adds vertices to encode, than
/// its pixels cost evaluated: a rectangle with a smaller box is one record
/// over its whole span. On Intel UHD Graphics 770 the gallery's cards zoomed
/// out, with every box split out, took up to 6 % longer on the GPU and 11 %
/// longer to present than with this threshold, while large panels' boxes
/// are what made pages faster (`plans/rendering/render05-probe`). Tests use 256 pixels,
/// so the parity check's 64-pixel frames reach both paths; the paths are the
/// same code whatever the threshold.
pub(super) const MIN_SOLID_BOX_PIXELS: u64 = if cfg!(test) { 256 } else { 4096 };

/// The premultiplied linear color of a paint this renderer knows.
fn solid(paint: Option<pert_ui_scene::RecordedPaint>) -> Result<[f32; 4], RenderError> {
    match paint {
        None => Ok([0.0; 4]),
        Some(Paint::Solid(color)) => {
            let [red, green, blue, alpha] = color.channels();
            Ok([red * alpha, green * alpha, blue * alpha, alpha])
        }
        Some(Paint::Gradient(id)) => Ok([id.index() as f32, 0., 0., -1.]),
        Some(_) => Err(RenderError::UnsupportedGraphics("unknown paint".into())),
    }
}

/// A rectangle's solid box: whole frame pixels of one coverage, painted in
/// one color by the fill pipeline instead of the shape shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SolidBox {
    /// Its corners in normalized device coordinates: left, top, right, bottom.
    pub(super) ndc: [f32; 4],
    /// Its premultiplied linear color, `B·c_b + F·(c_o − B.a·c_b)` at its
    /// coverage, with a nonzero alpha.
    pub(super) color: [f32; 4],
}

impl SolidBox {
    /// The color as straight alpha, as the fill pipeline blends it. Each
    /// premultiplied channel is a sum of products of channels no larger than
    /// their paint's alpha with the same coverages as the alpha's terms, and
    /// rounding is monotonic, so it never exceeds the alpha and its quotient
    /// lies in `0..=1`, also for a subnormal alpha.
    pub(super) fn straight(&self) -> [f32; 4] {
        let [red, green, blue, alpha] = self.color;
        [red / alpha, green / alpha, blue / alpha, alpha]
    }
}

/// Appends the records of one shape command for a frame to `records` and
/// returns how many, none when it draws nothing there (clipped away,
/// collapsed or fully transparent), and its solid box, if it has one that
/// draws.
pub(super) fn append(
    geometry: &ShapeGeometry,
    fill: Option<pert_ui_scene::RecordedPaint>,
    border: Option<Border>,
    clip: Option<Rect>,
    mapping: &FrameMapping,
    target: layers::TargetPlacement,
    records: &mut Vec<u8>,
) -> Result<(u32, Option<SolidBox>), RenderError> {
    let fill = solid(fill)?;
    let stroke = solid(border.map(Border::paint))?;
    let Some(shape) = PreparedShape::new(geometry, border.as_ref(), clip, mapping)? else {
        return Ok((0, None));
    };
    if fill[3] == 0.0 && stroke[3] == 0.0 {
        return Ok((0, None));
    }
    let [x0, y0, x1, y1] = shape.span();
    let ndc = |part: [u32; 4]| target.ndc_u32(part);
    let mut groups = [[0.0f32; 4]; 8];
    let mut meta = [0u32; 4];
    groups[1] = [
        (x0 as i32 + target.shift[0]) as f32,
        (y0 as i32 + target.shift[1]) as f32,
        1.0,
        0.0,
    ];
    groups[2] = fill;
    groups[3] = stroke;
    match shape.parameters() {
        ShapeParameters::Rect { outer, inner } => {
            groups[4] = outer.edges();
            groups[5] = outer.corners().map(|corner| corner.size());
            meta[2] = pack_corner_kinds(&outer)?;
            match inner {
                Inner::NoBorder => {}
                Inner::Filled => meta[1] = 1,
                Inner::Area(inner) => {
                    meta[1] = 2;
                    groups[6] = inner.edges();
                    groups[7] = inner.corners().map(|corner| corner.size());
                }
            }
        }
        ShapeParameters::Arc {
            center,
            radius,
            half_width,
            middle,
            half_sweep,
            full,
            thin,
        } => {
            meta[0] = 1;
            meta[1] = u32::from(full);
            groups[1][2] = thin;
            groups[4] = [center[0], center[1], radius, half_width];
            groups[5] = [middle[0], middle[1], half_sweep[0], half_sweep[1]];
        }
        ShapeParameters::Triangle { vertices, winding } => {
            meta[0] = 2;
            groups[4] = [
                vertices[0][0],
                vertices[0][1],
                vertices[1][0],
                vertices[1][1],
            ];
            groups[5] = [vertices[2][0], vertices[2][1], winding, 0.0];
        }
        _ => {
            return Err(RenderError::UnsupportedGraphics(
                "unknown shape kind".into(),
            ));
        }
    }
    let mut count = 0;
    let mut push = |part: [u32; 4]| {
        if part[2] <= part[0] || part[3] <= part[1] {
            return;
        }
        let mut groups = groups;
        groups[0] = ndc(part);
        let mut record = [0; RECORD_BYTES];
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
        u64::from(right - left) * u64::from(bottom - top) >= MIN_SOLID_BOX_PIXELS
    };
    let Some([left, top, right, bottom]) = shape
        .solid_box()
        .filter(|r| fill[3] >= 0. && stroke[3] >= 0. && large(r))
    else {
        push([x0, y0, x1, y1]);
        return Ok((count, None));
    };
    // The strips around the box, evaluated per pixel.
    push([x0, y0, x1, top]);
    push([x0, bottom, x1, y1]);
    push([x0, top, left, bottom]);
    push([right, top, x1, bottom]);
    // The box has one coverage, so one color from the strips' paints, as
    // the shape shader composes them: `B·c_b + F·(c_o − B.a·c_b)`.
    let coverage = shape.coverage(left, top);
    let (outer, band) = (coverage.outer(), coverage.border());
    let inside = outer - stroke[3] * band;
    let color: [f32; 4] =
        std::array::from_fn(|channel| stroke[channel] * band + fill[channel] * inside);
    let solid_box = (color[3] > 0.0).then(|| SolidBox {
        ndc: ndc([left, top, right, bottom]),
        color,
    });
    Ok((count, solid_box))
}

/// Refuses records beyond what one storage buffer binding may hold.
pub(super) fn check_records(bytes: usize, max: u64) -> Result<(), LimitError> {
    let bytes = bytes as u64;
    if bytes > max {
        return Err(LimitError::ShapeRecords { bytes, max });
    }
    Ok(())
}

/// The shape pipeline of one surface format.
#[derive(Clone)]
pub(super) struct Pipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    pub(super) gradient_pipeline: wgpu::RenderPipeline,
    pub(super) gradient_layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pert-ui shapes"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/sdf.wgsl"),
                    "\n",
                    include_str!("shaders/shapes.wgsl"),
                    "\n",
                    include_str!("shaders/gradients.wgsl"),
                    "\n",
                    "@fragment fn gradient_fragment(input: VertexOutput) -> @location(0) vec4<f32> {\n",
                    "    let shape = shapes[input.record];\n",
                    "    let cov = shape_coverage(shape, input.position.xy - shape.origin.xy);\n",
                    "    if cov.x <= 0.0 {\n",
                    "        return vec4<f32>(0.0);\n",
                    "    }\n",
                    "    var border = vec4<f32>(0.0);\n",
                    "    if cov.y > 0.0 {\n",
                    "        if shape.border.a < 0.0 {\n",
                    "            border = gradient_color(u32(shape.border.r), input.position.xy);\n",
                    "        } else {\n",
                    "            border = shape.border;\n",
                    "        }\n",
                    "    }\n",
                    "    let fill_weight = cov.x - border.a * cov.y;\n",
                    "    var fill = vec4<f32>(0.0);\n",
                    "    if fill_weight > 0.0 {\n",
                    "        if shape.fill.a < 0.0 {\n",
                    "            fill = gradient_color(u32(shape.fill.r), input.position.xy);\n",
                    "        } else {\n",
                    "            fill = shape.fill;\n",
                    "        }\n",
                    "    }\n",
                    "    return border * cov.y + fill * fill_weight;\n",
                    "}\n",
                )
                .into(),
            ),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pert-ui shape records"),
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
        let make_pipeline = |layouts: &[Option<&wgpu::BindGroupLayout>], fragment: &str| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("pert-ui shapes"),
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("pert-ui shapes"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    // The fragment's color is premultiplied by its coverage.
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
            })
        };
        let gradient_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gradient paints"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: std::num::NonZeroU64::new(16),
                    },
                    count: None,
                },
            ],
        });
        let pipeline = make_pipeline(&[Some(&layout)], "fragment");
        let gradient_pipeline = make_pipeline(
            &[Some(&layout), Some(&gradient_layout)],
            "gradient_fragment",
        );
        Self {
            pipeline,
            layout,
            gradient_layout,
            gradient_pipeline,
        }
    }

    /// Binds `buffer`, which holds the frame's records.
    pub(super) fn bind(&self, device: &wgpu::Device, buffer: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pert-ui shape records"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    }
}

#[cfg(test)]
mod tests;
