//! Depth-stratified, content-tight, non-PoT sRGB layer atlases and composite
//! pipeline for [`DrawCommand::PushLayer`] / [`DrawCommand::PopLayer`].
use super::*;
use pert_ui_scene::{
    Boundary, CornerKind, FrameMapping, Opacity, PreparedShape, Rect, SceneError, ShapeParameters,
};

/// Size of one `LayerRecord` in bytes (6 × `vec4`, matching `layer_composite.wgsl`).
pub(super) const RECORD_BYTES: usize = 96;

/// Maximum GPU bytes allocated across isolated layer atlas pages (256 MiB).
pub(super) const LAYER_BUDGET: u64 = 256 * 1024 * 1024;

/// Placement of frame physical pixels inside a render attachment (either the
/// root surface or a packed region on an isolated layer atlas page).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct TargetPlacement {
    /// Destination attachment dimensions in physical pixels.
    pub(super) page_size: [u32; 2],
    /// Integer pixel shift `(ax - x0, ay - y0)` added to frame physical
    /// coordinates to land in the attachment (`[0, 0]` for the root surface).
    pub(super) shift: [i32; 2],
}

impl TargetPlacement {
    pub(super) fn root(mapping: Option<&FrameMapping>) -> Self {
        match mapping {
            Some(m) => Self {
                page_size: [m.frame_width(), m.frame_height()],
                shift: [0, 0],
            },
            None => Self {
                page_size: [0, 0],
                shift: [0, 0],
            },
        }
    }

    pub(super) fn ndc_u32(self, [x0, y0, x1, y1]: [u32; 4]) -> [f32; 4] {
        let pw = f64::from(self.page_size[0]);
        let ph = f64::from(self.page_size[1]);
        let sx = f64::from(self.shift[0]);
        let sy = f64::from(self.shift[1]);
        [
            (2.0 * (f64::from(x0) + sx) / pw - 1.0) as f32,
            (1.0 - 2.0 * (f64::from(y0) + sy) / ph) as f32,
            (2.0 * (f64::from(x1) + sx) / pw - 1.0) as f32,
            (1.0 - 2.0 * (f64::from(y1) + sy) / ph) as f32,
        ]
    }

    pub(super) fn ndc_logical(
        self,
        [left, top, right, bottom]: [f64; 4],
        logical: [f64; 2],
        frame: Option<[u32; 2]>,
    ) -> [f32; 4] {
        if self.shift == [0, 0] && frame.is_none_or(|f| f == self.page_size) {
            return [
                (2.0 * left / logical[0] - 1.0) as f32,
                (1.0 - 2.0 * top / logical[1]) as f32,
                (2.0 * right / logical[0] - 1.0) as f32,
                (1.0 - 2.0 * bottom / logical[1]) as f32,
            ];
        }
        let [fw, fh] = frame.unwrap_or(self.page_size).map(f64::from);
        let [pw, ph] = self.page_size.map(f64::from);
        let [sx, sy] = self.shift.map(f64::from);
        let fx = fw / logical[0];
        let fy = fh / logical[1];
        [
            (2.0 * (left * fx + sx) / pw - 1.0) as f32,
            (1.0 - 2.0 * (top * fy + sy) / ph) as f32,
            (2.0 * (right * fx + sx) / pw - 1.0) as f32,
            (1.0 - 2.0 * (bottom * fy + sy) / ph) as f32,
        ]
    }
}

/// Refuses layer composite records beyond one storage buffer binding.
pub(super) fn check_records(bytes: usize, max: u64) -> Result<(), LimitError> {
    let bytes = bytes as u64;
    if bytes > max {
        return Err(LimitError::LayerRecords { bytes, max });
    }
    Ok(())
}

/// One shelf-packed sRGB atlas page for a single nesting depth.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct PageSpec {
    pub(super) depth: u32,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Where a command in `scene.commands()` renders.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CommandTarget {
    /// Inside a transparent or empty layer; skip completely.
    Skip,
    /// Emit into `pass_id` (`0` = root, `1..` = visible layer `pass_id - 1`).
    Draw {
        pass_id: usize,
        placement: TargetPlacement,
    },
    /// `PushLayer` marker (no geometry emitted on its own).
    Push,
    /// `PopLayer` closing a visible layer; emits its composite quad into its parent.
    PopVisible { layer_index: usize },
    /// `PopLayer` closing an empty/transparent layer.
    PopSkipped,
}

