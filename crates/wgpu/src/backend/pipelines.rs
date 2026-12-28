//! Device-wide shared GPU state, format-keyed render pipelines, and render-pass state tracking.

use super::{compat, geometry, layers, shadows, shapes, strokes, textures, wgpu};
use crate::RenderError;
use pert_ui_scene::{MaskImage, RasterImage};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

// Shape and shadow instances use the same record binding and draw a
// premultiplied quad. Only gradient shapes need a second bind group.
#[derive(Clone)]
pub(super) struct Records {
    label: &'static str,
    layout: wgpu::BindGroupLayout,
}

impl Records {
    pub(super) fn new(device: &wgpu::Device, label: &'static str) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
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
        Self { label, layout }
    }

    pub(super) fn pipeline(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        label: &str,
        shader: &wgpu::ShaderModule,
        gradient: Option<&wgpu::BindGroupLayout>,
    ) -> wgpu::RenderPipeline {
        let groups = [Some(&self.layout), gradient];
        let (fragment, layouts) = if gradient.is_some() {
            ("gradient_fragment", &groups[..])
        } else {
            ("fragment", &groups[..1])
        };
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: layouts,
            immediate_size: 0,
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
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
    }

    pub(super) fn bind(&self, device: &wgpu::Device, buffer: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(self.label),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    }
}

// Tracks the active pipeline and dynamic gradient offset within one render
// pass so consecutive batches skip redundant state calls.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ActivePipeline {
    Fill,
    Shape,
    GradientShape,
    Shadow,
    Layer,
    Stroke,
    GradientStroke,
    Mask(geometry::MaskVariant),
    Image,
    ImageOpaque,
}

#[derive(Default)]
pub(crate) struct PassState {
    pipeline: Option<ActivePipeline>,
    pub(crate) gradient_offset: Option<u32>,
}

impl PassState {
    pub(crate) fn set_pipeline<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        kind: ActivePipeline,
        pipeline: &'a wgpu::RenderPipeline,
    ) {
        if self.pipeline != Some(kind) {
            pass.set_pipeline(pipeline);
            self.pipeline = Some(kind);
            // Changing pipeline may change group 0's layout or overwrite
            // group 1, so re-bind group 1 on the next gradient draw.
            self.gradient_offset = None;
        }
    }

    pub(crate) fn set_gradients<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        binding: &'a wgpu::BindGroup,
        offset: u32,
    ) {
        if self.gradient_offset != Some(offset) {
            pass.set_bind_group(1, binding, &[offset]);
            self.gradient_offset = Some(offset);
        }
    }
}

// The immutable render pipelines of one 8-bit sRGB target format.
#[derive(Clone)]
pub(crate) struct Pipelines {
    pub(crate) fill: wgpu::RenderPipeline,
    pub(crate) clear_fill: wgpu::RenderPipeline,
    pub(crate) shapes: shapes::Pipeline,
    pub(crate) shadows: shadows::Pipeline,
    pub(crate) layers: layers::Pipeline,
    pub(crate) strokes: strokes::Pipelines,
    pub(crate) masks: textures::TexturePipelines,
    pub(crate) images: textures::TexturePipelines,
}

/// Validates that `format` is one of the 8-bit sRGB target formats supported
/// by [`SceneShared`] and `SceneRenderer`.
pub(crate) fn validate_target_format(format: wgpu::TextureFormat) -> Result<(), RenderError> {
    match format {
        wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb => Ok(()),
        other => Err(RenderError::UnsupportedGraphics(format!(
            "unsupported render target format {other:?}; expected Rgba8UnormSrgb or Bgra8UnormSrgb"
        ))),
    }
}

