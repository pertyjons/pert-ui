//! `wgpu` 31 compatibility shim for the shared embedded GPU backend.

use crate::RenderError;

pub(crate) fn create_texture_2d(
    device: &wgpu::Device,
    label: &'static str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    create_texture_2d_with_mips(device, label, width, height, 1, format, usage)
}

pub(crate) fn create_texture_2d_with_mips(
    device: &wgpu::Device,
    label: &'static str,
    width: u32,
    height: u32,
    mip_level_count: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

pub(crate) fn same_texture(a: &wgpu::Texture, b: &wgpu::Texture) -> bool {
    a == b
}

pub(crate) fn validate_stage_storage_limits(limits: &wgpu::Limits) -> Result<(), RenderError> {
    if limits.max_storage_buffers_in_vertex_stage < 2 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "device limit max_storage_buffers_in_vertex_stage ({}) is below required minimum 2",
            limits.max_storage_buffers_in_vertex_stage
        )));
    }
    if limits.max_storage_buffers_in_fragment_stage < 3 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "device limit max_storage_buffers_in_fragment_stage ({}) is below required minimum 3",
            limits.max_storage_buffers_in_fragment_stage
        )));
    }
    Ok(())
}

macro_rules! storage_limit_note {
    () => {
        "Checks at least 3 fragment-stage and 2 vertex-stage storage buffers."
    };
}
pub(crate) use storage_limit_note;

#[cfg(not(target_arch = "wasm32"))]
macro_rules! scene_renderer_example {
    () => {
        "\
# Embedded host usage

```no_run
use pert_ui_scene::{DisplayList, PhysicalExtent};
use pert_ui_wgpu::{RenderError, SceneRenderer, SceneShared, TargetLoad, TargetSpec};
use std::sync::Arc;

fn render_into_sub_viewport(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: &wgpu::TextureView,
    format: wgpu::TextureFormat,
    attachment_size: PhysicalExtent,
    frame_extent: PhysicalExtent,
    origin: [i32; 2],
    scene: Arc<DisplayList>,
) -> Result<(), RenderError> {
    let shared = SceneShared::new(device.clone(), [format])?;
    let mut renderer = SceneRenderer::new(&shared, format)?;
    let target = TargetSpec::sub_viewport(attachment_size, frame_extent, origin);
    renderer.prepare_arc(queue, scene, target)?;
    let mut encoder = device.create_command_encoder(&Default::default());
    // Clears only the scissored sub-viewport; pixels outside stay intact.
    let frame = renderer.encode(&mut encoder, view, TargetLoad::ClearPremultiplied)?;
    let submitted = queue.submit([encoder.finish()]);
    // On native targets with wgpu 31, only mark submitted when submission succeeded.
    if submitted.is_some() {
        renderer.mark_submitted(frame);
    }
    Ok(())
}
```"
    };
}
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use scene_renderer_example;

#[cfg(target_arch = "wasm32")]
macro_rules! scene_renderer_example {
    () => {
        "\
# Embedded host usage (WebGPU)

```no_run
use pert_ui_scene::{DisplayList, PhysicalExtent};
use pert_ui_wgpu::{RenderError, SceneRenderer, SceneShared, TargetLoad, TargetSpec};
use std::sync::Arc;

async fn render_into_sub_viewport(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: &wgpu::TextureView,
    format: wgpu::TextureFormat,
    attachment_size: PhysicalExtent,
    frame_extent: PhysicalExtent,
    origin: [i32; 2],
    scene: Arc<DisplayList>,
) -> Result<(), RenderError> {
    let shared = SceneShared::new_async(device.clone(), [format]).await?;
    let mut renderer = SceneRenderer::new_async(&shared, format).await?;
    let target = TargetSpec::sub_viewport(attachment_size, frame_extent, origin);
    renderer.prepare_arc(queue, scene, target)?;
    let mut encoder = device.create_command_encoder(&Default::default());
    let frame = renderer.encode(&mut encoder, view, TargetLoad::ClearPremultiplied)?;
    // On WebGPU, `Queue::submit` always returns `None`.
    let _ = queue.submit([encoder.finish()]);
    renderer.mark_submitted(frame);
    Ok(())
}
```"
    };
}
#[cfg(target_arch = "wasm32")]
pub(crate) use scene_renderer_example;

macro_rules! mark_submitted_note {
    () => {
        "\
On native targets with `wgpu` 31, only call this when `wgpu::Queue::submit` returned \
`Some(_)`: if submission failed validation, omitting this call forces stroke coverage \
passes to be re-encoded conservatively on the next frame. (On WebGPU, `Queue::submit` \
always returns `None` and hosts call this after submitting.) Abandoning an encoder or \
omitting this call leaves the renderer usable."
    };
}
pub(crate) use mark_submitted_note;

macro_rules! referenced_external_textures_imports {
    () => {
        "\
use pert_ui_wgpu::{ExternalTextureBinding, RenderError, SceneRenderer};"
    };
}
pub(crate) use referenced_external_textures_imports;