/// Planned metadata for one visible isolated layer.
#[derive(Clone)]
pub(super) struct PlannedLayer {
    pub(super) parent_pass_id: usize,
    pub(super) depth: u32,
    pub(super) page_id: usize,
    pub(super) scissor: [u32; 4],
    pub(super) gradient_slot: u32,
    pub(super) record: [u8; RECORD_BYTES],
}

/// Full layer schedule computed for one frame before encoding commands.
pub(super) struct Plan {
    pub(super) pages: Vec<PageSpec>,
    pub(super) max_depth: u32,
    pub(super) layers: Vec<PlannedLayer>,
    pub(super) command_targets: Vec<CommandTarget>,
    /// Dynamic uniform shifts for `gradients::Table`: slot `0` is `[0.0, 0.0]`
    /// (root), followed by `[shift.x, shift.y]` for each visible layer pass.
    pub(super) gradient_shifts: Vec<[f32; 2]>,
}

impl Plan {
    pub(super) fn has_layers(&self) -> bool {
        !self.command_targets.is_empty()
    }
}

fn intersect_spans(a: [u32; 4], b: [u32; 4]) -> Option<[u32; 4]> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = a[2].min(b[2]);
    let y1 = a[3].min(b[3]);
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

fn rect_span(
    bounds: Rect,
    viewport: pert_ui_scene::Viewport,
    width: u32,
    height: u32,
) -> Option<[u32; 4]> {
    let sx = f64::from(width) / f64::from(viewport.width());
    let sy = f64::from(height) / f64::from(viewport.height());
    let [x, y, w, h] = bounds.values().map(f64::from);
    let x0 = (x * sx - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
    let x1 = ((x + w) * sx - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
    let y0 = (y * sy - 0.5).ceil().clamp(0.0, f64::from(height)) as u32;
    let y1 = ((y + h) * sy - 0.5).ceil().clamp(0.0, f64::from(height)) as u32;
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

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

fn round_up_64(value: u32, cap: u32) -> u32 {
    value.div_ceil(64).saturating_mul(64).min(cap).max(value)
}

/// Validates layer commands, prepares shaped clips, packs depth-stratified
/// non-PoT atlas pages, checks `LAYER_BUDGET`, and produces per-command
/// target placements.
pub(super) fn plan(
    scene: &DisplayList,
    mapping: Option<&FrameMapping>,
    max_texture_dim: u32,
) -> Result<Plan, RenderError> {
    let has_any = scene
        .commands()
        .iter()
        .any(|c| matches!(c, DrawCommand::PushLayer { .. } | DrawCommand::PopLayer));
    if !has_any {
        return Ok(Plan {
            pages: Vec::new(),
            max_depth: 0,
            layers: Vec::new(),
            command_targets: Vec::new(),
            gradient_shifts: vec![[0.0, 0.0]],
        });
    }

    struct RawLayer {
        pass_id: usize,
        parent_pass_id: usize,
        depth: u32,
        span: [u32; 4],
        clip: Option<PreparedShape>,
        opacity: Opacity,
        page_id: usize,
        atlas_origin: [u32; 2],
    }

    let Some(mapping) = mapping else {
        // Still validate balanced PushLayer/PopLayer and depth even without extent.
        let mut depth = 0u32;
        for cmd in scene.commands() {
            match cmd {
                DrawCommand::PushLayer { .. } => {
                    depth = depth.saturating_add(1);
                    if depth > DisplayList::MAX_LAYER_DEPTH {
                        return Err(LimitError::LayerDepth {
                            depth,
                            max: DisplayList::MAX_LAYER_DEPTH,
                        }
                        .into());
                    }
                }
                DrawCommand::PopLayer => {
                    if depth == 0 {
                        return Err(SceneError::InvalidLayer.into());
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        if depth != 0 {
            return Err(SceneError::InvalidLayer.into());
        }
        return Ok(Plan {
            pages: Vec::new(),
            max_depth: 0,
            layers: Vec::new(),
            command_targets: vec![CommandTarget::Skip; scene.commands().len()],
            gradient_shifts: vec![[0.0, 0.0]],
        });
    };

    let (frame_w, frame_h) = (mapping.frame_width(), mapping.frame_height());
    let viewport = scene.viewport();
    let mut raw_layers: Vec<RawLayer> = Vec::new();
    let mut max_depth = 0u32;

    enum StackEntry {
        Root,
        Visible { layer_idx: usize, span: [u32; 4] },
        Skipped,
    }
    let mut stack: Vec<StackEntry> = vec![StackEntry::Root];
    let mut cmd_pass: Vec<Option<usize>> = Vec::with_capacity(scene.commands().len());
    let mut pop_layer_idx: Vec<Option<usize>> = vec![None; scene.commands().len()];
    let mut skip_depth = 0usize;

    for (cmd_idx, cmd) in scene.commands().iter().enumerate() {
        match *cmd {
            DrawCommand::PushLayer {
                bounds,
                clip,
                opacity,
                ..
            } => {
                let depth = stack.len() as u32;
                if depth > DisplayList::MAX_LAYER_DEPTH {
                    return Err(LimitError::LayerDepth {
                        depth,
                        max: DisplayList::MAX_LAYER_DEPTH,
                    }
                    .into());
                }
                // Always prepare any shaped clip up front so invalid geometry is
                // refused even inside a transparent or empty ancestor.
                let prepared = match clip {
                    Some(layer_clip) => {
                        PreparedShape::new(&layer_clip.as_geometry(), None, Some(bounds), mapping)?
                    }
                    None => None,
                };
                cmd_pass.push(None);
                // If an explicit shaped clip prepares to nothing (e.g. inset >=
                // half-extent or clipped outside the frame), the layer draws nothing.
                if skip_depth > 0
                    || opacity.is_transparent()
                    || (clip.is_some() && prepared.is_none())
                {
                    skip_depth += 1;
                    stack.push(StackEntry::Skipped);
                    continue;
                }
                let (parent_pass_id, parent_span) = match stack.last() {
                    Some(StackEntry::Root) => (0, [0, 0, frame_w, frame_h]),
                    Some(StackEntry::Visible { layer_idx, span }) => {
                        (raw_layers[*layer_idx].pass_id, *span)
                    }
                    _ => return Err(SceneError::InvalidLayer.into()),
                };
                let span = if let Some(ref shape) = prepared {
                    intersect_spans(parent_span, shape.span())
                } else {
                    rect_span(bounds, viewport, frame_w, frame_h)
                        .and_then(|s| intersect_spans(parent_span, s))
                };
                let Some(span) = span else {
                    skip_depth += 1;
                    stack.push(StackEntry::Skipped);
                    continue;
                };
                max_depth = max_depth.max(depth);
                let layer_idx = raw_layers.len();
                let pass_id = layer_idx + 1;
                raw_layers.push(RawLayer {
                    pass_id,
                    parent_pass_id,
                    depth,
                    span,
                    clip: prepared,
                    opacity,
                    page_id: 0,
                    atlas_origin: [0, 0],
                });
                stack.push(StackEntry::Visible { layer_idx, span });
            }
            DrawCommand::PopLayer => {
                if stack.len() <= 1 {
                    return Err(SceneError::InvalidLayer.into());
                }
                cmd_pass.push(None);
                match stack.pop() {
                    Some(StackEntry::Visible { layer_idx, .. }) => {
                        pop_layer_idx[cmd_idx] = Some(layer_idx);
                    }
                    Some(StackEntry::Skipped) => {
                        skip_depth = skip_depth.saturating_sub(1);
                    }
                    _ => {}
                }
            }
            _ => {
                if skip_depth > 0 {
                    cmd_pass.push(None);
                } else {
                    let pass_id = match stack.last() {
                        Some(StackEntry::Root) => 0,
                        Some(StackEntry::Visible { layer_idx, .. }) => {
                            raw_layers[*layer_idx].pass_id
                        }
                        _ => 0,
                    };
                    cmd_pass.push(Some(pass_id));
                }
            }
        }
    }
    if stack.len() != 1 {
        return Err(SceneError::InvalidLayer.into());
    }

    // Shelf-pack visible layers per depth into 64-px-aligned non-PoT pages
    // capped at `frame_w × frame_h` (and `max_texture_dim`).
    let page_cap_w = frame_w.min(max_texture_dim);
    let page_cap_h = frame_h.min(max_texture_dim);
    let mut pages: Vec<PageSpec> = Vec::new();
    for depth in 1..=max_depth {
        let mut indices: Vec<usize> = raw_layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (l.depth == depth).then_some(i))
            .collect();
        if indices.is_empty() {
            continue;
        }
        // Tallest first reduces shelf waste.
        indices.sort_by_key(|&i| std::cmp::Reverse(raw_layers[i].span[3] - raw_layers[i].span[1]));

        struct OpenPage {
            used_w: u32,
            used_h: u32,
            shelf_x: u32,
            shelf_y: u32,
            shelf_h: u32,
            page_id: usize,
        }
        let mut open_pages: Vec<OpenPage> = Vec::new();
        for idx in indices {
            let [x0, y0, x1, y1] = raw_layers[idx].span;
            let w = x1 - x0;
            let h = y1 - y0;
            if w > page_cap_w || h > page_cap_h {
                return Err(LimitError::SurfaceExtent {
                    width: w,
                    height: h,
                    max: max_texture_dim,
                }
                .into());
            }
            let mut placed = None;
            for page in &mut open_pages {
                if page.shelf_x + w <= page_cap_w && page.shelf_y + h <= page_cap_h {
                    let origin = [page.shelf_x, page.shelf_y];
                    page.shelf_x += w;
                    page.shelf_h = page.shelf_h.max(h);
                    page.used_w = page.used_w.max(page.shelf_x);
                    page.used_h = page.used_h.max(page.shelf_y + page.shelf_h);
                    placed = Some((page.page_id, origin));
                    break;
                }
                let next_y = page.shelf_y + page.shelf_h;
                if w <= page_cap_w && next_y + h <= page_cap_h {
                    let origin = [0, next_y];
                    page.shelf_y = next_y;
                    page.shelf_x = w;
                    page.shelf_h = h;
                    page.used_w = page.used_w.max(w);
                    page.used_h = page.used_h.max(next_y + h);
                    placed = Some((page.page_id, origin));
                    break;
                }
            }
            let (page_id, origin) = match placed {
                Some(p) => p,
                None => {
                    let page_id = pages.len();
                    pages.push(PageSpec {
                        depth,
                        width: 0,
                        height: 0,
                    });
                    open_pages.push(OpenPage {
                        used_w: w,
                        used_h: h,
                        shelf_x: w,
                        shelf_y: 0,
                        shelf_h: h,
                        page_id,
                    });
                    (page_id, [0, 0])
                }
            };
            raw_layers[idx].page_id = page_id;
            raw_layers[idx].atlas_origin = origin;
        }
        for page in open_pages {
            pages[page.page_id].width = round_up_64(page.used_w, page_cap_w);
            pages[page.page_id].height = round_up_64(page.used_h, page_cap_h);
        }
    }

    let total_bytes: u64 = pages.iter().fold(0u64, |acc, p| {
        acc.saturating_add(
            u64::from(p.width)
                .saturating_mul(u64::from(p.height))
                .saturating_mul(4),
        )
    });
    if total_bytes > LAYER_BUDGET {
        return Err(LimitError::LayerBudget {
            bytes: total_bytes,
            max: LAYER_BUDGET,
        }
        .into());
    }

    // Compute per-pass `TargetPlacement` and gradient dynamic offsets.
    let mut pass_placements = Vec::with_capacity(raw_layers.len() + 1);
    pass_placements.push(TargetPlacement::root(Some(mapping)));
    let mut gradient_shifts = Vec::with_capacity(raw_layers.len() + 1);
    gradient_shifts.push([0.0, 0.0]);
    for layer in &raw_layers {
        let page = pages[layer.page_id];
        let shift = [
            layer.atlas_origin[0] as i32 - layer.span[0] as i32,
            layer.atlas_origin[1] as i32 - layer.span[1] as i32,
        ];
        pass_placements.push(TargetPlacement {
            page_size: [page.width, page.height],
            shift,
        });
        gradient_shifts.push([shift[0] as f32, shift[1] as f32]);
    }

    // Build `PlannedLayer` records (rebased to parent attachment coordinates).
    let mut layers = Vec::with_capacity(raw_layers.len());
    for (idx, layer) in raw_layers.iter().enumerate() {
        let parent_target = pass_placements[layer.parent_pass_id];
        let child_target = pass_placements[layer.pass_id];
        let ndc = parent_target.ndc_u32(layer.span);
        let atlas_shift = [
            (child_target.shift[0] - parent_target.shift[0]) as f32,
            (child_target.shift[1] - parent_target.shift[1]) as f32,
            0.0,
            0.0,
        ];
        let (origin_xy, has_clip, edges, corners, kind_bits) = match &layer.clip {
            Some(shape) => {
                let [sx0, sy0, _, _] = shape.span();
                let ShapeParameters::Rect { outer, .. } = shape.parameters() else {
                    return Err(RenderError::UnsupportedGraphics(
                        "non-rectangular layer clip".into(),
                    ));
                };
                (
                    [
                        (sx0 as i32 + parent_target.shift[0]) as f32,
                        (sy0 as i32 + parent_target.shift[1]) as f32,
                    ],
                    1.0f32,
                    outer.edges(),
                    outer.corners().map(|c| c.size()),
                    kinds(&outer)?,
                )
            }
            None => ([0.0, 0.0], 0.0f32, [0.0; 4], [0.0; 4], 0u32),
        };
        let groups: [[f32; 4]; 5] = [
            ndc,
            [origin_xy[0], origin_xy[1], layer.opacity.get(), has_clip],
            atlas_shift,
            edges,
            corners,
        ];
        let flags = [kind_bits, 0u32, 0, 0];
        let mut record = [0u8; RECORD_BYTES];
        let (f_bytes, u_bytes) = record.split_at_mut(RECORD_BYTES - 16);
        for (dst, val) in f_bytes
            .as_chunks_mut()
            .0
            .iter_mut()
            .zip(groups.as_flattened())
        {
            *dst = val.to_le_bytes();
        }
        for (dst, val) in u_bytes.as_chunks_mut().0.iter_mut().zip(flags) {
            *dst = val.to_le_bytes();
        }
        let w = layer.span[2] - layer.span[0];
        let h = layer.span[3] - layer.span[1];
        layers.push(PlannedLayer {
            parent_pass_id: layer.parent_pass_id,
            depth: layer.depth,
            page_id: layer.page_id,
            scissor: [layer.atlas_origin[0], layer.atlas_origin[1], w, h],
            gradient_slot: (idx + 1) as u32,
            record,
        });
    }

    let mut command_targets = Vec::with_capacity(scene.commands().len());
    for (cmd_idx, cmd) in scene.commands().iter().enumerate() {
        let target = match cmd {
            DrawCommand::PushLayer { .. } => CommandTarget::Push,
            DrawCommand::PopLayer => match pop_layer_idx[cmd_idx] {
                Some(layer_index) => CommandTarget::PopVisible { layer_index },
                None => CommandTarget::PopSkipped,
            },
            _ => match cmd_pass[cmd_idx] {
                Some(pass_id) => CommandTarget::Draw {
                    pass_id,
                    placement: pass_placements[pass_id],
                },
                None => CommandTarget::Skip,
            },
        };
        command_targets.push(target);
    }

    Ok(Plan {
        pages,
        max_depth,
        layers,
        command_targets,
        gradient_shifts,
    })
}

/// Composite pipeline for isolated layers.
#[derive(Clone)]
pub(super) struct Pipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    records_layout: wgpu::BindGroupLayout,
    page_layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pert-ui layer composite"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/sdf.wgsl"),
                    "\n",
                    include_str!("shaders/layer_composite.wgsl"),
                )
                .into(),
            ),
        });
        let records_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pert-ui layer records"),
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
        let page_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pert-ui layer atlas page"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pert-ui layer composite"),
            bind_group_layouts: &[Some(&records_layout), Some(&page_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pert-ui layer composite"),
            layout: Some(&layout),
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
        Self {
            pipeline,
            records_layout,
            page_layout,
        }
    }

    pub(super) fn bind_records(
        &self,
        device: &wgpu::Device,
        buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pert-ui layer records"),
            layout: &self.records_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    }

    pub(super) fn bind_page(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pert-ui layer atlas page"),
            layout: &self.page_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            }],
        })
    }
}

