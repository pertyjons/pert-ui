//! `wgpu` 30 compatibility shim for the shared embedded GPU backend.

use crate::RenderError;

pub(crate) fn create_texture_2d(
    device: &wgpu30::Device,
    label: &'static str,
    width: u32,
    height: u32,
    format: wgpu30::TextureFormat,
    usage: wgpu30::TextureUsages,
) -> wgpu30::Texture {
    create_texture_2d_with_mips(device, label, width, height, 1, format, usage)
}

pub(crate) fn create_texture_2d_with_mips(
    device: &wgpu30::Device,
    label: &'static str,
    width: u32,
    height: u32,
    mip_level_count: u32,
    format: wgpu30::TextureFormat,
    usage: wgpu30::TextureUsages,
) -> wgpu30::Texture {
    device.create_texture(&wgpu30::TextureDescriptor {
        label: Some(label),
        size: wgpu30::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu30::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(crate) fn same_texture(a: &wgpu30::Texture, b: &wgpu30::Texture) -> bool {
    a == b
}

pub(crate) fn validate_stage_storage_limits(_limits: &wgpu30::Limits) -> Result<(), RenderError> {
    // `wgpu` 30 exposes `max_storage_buffers_per_shader_stage` (checked in the
    // shared validator) without separate vertex/fragment stage storage limits.
    Ok(())
}

macro_rules! storage_limit_note {
    () => {
        "\
Checks at least 3 storage buffers per shader stage; `wgpu` 30 does not expose \
separate vertex- and fragment-stage storage buffer limits, so vertex-stage \
storage support is verified when pipelines are created."
    };
}
pub(crate) use storage_limit_note;

#[cfg(not(target_arch = "wasm32"))]
macro_rules! scene_renderer_example {
    () => {
        "\
# Embedded host usage (`wgpu` 30)

```no_run
# use wgpu30 as wgpu;
use pert_ui_scene::{DisplayList, PhysicalExtent};
use pert_ui_wgpu::v30::{RenderError, SceneRenderer, SceneShared, TargetLoad, TargetSpec};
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
    // On wgpu 30, `Queue::submit` always returns a `SubmissionIndex`, even if
    // validation rejected the submission under a caught error handler. Only
    // call `mark_submitted` when your host knows submission succeeded (or omit
    // it conservatively so stroke coverage is re-encoded next frame).
    let _submission = queue.submit([encoder.finish()]);
    renderer.mark_submitted(frame);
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
# Embedded host usage (`wgpu` 30, WebGPU)

```no_run
# use wgpu30 as wgpu;
use pert_ui_scene::{DisplayList, PhysicalExtent};
use pert_ui_wgpu::v30::{RenderError, SceneRenderer, SceneShared, TargetLoad, TargetSpec};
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
    let _submission = queue.submit([encoder.finish()]);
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
Call this only after confirming the finished command buffer was accepted by \
`wgpu::Queue::submit`. On `wgpu` 30, `Queue::submit` returns a \
`SubmissionIndex` even when validation fails under a host-installed error \
handler or validation error scope; if submission failure cannot be ruled out, \
omit this call so stroke coverage passes are re-encoded conservatively on the \
next frame instead of skipping undrawn coverage pages."
    };
}
pub(crate) use mark_submitted_note;

macro_rules! referenced_external_textures_imports {
    () => {
        "\
# use wgpu30 as wgpu;
use pert_ui_wgpu::v30::{ExternalTextureBinding, RenderError, SceneRenderer};"
    };
}
pub(crate) use referenced_external_textures_imports;