/// Validates that a `wgpu::Device` meets the minimum hardware limits required
/// by `pert-ui-wgpu` pipelines and coverage pages.
pub(crate) fn validate_device_limits(limits: &wgpu::Limits) -> Result<(), RenderError> {
    let min_record = shapes::RECORD_BYTES as u64;
    let check_u32 = |name: &str, actual: u32, required: u32| -> Result<(), RenderError> {
        if actual < required {
            return Err(RenderError::UnsupportedGraphics(format!(
                "device limit {name} ({actual}) is below required minimum {required}"
            )));
        }
        Ok(())
    };
    let check_u64 = |name: &str, actual: u64, required: u64| -> Result<(), RenderError> {
        if actual < required {
            return Err(RenderError::UnsupportedGraphics(format!(
                "device limit {name} ({actual}) is below required minimum {required}"
            )));
        }
        Ok(())
    };
    check_u32(
        "max_texture_dimension_2d",
        limits.max_texture_dimension_2d,
        strokes::PAGE_SIDE,
    )?;
    check_u32("max_bind_groups", limits.max_bind_groups, 2)?;
    check_u32(
        "max_bindings_per_bind_group",
        limits.max_bindings_per_bind_group,
        3,
    )?;
    check_u32(
        "max_dynamic_uniform_buffers_per_pipeline_layout",
        limits.max_dynamic_uniform_buffers_per_pipeline_layout,
        1,
    )?;
    check_u32(
        "max_sampled_textures_per_shader_stage",
        limits.max_sampled_textures_per_shader_stage,
        1,
    )?;
    check_u32(
        "max_samplers_per_shader_stage",
        limits.max_samplers_per_shader_stage,
        1,
    )?;
    check_u32(
        "max_uniform_buffers_per_shader_stage",
        limits.max_uniform_buffers_per_shader_stage,
        1,
    )?;
    check_u64(
        "max_uniform_buffer_binding_size",
        limits.max_uniform_buffer_binding_size,
        16,
    )?;
    check_u32(
        "max_storage_buffers_per_shader_stage",
        limits.max_storage_buffers_per_shader_stage,
        3,
    )?;
    compat::validate_stage_storage_limits(limits)?;
    check_u64(
        "max_storage_buffer_binding_size",
        limits.max_storage_buffer_binding_size,
        min_record,
    )?;
    check_u64("max_buffer_size", limits.max_buffer_size, min_record)?;
    check_u32("max_vertex_buffers", limits.max_vertex_buffers, 1)?;
    check_u32("max_vertex_attributes", limits.max_vertex_attributes, 3)?;
    check_u32(
        "max_vertex_buffer_array_stride",
        limits.max_vertex_buffer_array_stride,
        32,
    )?;
    check_u32("max_color_attachments", limits.max_color_attachments, 1)?;
    check_u32(
        "max_inter_stage_shader_variables",
        limits.max_inter_stage_shader_variables,
        6,
    )?;
    check_u32(
        "max_color_attachment_bytes_per_sample",
        limits.max_color_attachment_bytes_per_sample,
        8,
    )?;
    Ok(())
}

fn collect_formats(
    formats: impl IntoIterator<Item = wgpu::TextureFormat>,
) -> Result<Vec<wgpu::TextureFormat>, RenderError> {
    let mut unique = Vec::new();
    for format in formats {
        validate_target_format(format)?;
        if !unique.contains(&format) {
            unique.push(format);
        }
    }
    Ok(unique)
}

struct SceneSharedInner {
    device: wgpu::Device,
    masks: Arc<textures::Shared<MaskImage>>,
    images: Arc<textures::Shared<RasterImage>>,
    pipelines: Mutex<HashMap<wgpu::TextureFormat, Pipelines>>,
}

/// Device-wide GPU state shared across `SceneRenderer` instances targeting one
/// `wgpu::Device`.
///
/// `SceneShared` binds permanently to a single cloned `wgpu::Device` handle,
/// owns the device-wide weak content-keyed mask and image texture pools, and
/// caches render pipelines keyed by 8-bit sRGB target format
/// (`Rgba8UnormSrgb` and `Bgra8UnormSrgb`). Equal masks and images drawn on
/// separate targets sharing one `SceneShared` share one live GPU entry and
/// release when no target binds them (concurrent misses on separate threads may
/// briefly upload duplicate copies before converging on one shared live entry).
///
/// Unlike `Renderer`, constructing `SceneShared` **never** installs
/// `on_uncaptured_error` or `set_device_lost_callback` on the host's
/// `wgpu::Device`. Cloning is a cheap reference-count increment, and on native
/// targets `SceneShared` is `Send + Sync`.
///
/// Never create or drop `SceneShared` from a time-critical producer callback.
#[derive(Clone)]
pub struct SceneShared {
    inner: Arc<SceneSharedInner>,
}

