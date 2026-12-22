//! The render pipelines of each surface format and the pass state that switches them.

use crate::{RenderError, layers, shadows, shapes, strokes, textures};
use pert_ui_scene::{MaskImage, RasterImage};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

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
    Mask,
    GradientMask,
    SquaredMask,
    GradientSquaredMask,
    TextMask,
    GradientTextMask,
    Image,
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

// The pipelines of one surface format, bound to the device-wide texture caches.
#[derive(Clone)]
pub(crate) struct Pipelines {
    pub(crate) fill: wgpu::RenderPipeline,
    pub(crate) shapes: shapes::Pipeline,
    pub(crate) shadows: shadows::Pipeline,
    pub(crate) layers: layers::Pipeline,
    pub(crate) strokes: strokes::Pipelines,
    pub(crate) masks: textures::Textures<MaskImage>,
    pub(crate) images: textures::Textures<RasterImage>,
}
// Device-wide state every renderer made from one `Renderer::new` shares: the
// texture caches of both resource kinds, whatever their surfaces' formats, and
// the pipelines of each surface format.
pub(crate) struct Shared {
    masks: Rc<textures::Shared<MaskImage>>,
    images: Rc<textures::Shared<RasterImage>>,
    pipelines: RefCell<HashMap<wgpu::TextureFormat, Pipelines>>,
}
impl Shared {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self, RenderError> {
        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let masks = Rc::new(textures::Shared::new(device, &textures::MASKS));
        let images = Rc::new(textures::Shared::new(device, &textures::IMAGES));
        if let Some(error) = pollster::block_on(error_scope.pop()) {
            return Err(RenderError::Graphics(error.to_string()));
        }
        Ok(Self {
            masks,
            images,
            pipelines: RefCell::default(),
        })
    }
    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn new_async(device: &wgpu::Device) -> Result<Self, RenderError> {
        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let masks = Rc::new(textures::Shared::new(device, &textures::MASKS));
        let images = Rc::new(textures::Shared::new(device, &textures::IMAGES));
        if let Some(error) = error_scope.pop().await {
            return Err(RenderError::Graphics(error.to_string()));
        }
        Ok(Self {
            masks,
            images,
            pipelines: RefCell::default(),
        })
    }
    // The pipelines of `format`, created on first use.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pipelines(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<Pipelines, RenderError> {
        if let Some(cached) = self.pipelines.borrow().get(&format) {
            return Ok(cached.clone());
        }
        let created = create_pipelines(device, format, self)?;
        self.pipelines.borrow_mut().insert(format, created.clone());
        Ok(created)
    }
    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn pipelines_async(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<Pipelines, RenderError> {
        if let Some(cached) = self.pipelines.borrow().get(&format) {
            return Ok(cached.clone());
        }
        let created = create_pipelines_async(device, format, self).await?;
        self.pipelines.borrow_mut().insert(format, created.clone());
        Ok(created)
    }
}

fn build_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shared: &Shared,
) -> Pipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pert-ui rectangles"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rectangles.wgsl").into()),
    });
    let fill = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("pert-ui solid fills"),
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
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let shapes = shapes::Pipeline::new(device, format);
    let masks =
        textures::Textures::new(device, format, &shared.masks, Some(&shapes.gradient_layout));
    let images = textures::Textures::new(device, format, &shared.images, None);
    let shadows = shadows::Pipeline::new(device, format);
    let layers = layers::Pipeline::new(device, format);
    let strokes = strokes::Pipelines::new(device, format, &shapes.gradient_layout);
    Pipelines {
        fill,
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
    shared: &Shared,
) -> Result<Pipelines, RenderError> {
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipelines = build_pipelines(device, format, shared);
    if let Some(error) = pollster::block_on(error_scope.pop()) {
        return Err(RenderError::Graphics(error.to_string()));
    }
    Ok(pipelines)
}
#[cfg(target_arch = "wasm32")]
async fn create_pipelines_async(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    shared: &Shared,
) -> Result<Pipelines, RenderError> {
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipelines = build_pipelines(device, format, shared);
    if let Some(error) = error_scope.pop().await {
        return Err(RenderError::Graphics(error.to_string()));
    }
    Ok(pipelines)
}
