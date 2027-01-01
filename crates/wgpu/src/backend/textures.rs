//! Retained GPU textures for a scene's resource tables, shared device-wide.
//!
//! Each kind of resource, coverage masks and color images, has its own pipeline,
//! texture format and samplers. Uploads are keyed by the resource's public
//! content key and confirmed by equality, so equal content from different
//! allocations, scenes or targets on this device shares one texture, whatever
//! the targets' formats: the bind group layout, samplers and weak upload pool
//! of a kind live in [`Shared`], format-specific render pipelines live in
//! [`TexturePipelines`], and per-target strong bindings live in
//! [`BoundTextures`].
use super::{
    compat,
    geometry::{GRADIENT_QUAD_ATTRIBUTES, MaskVariant, VERTEX_BYTES},
    wgpu,
};
use crate::{LimitError, RenderError, ResourceKind};
use pert_ui_scene::{ExternalTextureAlpha, MaskBlend, MaskImage, RasterImage};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

// What the cache needs from a scene resource.
pub(crate) trait Pixels: Clone + PartialEq {
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    fn pixels(&self) -> &[u8];
    fn content_key(&self) -> u64;
}
impl Pixels for MaskImage {
    fn width(&self) -> u32 {
        MaskImage::width(self)
    }
    fn height(&self) -> u32 {
        MaskImage::height(self)
    }
    fn pixels(&self) -> &[u8] {
        MaskImage::pixels(self)
    }
    fn content_key(&self) -> u64 {
        MaskImage::content_key(self)
    }
}
impl Pixels for RasterImage {
    fn width(&self) -> u32 {
        RasterImage::width(self)
    }
    fn height(&self) -> u32 {
        RasterImage::height(self)
    }
    fn pixels(&self) -> &[u8] {
        RasterImage::pixels(self)
    }
    fn content_key(&self) -> u64 {
        RasterImage::content_key(self)
    }
}

// The fixed description of one resource kind.
pub(crate) struct Kind {
    pub(super) resource: ResourceKind,
    pub(super) label: &'static str,
    pub(super) shader: &'static str,
    pub(super) gradient_shader: Option<&'static str>,
    pub(super) blend: wgpu::BlendState,
    pub(super) format: wgpu::TextureFormat,
    pub(super) bytes_per_pixel: u32,
    // One bind group per filter, in this order; a batch selects one by index.
    pub(super) filters: &'static [wgpu::FilterMode],
}

// 8-bit coverage, tinted by a straight-alpha color or gradient.
pub(super) const MASKS: Kind = Kind {
    resource: ResourceKind::Mask,
    label: "coverage",
    shader: include_str!("../shaders/masks.wgsl"),
    gradient_shader: Some(concat!(
        include_str!("../shaders/gradients.wgsl"),
        "\n",
        include_str!("../shaders/gradient_masks.wgsl"),
    )),
    blend: wgpu::BlendState::ALPHA_BLENDING,
    format: wgpu::TextureFormat::R8Unorm,
    bytes_per_pixel: 1,
    filters: &[wgpu::FilterMode::Linear],
};
// Premultiplied sRGB-encoded RGBA8, decoded to linear light by the sampler.
pub(super) const IMAGES: Kind = Kind {
    resource: ResourceKind::Image,
    label: "image",
    shader: include_str!("../shaders/images.wgsl"),
    gradient_shader: None,
    blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
    format: wgpu::TextureFormat::Rgba8UnormSrgb,
    bytes_per_pixel: 4,
    filters: &[wgpu::FilterMode::Linear, wgpu::FilterMode::Nearest],
};

// Rejects a scene table whose resources exceed the texture dimension or whose
// unique bytes exceed the budget. The table is already deduplicated, so the
// sum counts unique content.
fn check_table<T: Pixels>(
    kind: ResourceKind,
    max: u32,
    budget: usize,
    table: &[T],
) -> Result<(), LimitError> {
    let mut bytes = 0usize;
    for image in table {
        let (width, height) = (image.width(), image.height());
        if width > max || height > max {
            return Err(LimitError::ResourceExtent {
                kind,
                width,
                height,
                max,
            });
        }
        bytes = bytes.saturating_add(image.pixels().len());
        if bytes > budget {
            return Err(LimitError::SceneBudget { kind });
        }
    }
    Ok(())
}

