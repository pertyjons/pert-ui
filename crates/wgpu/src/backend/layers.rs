//! Depth-stratified, content-tight, non-PoT sRGB layer atlases and composite
//! pipeline for [`DrawCommand::PushLayer`] / [`DrawCommand::PopLayer`].
use super::{
    compat,
    geometry::{pack_corner_kinds, record_bytes},
    pipelines::Records,
    wgpu,
};
use crate::RenderError;
use pert_ui_scene::{
    DisplayList, DrawCommand, FrameMapping, LimitError, Opacity, PreparedLayer, PreparedShape,
    ShapeParameters,
};

/// Size of one `LayerRecord` in bytes (6 × `vec4`, matching `layer_composite.wgsl`).
pub(super) const RECORD_BYTES: usize = 96;

/// Maximum GPU bytes allocated across isolated layer atlas pages (256 MiB).
pub(super) const LAYER_BUDGET: u64 = 256 * 1024 * 1024;

/// Placement of frame physical pixels inside a render attachment (either the
/// root surface or a packed region on an isolated layer atlas page).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TargetPlacement {
    /// Destination attachment dimensions in physical pixels.
    pub(super) page_size: [u32; 2],
    /// Integer pixel shift `(ax - x0, ay - y0)` added to frame physical
    /// coordinates to land in the attachment (the root target's `origin` for
    /// the root pass, or the atlas tile offset for an isolated layer pass).
    pub(super) shift: [i32; 2],
}

impl TargetPlacement {
    pub(super) fn from_target(target: crate::TargetSpec) -> Self {
        Self {
            page_size: [
                target.attachment_size().width(),
                target.attachment_size().height(),
            ],
            shift: target.origin(),
        }
    }

    #[cfg(test)]
    pub(super) fn root(mapping: Option<&FrameMapping>) -> Self {
        Self {
            page_size: mapping.map_or([0, 0], |m| [m.frame_width(), m.frame_height()]),
            shift: [0, 0],
        }
    }

    /// The first corner of a frame `span` in attachment pixels.
    pub(super) fn origin_of(self, [x0, y0, _, _]: [u32; 4]) -> [f32; 2] {
        [
            (i64::from(x0) + i64::from(self.shift[0])) as f32,
            (i64::from(y0) + i64::from(self.shift[1])) as f32,
        ]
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
        frame: [u32; 2],
    ) -> [f32; 4] {
        if self.shift == [0, 0] && frame == self.page_size {
            return [
                (2.0 * left / logical[0] - 1.0) as f32,
                (1.0 - 2.0 * top / logical[1]) as f32,
                (2.0 * right / logical[0] - 1.0) as f32,
                (1.0 - 2.0 * bottom / logical[1]) as f32,
            ];
        }
        let [fw, fh] = frame.map(f64::from);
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
    /// Dynamic uniform shifts for `gradients::Table`: slot `0` is the root
    /// placement shift (`[origin.x, origin.y]`), followed by `[shift.x, shift.y]`
    /// for each visible layer pass.
    pub(super) gradient_shifts: Vec<[f32; 2]>,
}

impl Plan {
    pub(super) fn has_layers(&self) -> bool {
        !self.command_targets.is_empty()
    }
}

fn round_up_64(value: u32, cap: u32) -> u32 {
    value.div_ceil(64).saturating_mul(64).min(cap).max(value)
}

/// A visible layer and, once packed, its place in an atlas page.
struct RawLayer {
    parent_pass_id: usize,
    depth: u32,
    span: [u32; 4],
    clip: Option<PreparedShape>,
    opacity: Opacity,
    page_id: usize,
    atlas_origin: [u32; 2],
}

impl RawLayer {
    fn size(&self) -> [u32; 2] {
        let [x0, y0, x1, y1] = self.span;
        [x1 - x0, y1 - y0]
    }
}

/// A page being filled, one shelf of layers below the other.
struct OpenPage {
    used: [u32; 2],
    // The next free corner on the current shelf and that shelf's height.
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
}

impl OpenPage {
    fn starting_with([width, height]: [u32; 2]) -> Self {
        Self {
            used: [width, height],
            shelf_x: width,
            shelf_y: 0,
            shelf_h: height,
        }
    }