/// Shows how many target formats currently have cached pipelines, without
/// printing raw device handles or texture caches.
impl std::fmt::Debug for SceneShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cached_formats = self.inner.pipelines.lock().map(|map| map.len()).ok();
        f.debug_struct("SceneShared")
            .field("cached_formats", &cached_formats)
            .finish_non_exhaustive()
    }
}

impl SceneShared {
    /// Creates device-wide shared state bound permanently to `device` and
    /// pre-warms pipelines for every format in `formats`.
    ///
    /// Supported formats are `Rgba8UnormSrgb` and `Bgra8UnormSrgb`
    /// (single-sampled, without depth attachment). Passing an empty iterator is
    /// valid; pipelines for supported formats are then built on first
    /// `SceneRenderer::new`.
    ///
    /// This constructor validates required device limits (2D texture dimension
    /// at least `2048`, storage and vertex buffer capacities, bind group
    /// limits, inter-stage shader variables, and color attachment bytes per
    /// sample) and never modifies the device's error or loss callbacks.
    #[doc = super::compat::storage_limit_note!()]
    ///
    /// # Errors
    /// - [`RenderError::UnsupportedGraphics`] when `device` does not meet
    ///   minimum required limits or any entry in `formats` is not a supported
    ///   8-bit sRGB format.
    /// - [`RenderError::Graphics`] when GPU validation fails while creating
    ///   bind group layouts, samplers, or pipelines.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(
        device: wgpu::Device,
        formats: impl IntoIterator<Item = wgpu::TextureFormat>,
    ) -> Result<Self, RenderError> {
        validate_device_limits(&device.limits())?;
        let formats = collect_formats(formats)?;
        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let masks = Arc::new(textures::Shared::new(&device, &textures::MASKS));
        let images = Arc::new(textures::Shared::new(&device, &textures::IMAGES));
        let mut pipelines = HashMap::with_capacity(formats.len());
        for format in formats {
            pipelines.insert(format, build_pipelines(&device, format, &masks, &images));
        }
        if let Some(error) = pollster::block_on(error_scope.pop()) {
            return Err(RenderError::Graphics(error.to_string()));
        }
        Ok(Self {
            inner: Arc::new(SceneSharedInner {
                device,
                masks,
                images,
                pipelines: Mutex::new(pipelines),
            }),
        })
    }

    /// Creates device-wide shared state asynchronously on WebGPU, bound
    /// permanently to `device` and pre-warming pipelines for `formats`.
    ///
    /// Validates minimum device limits and supported 8-bit sRGB formats
    /// (`Rgba8UnormSrgb` and `Bgra8UnormSrgb`), and never installs device
    /// error or loss callbacks.
    #[doc = super::compat::storage_limit_note!()]
    ///
    /// # Errors
    /// - [`RenderError::UnsupportedGraphics`] when `device` does not meet
    ///   minimum required limits or any format in `formats` is unsupported.
    /// - [`RenderError::Graphics`] when WebGPU validation fails while creating
    ///   shared layouts, samplers, or pipelines.
    #[cfg(target_arch = "wasm32")]
    pub async fn new_async(
        device: wgpu::Device,
        formats: impl IntoIterator<Item = wgpu::TextureFormat>,
    ) -> Result<Self, RenderError> {
        validate_device_limits(&device.limits())?;
        let formats = collect_formats(formats)?;
        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let masks = Arc::new(textures::Shared::new(&device, &textures::MASKS));
        let images = Arc::new(textures::Shared::new(&device, &textures::IMAGES));
        let mut pipelines = HashMap::with_capacity(formats.len());
        for format in formats {
            pipelines.insert(format, build_pipelines(&device, format, &masks, &images));
        }
        if let Some(error) = error_scope.pop().await {
            return Err(RenderError::Graphics(error.to_string()));
        }
        // `wgpu`'s WebGPU backend makes `Device` `!Send + !Sync` on `wasm32`,
        // while backend-free `wgpu30` builds leave `Device` `Send + Sync`;
        // `SceneShared` is guaranteed `Send + Sync` on native targets.
        #[allow(clippy::arc_with_non_send_sync)]
        let inner = Arc::new(SceneSharedInner {
            device,
            masks,
            images,
            pipelines: Mutex::new(pipelines),
        });
        Ok(Self { inner })
    }

    /// Returns the `wgpu::Device` this shared context is permanently bound to.
    #[must_use]
    pub fn device(&self) -> &wgpu::Device {
        &self.inner.device
    }

    pub(crate) fn masks(&self) -> &Arc<textures::Shared<MaskImage>> {
        &self.inner.masks
    }

    pub(crate) fn images(&self) -> &Arc<textures::Shared<RasterImage>> {
        &self.inner.images
    }

    // The pipelines of `format`, created on first use without holding the
    // pipeline cache mutex during GPU compilation or validation scope polling.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pipelines(&self, format: wgpu::TextureFormat) -> Result<Pipelines, RenderError> {
        validate_target_format(format)?;
        {
            let guard =
                self.inner.pipelines.lock().map_err(|_| {
                    RenderError::Graphics("pipeline cache lock was poisoned".into())
                })?;
            if let Some(cached) = guard.get(&format) {
                return Ok(cached.clone());
            }
        }
        let created = create_pipelines(
            &self.inner.device,
            format,
            &self.inner.masks,
            &self.inner.images,
        )?;
        let mut discarded = None;
        let result = {
            let mut guard =
                self.inner.pipelines.lock().map_err(|_| {
                    RenderError::Graphics("pipeline cache lock was poisoned".into())
                })?;
            match guard.entry(format) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    discarded = Some(created);
                    entry.get().clone()
                }
                std::collections::hash_map::Entry::Vacant(entry) => entry.insert(created).clone(),
            }
        };
        drop(discarded);
        Ok(result)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn pipelines_async(
        &self,
        format: wgpu::TextureFormat,
    ) -> Result<Pipelines, RenderError> {
        validate_target_format(format)?;
        {
            let guard =
                self.inner.pipelines.lock().map_err(|_| {
                    RenderError::Graphics("pipeline cache lock was poisoned".into())
                })?;
            if let Some(cached) = guard.get(&format) {
                return Ok(cached.clone());
            }
        }
        let created = create_pipelines_async(
            &self.inner.device,
            format,
            &self.inner.masks,
            &self.inner.images,
        )
        .await?;
        let mut discarded = None;
        let result = {
            let mut guard =
                self.inner.pipelines.lock().map_err(|_| {
                    RenderError::Graphics("pipeline cache lock was poisoned".into())
                })?;
            match guard.entry(format) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    discarded = Some(created);
                    entry.get().clone()
                }
                std::collections::hash_map::Entry::Vacant(entry) => entry.insert(created).clone(),
            }
        };
        drop(discarded);
        Ok(result)
    }
}