// One live upload: the content it holds and its GPU payload.
pub(super) struct Entry<T, G> {
    image: T,
    gpu: G,
}

// Every live upload of one kind, keyed by content key and confirmed by
// equality. Entries are weak: the bound tables of the renderers that draw a
// resource keep it alive, and a resource no table binds is released. Generic
// over the payload so the bookkeeping is testable without a device.
pub(super) struct Pool<T, G> {
    entries: HashMap<u64, Vec<Weak<Entry<T, G>>>>,
}
impl<T, G> Default for Pool<T, G> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}
impl<T: Pixels, G> Pool<T, G> {
    // A content key narrows the search, but only equal live images share an upload.
    fn matching(bucket: &[Weak<Entry<T, G>>], image: &T) -> Option<Arc<Entry<T, G>>> {
        bucket
            .iter()
            .filter_map(Weak::upgrade)
            .find(|entry| entry.image == *image)
    }

    // Prunes dead weak references and returns an index-aligned list of hits
    // (`Some`) and misses (`None`) for `table`.
    fn lookup(&mut self, table: &[T]) -> Vec<Option<Arc<Entry<T, G>>>> {
        self.entries.retain(|_, bucket| {
            bucket.retain(|entry| entry.strong_count() > 0);
            !bucket.is_empty()
        });
        table
            .iter()
            .map(|image| Self::matching(self.entries.get(&image.content_key())?, image))
            .collect()
    }

    // Inserts `gpu` for `image` unless an equal live entry was inserted while
    // the pool lock was released, returning the canonical live entry and any
    // unused `gpu` payload so callers can drop it outside the mutex hold.
    fn insert_or_get(&mut self, image: &T, gpu: G) -> (Arc<Entry<T, G>>, Option<G>) {
        let bucket = self.entries.entry(image.content_key()).or_default();
        bucket.retain(|entry| entry.strong_count() > 0);
        if let Some(existing) = Self::matching(bucket, image) {
            return (existing, Some(gpu));
        }
        let entry = Arc::new(Entry {
            image: image.clone(),
            gpu,
        });
        bucket.push(Arc::downgrade(&entry));
        (entry, None)
    }

    // Uploads some renderer still binds.
    #[cfg(test)]
    fn live(&self) -> usize {
        self.entries
            .values()
            .flatten()
            .filter(|entry| entry.strong_count() > 0)
            .count()
    }
}

// Resolves `table` against a mutex-protected `Pool`, keeping `upload` outside
// the lock hold and handling mutex poisoning explicitly.
fn bind_pool<T: Pixels, G>(
    pool: &Mutex<Pool<T, G>>,
    table: &[T],
    mut upload: impl FnMut(&T) -> G,
) -> Result<Vec<Arc<Entry<T, G>>>, RenderError> {
    let mut resolved = {
        let mut guard = pool
            .lock()
            .map_err(|_| RenderError::Graphics("texture pool lock was poisoned".into()))?;
        guard.lookup(table)
    };
    let mut uploaded: Vec<(usize, G)> = Vec::new();
    let mut seen_misses: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut duplicate_of: Vec<(usize, usize)> = Vec::new();
    for (index, slot) in resolved.iter().enumerate() {
        if slot.is_some() {
            continue;
        }
        let image = &table[index];
        let bucket = seen_misses.entry(image.content_key()).or_default();
        if let Some(&first) = bucket.iter().find(|&&prev| table[prev] == *image) {
            duplicate_of.push((index, first));
        } else {
            bucket.push(index);
            uploaded.push((index, upload(image)));
        }
    }
    if !uploaded.is_empty() {
        let mut discarded: Vec<G> = Vec::new();
        {
            let mut guard = pool
                .lock()
                .map_err(|_| RenderError::Graphics("texture pool lock was poisoned".into()))?;
            for (index, gpu) in uploaded {
                let (entry, unused) = guard.insert_or_get(&table[index], gpu);
                resolved[index] = Some(entry);
                if let Some(unused) = unused {
                    discarded.push(unused);
                }
            }
        }
        for (index, first) in duplicate_of {
            resolved[index] = resolved[first].clone();
        }
        drop(discarded);
    }
    resolved
        .into_iter()
        .map(|entry| {
            entry.ok_or_else(|| RenderError::Graphics("texture pool entry missing".into()))
        })
        .collect()
}