    /// Places a layer no larger than `cap`, the page's largest size, on the
    /// current shelf or a new one and returns its corner; `None` when the page
    /// has no room for it.
    fn place(&mut self, [width, height]: [u32; 2], cap: [u32; 2]) -> Option<[u32; 2]> {
        if self.shelf_x + width > cap[0] || self.shelf_y + height > cap[1] {
            let below = self.shelf_y + self.shelf_h;
            if below + height > cap[1] {
                return None;
            }
            self.shelf_x = 0;
            self.shelf_y = below;
            self.shelf_h = 0;
        }
        let origin = [self.shelf_x, self.shelf_y];
        self.shelf_x += width;
        self.shelf_h = self.shelf_h.max(height);
        self.used[0] = self.used[0].max(self.shelf_x);
        self.used[1] = self.used[1].max(self.shelf_y + self.shelf_h);
        Some(origin)
    }
}

/// Packs the layers of each depth into 64-pixel-aligned pages no larger than
/// the frame or `max_texture_dim`, and checks their bytes against
/// [`LAYER_BUDGET`].
fn pack_pages(
    layers: &mut [RawLayer],
    max_depth: u32,
    frame: [u32; 2],
    max_texture_dim: u32,
) -> Result<Vec<PageSpec>, LimitError> {
    let cap = frame.map(|side| side.min(max_texture_dim));
    let mut pages: Vec<PageSpec> = Vec::new();
    for depth in 1..=max_depth {
        let mut at_depth: Vec<&mut RawLayer> = layers
            .iter_mut()
            .filter(|layer| layer.depth == depth)
            .collect();
        // Tallest first reduces shelf waste.
        at_depth.sort_by_key(|layer| std::cmp::Reverse(layer.size()[1]));
        let first_page = pages.len();
        let mut open_pages: Vec<OpenPage> = Vec::new();
        for layer in at_depth {
            let size = layer.size();
            if size[0] > cap[0] || size[1] > cap[1] {
                return Err(LimitError::SurfaceExtent {
                    width: size[0],
                    height: size[1],
                    max: max_texture_dim,
                });
            }
            let placed = open_pages
                .iter_mut()
                .enumerate()
                .find_map(|(page, open)| Some((page, open.place(size, cap)?)));
            let (page, origin) = placed.unwrap_or_else(|| {
                open_pages.push(OpenPage::starting_with(size));
                (open_pages.len() - 1, [0, 0])
            });
            layer.page_id = first_page + page;
            layer.atlas_origin = origin;
        }
        pages.extend(open_pages.into_iter().map(|page| PageSpec {
            depth,
            width: round_up_64(page.used[0], cap[0]),
            height: round_up_64(page.used[1], cap[1]),
        }));
    }
    let bytes = pages.iter().fold(0u64, |bytes, page| {
        bytes.saturating_add(
            u64::from(page.width)
                .saturating_mul(u64::from(page.height))
                .saturating_mul(4),
        )
    });
    if bytes > LAYER_BUDGET {
        return Err(LimitError::LayerBudget {
            bytes,
            max: LAYER_BUDGET,
        });
    }
    Ok(pages)
}

/// The record that composites `layer`, drawn at `child`, into `parent`'s
/// attachment, in whose coordinates it is.
fn composite_record(
    layer: &RawLayer,
    parent: TargetPlacement,
    child: TargetPlacement,
) -> Result<[u8; RECORD_BYTES], RenderError> {
    let mut groups = [[0.0f32; 4]; 5];
    let mut kinds = 0;
    groups[0] = parent.ndc_u32(layer.span);
    groups[1][2] = layer.opacity.get();
    groups[2][0] = (i64::from(child.shift[0]) - i64::from(parent.shift[0])) as f32;
    groups[2][1] = (i64::from(child.shift[1]) - i64::from(parent.shift[1])) as f32;
    if let Some(clip) = &layer.clip {
        let ShapeParameters::Rect { outer, .. } = clip.parameters() else {
            return Err(RenderError::UnsupportedGraphics(
                "non-rectangular layer clip".into(),
            ));
        };
        let [x, y] = parent.origin_of(clip.span());
        groups[1] = [x, y, layer.opacity.get(), 1.0];
        groups[3] = outer.edges();
        groups[4] = outer.corners().map(|corner| corner.size());
        kinds = pack_corner_kinds(&outer)?;
    }
    Ok(record_bytes(&groups, [kinds, 0, 0, 0]))
}

/// Validates layer commands, prepares shaped clips, packs depth-stratified
/// non-PoT atlas pages, checks `LAYER_BUDGET`, and produces per-command
/// target placements.
pub(super) fn plan(
    scene: &DisplayList,
    mapping: Option<&FrameMapping>,
    root_target: TargetPlacement,
    max_texture_dim: u32,
) -> Result<Plan, RenderError> {
    let mut gradient_shifts = vec![root_target.shift.map(|shift| shift as f32)];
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
            gradient_shifts,
        });
    }

    // Pass `0` is the root and pass `n` draws `raw_layers[n - 1]`; a layer that
    // shows nothing has no pass.
    let prepared = PreparedLayer::of_scene(scene, mapping)?;
    let mut raw_layers: Vec<RawLayer> = Vec::new();
    let mut passes: Vec<Option<usize>> = Vec::with_capacity(prepared.len());
    for layer in &prepared {
        let parent = layer.parent().map_or(Some(0), |parent| passes[parent]);
        let (Some(parent_pass_id), Some(span)) = (parent, layer.span()) else {
            passes.push(None);
            continue;
        };
        raw_layers.push(RawLayer {
            parent_pass_id,
            depth: layer.depth(),
            span,
            clip: layer.clip().copied(),
            opacity: layer.opacity(),
            page_id: 0,
            atlas_origin: [0, 0],
        });
        passes.push(Some(raw_layers.len()));
    }
    let max_depth = raw_layers
        .iter()
        .map(|layer| layer.depth)
        .max()
        .unwrap_or(0);
    let frame = mapping.map_or([0, 0], |m| [m.frame_width(), m.frame_height()]);
    let pages = pack_pages(&mut raw_layers, max_depth, frame, max_texture_dim)?;

    // Each pass's placement; a layer's parent comes before it.
    let mut placements = Vec::with_capacity(raw_layers.len() + 1);
    placements.push(root_target);
    let mut layers = Vec::with_capacity(raw_layers.len());
    for (index, layer) in raw_layers.iter().enumerate() {
        let page = pages[layer.page_id];
        let [x, y] = layer.atlas_origin;
        let placement = TargetPlacement {
            page_size: [page.width, page.height],
            shift: [
                x as i32 - layer.span[0] as i32,
                y as i32 - layer.span[1] as i32,
            ],
        };
        let [width, height] = layer.size();
        layers.push(PlannedLayer {
            parent_pass_id: layer.parent_pass_id,
            depth: layer.depth,
            page_id: layer.page_id,
            scissor: [x, y, width, height],
            gradient_slot: (index + 1) as u32,
            record: composite_record(layer, placements[layer.parent_pass_id], placement)?,
        });
        placements.push(placement);
        gradient_shifts.push(placement.shift.map(|shift| shift as f32));
    }

    // Without a frame nothing draws, layers or not.
    let root = mapping.map(|_| 0);
    let mut passes = passes.into_iter();
    let mut open: Vec<Option<usize>> = Vec::new();
    let command_targets = scene
        .commands()
        .iter()
        .map(|command| match command {
            DrawCommand::PushLayer { .. } => {
                open.push(passes.next().flatten());
                CommandTarget::Push
            }
            DrawCommand::PopLayer => match open.pop().flatten() {
                Some(pass_id) => CommandTarget::PopVisible {
                    layer_index: pass_id - 1,
                },
                None => CommandTarget::PopSkipped,
            },
            _ => match open.last().copied().unwrap_or(root) {
                Some(pass_id) => CommandTarget::Draw {
                    pass_id,
                    placement: placements[pass_id],
                },
                None => CommandTarget::Skip,
            },
        })
        .collect();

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
pub(crate) struct Pipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) records: Records,
    page_layout: wgpu::BindGroupLayout,
}

impl Pipeline {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let label = "pert-ui layer composite";
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/sdf.wgsl"),
                    "\n",
                    include_str!("../shaders/layer_composite.wgsl"),
                )
                .into(),
            ),
        });
        let records = Records::new(device, "pert-ui layer records");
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
        let pipeline = records.pipeline(
            device,
            format,
            label,
            &shader,
            "fragment",
            Some(&page_layout),
        );
        Self {
            pipeline,
            records,
            page_layout,
        }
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
        self.pages.truncate(specs.len());
        for (i, spec) in specs.iter().enumerate() {
            let reuse = self.pages.get(i).is_some_and(|p| {
                p.format == format && p.width == spec.width && p.height == spec.height
            });
            if reuse {
                continue;
            }
            let texture = compat::create_texture_2d(
                device,
                "pert-ui layer atlas page",
                spec.width,
                spec.height,
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let view = texture.create_view(&Default::default());
            let binding = pipeline.bind_page(device, &view);
            let page = PageTexture {
                _texture: texture,
                view,
                binding,
                width: spec.width,
                height: spec.height,
                format,
            };
            match self.pages.get_mut(i) {
                Some(slot) => *slot = page,
                None => self.pages.push(page),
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
mod tests;