fn build_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    masks_shared: &textures::Shared<MaskImage>,
    images_shared: &textures::Shared<RasterImage>,
) -> Pipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pert-ui rectangles"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/rectangles.wgsl").into()),
    });
    let make_fill = |label, blend| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(blend),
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
    let fill = make_fill("pert-ui solid fills", wgpu::BlendState::ALPHA_BLENDING);
    let clear_fill = make_fill("pert-ui sub-viewport clear", wgpu::BlendState::REPLACE);
    let shapes = shapes::Pipeline::new(device, format);
    let masks = textures::TexturePipelines::new(
        device,
        format,
        masks_shared,
        Some(&shapes.gradient_layout),
    );
    let images = textures::TexturePipelines::new(device, format, images_shared, None);
    let shadows = shadows::Pipeline::new(device, format);
    let layers = layers::Pipeline::new(device, format);
    let strokes = strokes::Pipelines::new(device, format, &shapes.gradient_layout);
    Pipelines {
        fill,
        clear_fill,
        shapes,
        shadows,
        layers,
        strokes,
        masks,
        images,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn create_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    masks_shared: &textures::Shared<MaskImage>,
    images_shared: &textures::Shared<RasterImage>,
) -> Result<Pipelines, RenderError> {
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipelines = build_pipelines(device, format, masks_shared, images_shared);
    if let Some(error) = pollster::block_on(error_scope.pop()) {
        return Err(RenderError::Graphics(error.to_string()));
    }
    Ok(pipelines)
}

#[cfg(target_arch = "wasm32")]
async fn create_pipelines_async(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    masks_shared: &textures::Shared<MaskImage>,
    images_shared: &textures::Shared<RasterImage>,
) -> Result<Pipelines, RenderError> {
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipelines = build_pipelines(device, format, masks_shared, images_shared);
    if let Some(error) = error_scope.pop().await {
        return Err(RenderError::Graphics(error.to_string()));
    }
    Ok(pipelines)
}