type BindGroups = Vec<wgpu::BindGroup>;

// The device-wide part of one resource kind: its bind group layout, samplers
// and weak upload pool, shared by every target and format on the device.
pub(crate) struct Shared<T> {
    kind: &'static Kind,
    layout: wgpu::BindGroupLayout,
    samplers: Vec<wgpu::Sampler>,
    pool: Mutex<Pool<T, BindGroups>>,
}
impl<T: Pixels> Shared<T> {
    pub(crate) fn new(device: &wgpu::Device, kind: &'static Kind) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(kind.label),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // Clamp-to-edge addressing is the default, which the image contract
        // requires: border pixels extend rather than wrapping around.
        let samplers = kind
            .filters
            .iter()
            .map(|&filter| {
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some(kind.label),
                    mag_filter: filter,
                    min_filter: filter,
                    ..Default::default()
                })
            })
            .collect();
        Self {
            kind,
            layout,
            samplers,
            pool: Mutex::default(),
        }
    }
    fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, image: &T) -> BindGroups {
        let size = wgpu::Extent3d {
            width: image.width(),
            height: image.height(),
            depth_or_array_layers: 1,
        };
        let texture = compat::create_texture_2d(
            device,
            self.kind.label,
            image.width(),
            image.height(),
            self.kind.format,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            image.pixels(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width() * self.kind.bytes_per_pixel),
                rows_per_image: Some(image.height()),
            },
            size,
        );
        let view = texture.create_view(&Default::default());
        self.bind_view(device, &view, self.kind.label)
    }

    pub(crate) fn bind_view(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        label: &str,
    ) -> BindGroups {
        self.samplers
            .iter()
            .map(|sampler| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                    ],
                })
            })
            .collect()
    }
    fn bind(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        table: &[T],
    ) -> Result<Vec<Arc<Entry<T, BindGroups>>>, RenderError> {
        let kind = self.kind.resource;
        check_table(
            kind,
            device.limits().max_texture_dimension_2d,
            kind.scene_budget_bytes(),
            table,
        )?;
        bind_pool(&self.pool, table, |image| self.upload(device, queue, image))
    }
    #[cfg(all(test, feature = "surface"))]
    #[allow(dead_code)]
    pub(crate) fn live_uploads(&self) -> usize {
        self.pool.lock().map(|guard| guard.live()).unwrap_or(0)
    }
}

// One target format's immutable pipelines for a resource kind.
#[derive(Clone)]
pub(crate) struct TexturePipelines {
    // Images have only the default variant in `pipelines`, plus
    // `opaque_pipeline` for `ExternalTextureAlpha::Opaque`.
    pipelines: Vec<(MaskVariant, wgpu::RenderPipeline)>,
    opaque_pipeline: Option<wgpu::RenderPipeline>,
}