struct PageTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    binding: wgpu::BindGroup,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
}

/// Retained sRGB atlas pages for isolated layers, reused across frames.
#[derive(Default)]
pub(super) struct Atlas {
    pages: Vec<PageTexture>,
    specs: Vec<PageSpec>,
}

impl Atlas {
    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        pipeline: &Pipeline,
        specs: &[PageSpec],
        format: wgpu::TextureFormat,
    ) {
        self.specs.clear();
        self.specs.extend_from_slice(specs);
        if specs.is_empty() {
            self.pages.clear();
            return;
        }
        self.pages.truncate(specs.len());
        for (i, spec) in specs.iter().enumerate() {
            let reuse = self.pages.get(i).is_some_and(|p| {
                p.format == format && p.width == spec.width && p.height == spec.height
            });
            if !reuse {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("pert-ui layer atlas page"),
                    size: wgpu::Extent3d {
                        width: spec.width,
                        height: spec.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                let view = texture.create_view(&Default::default());
                let binding = pipeline.bind_page(device, &view);
                let entry = PageTexture {
                    _texture: texture,
                    view,
                    binding,
                    width: spec.width,
                    height: spec.height,
                    format,
                };
                if i < self.pages.len() {
                    self.pages[i] = entry;
                } else {
                    self.pages.push(entry);
                }
            }
        }
    }

    pub(super) fn page_view(&self, index: usize) -> Result<&wgpu::TextureView, RenderError> {
        self.pages
            .get(index)
            .map(|p| &p.view)
            .ok_or_else(|| RenderError::Graphics("missing layer atlas page".into()))
    }

    pub(super) fn page_binding(&self, index: usize) -> Result<&wgpu::BindGroup, RenderError> {
        self.pages
            .get(index)
            .map(|p| &p.binding)
            .ok_or_else(|| RenderError::Graphics("missing layer atlas binding".into()))
    }

    pub(super) fn page_specs(&self) -> &[PageSpec] {
        &self.specs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retained::RetainedGeometry;
    use pert_ui_runtime::{
        Color, Component, DrawError, Element, Length, Opacity, Painter, Rect, Runtime,
        RuntimeError, Shape, ShapeStyle, UpdateContext, Viewport,
    };
    use std::time::Duration;

    type PaintFn = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;

    fn scene_of(
        width: f32,
        height: f32,
        paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
    ) -> Result<DisplayList, Box<dyn std::error::Error>> {
        struct F(PaintFn);
        impl Component for F {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                (self.0)(painter)
            }
        }
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(width, height, 1.0)?)?;
        ui.mount_tree(Element::new("f", F(Box::new(paint))))?;
        ui.flush(Duration::ZERO)?;
        Ok(ui.paint()?)
    }

    #[test]
    fn rejects_exceeding_max_layer_depth_and_budget() -> Result<(), Box<dyn std::error::Error>> {
        // 1. Depth > MAX_LAYER_DEPTH returns LimitError::LayerDepth.
        let deep = scene_of(64.0, 64.0, |p| {
            fn nest(p: &mut Painter, remaining: u32) {
                if remaining == 0 {
                    p.fill_rect(Rect::new(0.0, 0.0, 16.0, 16.0).unwrap(), Color::WHITE);
                } else {
                    p.with_opacity(Opacity::new(0.9).unwrap(), |p| nest(p, remaining - 1));
                }
            }
            nest(p, DisplayList::MAX_LAYER_DEPTH + 1);
            Ok(())
        })?;
        let mapping = FrameMapping::new(64, 64, deep.viewport())?;
        assert!(matches!(
            plan(&deep, Some(&mapping), 8192),
            Err(RenderError::Limit(LimitError::LayerDepth {
                depth: 17,
                max: 16
            }))
        ));

        // 2. Five full-frame 4096×4096 depth-1 layers (320 MiB) exceed LAYER_BUDGET (256 MiB).
        let huge = scene_of(4096.0, 4096.0, |p| {
            for _ in 0..5 {
                p.with_opacity(Opacity::new(0.5).unwrap(), |p| {
                    p.fill_rect(Rect::new(0.0, 0.0, 4096.0, 4096.0).unwrap(), Color::WHITE);
                });
            }
            Ok(())
        })?;
        let big_map = FrameMapping::new(4096, 4096, huge.viewport())?;
        assert!(matches!(
            plan(&huge, Some(&big_map), 8192),
            Err(RenderError::Limit(LimitError::LayerBudget { max, .. })) if max == LAYER_BUDGET
        ));
        Ok(())
    }

    #[test]
    fn layer_record_budget_and_stationary_layer_retention() -> Result<(), Box<dyn std::error::Error>>
    {
        let scene = scene_of(128.0, 128.0, |p| {
            p.with_shape_clip(
                Rect::new(8.0, 8.0, 60.0, 60.0)?,
                Shape::rounded(Length::from(10)),
                |p| {
                    p.draw_shape(
                        Rect::new(12.0, 12.0, 40.0, 40.0)?,
                        Shape::rounded(Length::from(4)),
                        ShapeStyle::fill(Color::ACCENT),
                    )
                },
            )
        })?;
        let mapping = FrameMapping::new(128, 128, scene.viewport())?;
        let layer_plan = plan(&scene, Some(&mapping), 8192)?;
        assert_eq!(layer_plan.layers.len(), 1);
        assert_eq!(layer_plan.pages.len(), 1);
        assert_eq!(layer_plan.pages[0].width, 64);
        assert_eq!(layer_plan.pages[0].height, 64);

        // Exceeding layer record budget (using a vertex-only FillRect inside
        // the layer so shape record checks do not trigger first) returns
        // LimitError::LayerRecords.
        let rect_scene = scene_of(128.0, 128.0, |p| {
            p.with_opacity(Opacity::new(0.5)?, |p| {
                p.fill_rect(Rect::new(12.0, 12.0, 40.0, 40.0)?, Color::ACCENT);
                Ok(())
            })
        })?;
        let rect_plan = plan(&rect_scene, Some(&mapping), 8192)?;
        let retained = RetainedGeometry::default();
        assert!(matches!(
            retained.prepare_with_layers(&rect_scene, Some(mapping), &rect_plan, 32),
            Err(RenderError::Limit(LimitError::LayerRecords { .. }))
        ));

        // Stationary layer retains encoded geometry across frames (0 re-encoded commands).
        let frame1 = retained.prepare_with_layers(&scene, Some(mapping), &layer_plan, 1 << 20)?;
        assert_eq!(frame1.encoded_commands(), 1);
        let frame2 = frame1.prepare_with_layers(&scene, Some(mapping), &layer_plan, 1 << 20)?;
        assert_eq!(
            frame2.encoded_commands(),
            0,
            "unchanged layer command should be retained without re-encoding"
        );

        // Shifting the layer bounds changes target placement and re-encodes the command.
        let shifted = scene_of(128.0, 128.0, |p| {
            p.with_shape_clip(
                Rect::new(16.0, 8.0, 60.0, 60.0)?,
                Shape::rounded(Length::from(10)),
                |p| {
                    p.draw_shape(
                        Rect::new(12.0, 12.0, 40.0, 40.0)?,
                        Shape::rounded(Length::from(4)),
                        ShapeStyle::fill(Color::ACCENT),
                    )
                },
            )
        })?;
        let shifted_plan = plan(&shifted, Some(&mapping), 8192)?;
        let frame3 = frame2.prepare_with_layers(&shifted, Some(mapping), &shifted_plan, 1 << 20)?;
        assert_eq!(
            frame3.encoded_commands(),
            1,
            "shifted layer target must invalidate retained chunk"
        );
        Ok(())
    }

    #[test]
    fn sibling_then_nested_batches_do_not_merge_and_skipped_chunks_do_not_poison_retention()
    -> Result<(), Box<dyn std::error::Error>> {
        // 1. Sibling A followed by C containing nested D, with NO root command
        // between A and C: root must emit TWO separate Layer batches (0..1 and
        // 2..3), NOT a merged 0..3 that drags D's record (1..2) into root.
        let nested_sibling = scene_of(128.0, 128.0, |p| {
            p.with_opacity(Opacity::new(0.5)?, |p| {
                p.fill_rect(Rect::new(4.0, 4.0, 30.0, 30.0)?, Color::ACCENT);
                Ok::<(), DrawError>(())
            })?;
            p.with_opacity(Opacity::new(0.6)?, |p| {
                p.fill_rect(Rect::new(40.0, 4.0, 40.0, 40.0)?, Color::SURFACE);
                p.with_shape_clip(
                    Rect::new(44.0, 8.0, 28.0, 28.0)?,
                    Shape::rounded(Length::from(6)),
                    |p| {
                        p.fill_rect(Rect::new(44.0, 8.0, 28.0, 28.0)?, Color::WHITE);
                        Ok::<(), DrawError>(())
                    },
                )
            })
        })?;
        let mapping = FrameMapping::new(128, 128, nested_sibling.viewport())?;
        let layer_plan = plan(&nested_sibling, Some(&mapping), 8192)?;
        assert_eq!(layer_plan.layers.len(), 3);
        let retained = RetainedGeometry::default().prepare_with_layers(
            &nested_sibling,
            Some(mapping),
            &layer_plan,
            1 << 20,
        )?;
        assert_eq!(
            retained.batches.len(),
            2,
            "root layer batches must stay split around nested child record: {:?}",
            retained.batches
        );
        assert_eq!(retained.batches[0].range, 0..1);
        assert_eq!(retained.batches[1].range, 2..3);

        // 2. A LayerClip whose 2 * inset >= min(w, h) prepares to None and skips
        // the whole layer; then switching the same full-frame slot to a visible
        // layer with identical inner command must NOT reuse the skipped empty chunk.
        struct InsetBox {
            inset: f32,
            child: Option<Element>,
        }
        impl Component for InsetBox {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn take_children(&mut self) -> Vec<Element> {
                self.child.take().into_iter().collect()
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                let r = Rect::from_size(painter.size());
                painter.clip_children_shape(
                    pert_ui_runtime::LayerClip::new(r, Shape::rounded(Length::from(8)))
                        .with_inset(Length::new(self.inset)?),
                );
                Ok(())
            }
        }
        let build_inset = |inset: f32| -> Result<DisplayList, Box<dyn std::error::Error>> {
            struct Fill;
            impl Component for Fill {
                fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                    Ok(())
                }
                fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                    p.fill_rect(Rect::from_size(p.size()), Color::ACCENT);
                    Ok(())
                }
            }
            let mut ui = Runtime::new();
            ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
            ui.mount_tree(Element::new(
                "box",
                InsetBox {
                    inset,
                    child: Some(Element::new("fill", Fill)),
                },
            ))?;
            ui.flush(Duration::ZERO)?;
            Ok(ui.paint()?)
        };
        let collapsed = build_inset(40.0)?;
        let m64 = FrameMapping::new(64, 64, collapsed.viewport())?;
        let p_collapsed = plan(&collapsed, Some(&m64), 8192)?;
        assert!(
            p_collapsed.layers.is_empty(),
            "collapsed inset clip must produce zero visible layers"
        );
        let f_collapsed = RetainedGeometry::default().prepare_with_layers(
            &collapsed,
            Some(m64),
            &p_collapsed,
            1 << 20,
        )?;

        let visible = build_inset(2.0)?;
        let p_visible = plan(&visible, Some(&m64), 8192)?;
        assert_eq!(p_visible.layers.len(), 1);
        let f_visible =
            f_collapsed.prepare_with_layers(&visible, Some(m64), &p_visible, 1 << 20)?;
        assert_eq!(
            f_visible.encoded_commands(),
            1,
            "transitioning from skipped chunk to visible full-frame layer must encode the command"
        );
        assert!(
            !f_visible.layer_passes[0].batches.is_empty(),
            "visible layer pass must draw its fill"
        );
        Ok(())
    }
}