impl TexturePipelines {
    pub(crate) fn new<T: Pixels>(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shared: &Shared<T>,
        gradient_layout: Option<&wgpu::BindGroupLayout>,
    ) -> Self {
        let kind = shared.kind;
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(kind.label),
            bind_group_layouts: &[Some(&shared.layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(kind.label),
            source: wgpu::ShaderSource::Wgsl(kind.shader.into()),
        });
        let build = |label: &str, vertex: &str, fragment: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: VERTEX_BYTES as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0=>Float32x2,1=>Float32x4,2=>Float32x2],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(kind.blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let variant = |blend, gradient| MaskVariant { blend, gradient };
        let mut pipelines = vec![(
            MaskVariant::default(),
            build(kind.label, "vertex", "fragment"),
        )];
        let opaque_pipeline = matches!(kind.resource, ResourceKind::Image)
            .then(|| build("opaque-external-image", "vertex", "fragment_opaque"));
        if matches!(kind.resource, ResourceKind::Mask) {
            pipelines.extend([
                (
                    variant(MaskBlend::Squared, false),
                    build("squared-coverage", "vertex", "squared"),
                ),
                (
                    variant(MaskBlend::Text, false),
                    build("text-coverage", "text_vertex", "text_fragment"),
                ),
            ]);
        }
        if let (Some(gradients), Some(wgsl)) = (gradient_layout, kind.gradient_shader) {
            let grad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("gradient-coverage"),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
            let grad_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("gradient-coverage"),
                bind_group_layouts: &[Some(&shared.layout), Some(gradients)],
                immediate_size: 0,
            });
            let build_grad = |label: &str, fragment: &str| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&grad_layout),
                    vertex: wgpu::VertexState {
                        module: &grad_shader,
                        entry_point: Some("vertex"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: VERTEX_BYTES as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &GRADIENT_QUAD_ATTRIBUTES,
                        })],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &grad_shader,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
            pipelines.extend([
                (
                    variant(MaskBlend::Linear, true),
                    build_grad("gradient-coverage", "fragment"),
                ),
                (
                    variant(MaskBlend::Text, true),
                    build_grad("gradient-text-coverage", "text_fragment"),
                ),
                (
                    variant(MaskBlend::Squared, true),
                    build_grad("gradient-squared-coverage", "squared"),
                ),
            ]);
        }
        Self {
            pipelines,
            opaque_pipeline,
        }
    }

    // The pipeline that draws this kind of resource as `variant`.
    pub(crate) fn pipeline(
        &self,
        variant: MaskVariant,
    ) -> Result<&wgpu::RenderPipeline, RenderError> {
        self.pipelines
            .iter()
            .find_map(|(built, pipeline)| (*built == variant).then_some(pipeline))
            .ok_or_else(|| RenderError::Graphics(format!("missing pipeline for {variant:?}")))
    }

    // The pipeline that draws an image or external texture under `alpha`.
    pub(crate) fn image_pipeline(
        &self,
        alpha: ExternalTextureAlpha,
    ) -> Result<&wgpu::RenderPipeline, RenderError> {
        match alpha {
            ExternalTextureAlpha::Premultiplied => self.pipeline(MaskVariant::default()),
            ExternalTextureAlpha::Opaque => self
                .opaque_pipeline
                .as_ref()
                .ok_or_else(|| RenderError::Graphics("missing opaque image pipeline".into())),
            _ => Err(RenderError::UnsupportedGraphics(
                "unknown external texture alpha mode".into(),
            )),
        }
    }
}

// One target's strong references to the textures its prepared scene binds.
pub(crate) struct BoundTextures<T> {
    shared: Arc<Shared<T>>,
    // Index-aligned with the prepared scene's resource table; holding the
    // entries here is what keeps them alive while the scene uses them.
    bound: Vec<Arc<Entry<T, BindGroups>>>,
}

impl<T: Pixels> BoundTextures<T> {
    pub(crate) fn new(shared: Arc<Shared<T>>) -> Self {
        Self {
            shared,
            bound: Vec::new(),
        }
    }

    // Binds every resource of a scene table, uploading only content that no
    // target on this device holds yet. A failure leaves the previous binding.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        table: &[T],
    ) -> Result<(), RenderError> {
        self.bound = self.shared.bind(device, queue, table)?;
        Ok(())
    }

    // The bind group of a scene table index with the filter at `filter`.
    pub(crate) fn bind(
        &self,
        index: usize,
        filter: usize,
    ) -> Result<&wgpu::BindGroup, RenderError> {
        self.bound
            .get(index)
            .and_then(|entry| entry.gpu.get(filter))
            .ok_or_else(|| {
                RenderError::Graphics(format!("missing {} resource", self.shared.kind.label))
            })
    }

    #[cfg(all(test, feature = "surface"))]
    #[allow(dead_code)]
    pub(crate) fn live_uploads(&self) -> usize {
        self.shared.live_uploads()
    }
}

#[cfg(test)]
mod tests;
