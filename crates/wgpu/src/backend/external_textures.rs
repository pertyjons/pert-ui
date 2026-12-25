//! Host-owned external texture bindings and per-renderer registry for
//! [`DrawCommand::DrawExternalTexture`](pert_ui_scene::DrawCommand::DrawExternalTexture).

use super::{compat, textures, wgpu};
use crate::RenderError;
use pert_ui_scene::{ExternalTextureId, RasterImage, SceneError};
use std::collections::HashMap;

/// Validates `view.texture()` metadata for an [`ExternalTextureBinding`].
///
/// Requires a single-sampled 2D texture with `TEXTURE_BINDING` usage and a
/// core-filterable floating-point color format (rejecting depth/stencil,
/// integer, multisampled, non-2D, and unfilterable float textures).
pub(crate) fn validate_external_texture_metadata(
    dimension: wgpu::TextureDimension,
    sample_count: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> Result<(), RenderError> {
    if dimension != wgpu::TextureDimension::D2 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "external texture dimension {dimension:?} is not 2D"
        )));
    }
    if sample_count != 1 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "external texture sample count {sample_count} is unsupported; single-sampled textures are required"
        )));
    }
    if !usage.contains(wgpu::TextureUsages::TEXTURE_BINDING) {
        return Err(RenderError::UnsupportedGraphics(
            "external texture is missing TextureUsages::TEXTURE_BINDING".into(),
        ));
    }
    if format.has_depth_aspect() || format.has_stencil_aspect() {
        return Err(RenderError::UnsupportedGraphics(format!(
            "external texture format {format:?} is a depth/stencil format; filterable float color format required"
        )));
    }
    match format.sample_type(None, Some(wgpu::Features::empty())) {
        Some(wgpu::TextureSampleType::Float { filterable: true }) => Ok(()),
        other => Err(RenderError::UnsupportedGraphics(format!(
            "external texture format {format:?} (sample type {other:?}) is not a filterable float color format"
        ))),
    }
}

/// Validated borrowed handle to a host-owned `wgpu::TextureView` registered
/// with [`SceneRenderer::set_external_texture`](super::scene_renderer::SceneRenderer::set_external_texture).
///
/// The underlying texture must be a single-sampled 2D texture with
/// `wgpu::TextureUsages::TEXTURE_BINDING` and a filterable float color format
/// (such as `Rgba8UnormSrgb`, `Bgra8UnormSrgb`, `Rgba8Unorm`, `Bgra8Unorm`, or
/// `Rgba16Float`). Depth/stencil, integer, multisampled, non-2D, and
/// unfilterable float textures are rejected on construction.
///
/// Shaders sample explicitly at the view's base mip level (`lod = 0.0`) so
/// multi-mip host textures match `pert-ui-cpu`'s single-level snapshots and
/// never read stale lower mips. sRGB views (`*Srgb`) decode to linear light on
/// sample; linear views (`Rgba8Unorm`, `Bgra8Unorm`, `Rgba16Float`) are read
/// directly as linear light with no tone mapping (values above `1.0` clamp at
/// the 8-bit sRGB output attachment and have no lossless parity with
/// `pert-ui-cpu`'s sRGB8 `ExternalTextureSnapshot`).
///
/// Note that `wgpu::TextureView` does not expose its own view-level usage,
/// dimension, or format overrides; callers remain responsible for passing a 2D
/// view whose own usage includes `TEXTURE_BINDING` (not restricted solely to
/// `RENDER_ATTACHMENT`) and belonging to the same `wgpu::Device` bound to
/// [`SceneShared`](super::pipelines::SceneShared).
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct ExternalTextureBinding<'a> {
    view: &'a wgpu::TextureView,
}

impl<'a> ExternalTextureBinding<'a> {
    /// Validates `view`'s underlying texture metadata and wraps it for
    /// registration with `SceneRenderer::set_external_texture`.
    ///
    /// # Errors
    /// Returns [`RenderError::UnsupportedGraphics`] when `view.texture()` is
    /// not 2D, is multisampled (`sample_count != 1`), lacks
    /// `TextureUsages::TEXTURE_BINDING`, or does not have a filterable float
    /// color format (such as depth/stencil or integer formats).
    pub fn new(view: &'a wgpu::TextureView) -> Result<Self, RenderError> {
        let texture = view.texture();
        validate_external_texture_metadata(
            texture.dimension(),
            texture.sample_count(),
            texture.format(),
            texture.usage(),
        )?;
        Ok(Self { view })
    }

    /// Returns the borrowed `wgpu::TextureView`.
    #[must_use]
    pub const fn view(self) -> &'a wgpu::TextureView {
        self.view
    }
}

struct RegisteredTexture {
    texture: wgpu::Texture,
    // Indexed by `ImageSampling`: `0 = Linear`, `1 = Nearest` (matching `textures::IMAGES`).
    bind_groups: Vec<wgpu::BindGroup>,
}

/// Per-`SceneRenderer` registry mapping [`ExternalTextureId`] handles to
/// host-owned texture bind groups and texture identities.
#[derive(Default)]
pub(crate) struct ExternalTextureRegistry {
    entries: HashMap<ExternalTextureId, RegisteredTexture>,
}

impl ExternalTextureRegistry {
    pub(crate) fn set(
        &mut self,
        device: &wgpu::Device,
        images: &textures::Shared<RasterImage>,
        id: ExternalTextureId,
        binding: ExternalTextureBinding<'_>,
    ) -> Result<(), RenderError> {
        let texture = binding.view().texture();
        validate_external_texture_metadata(
            texture.dimension(),
            texture.sample_count(),
            texture.format(),
            texture.usage(),
        )?;
        let bind_groups = images.bind_view(device, binding.view(), "pert-ui external texture");
        self.entries.insert(
            id,
            RegisteredTexture {
                texture: texture.clone(),
                bind_groups,
            },
        );
        Ok(())
    }

    pub(crate) fn remove(&mut self, id: ExternalTextureId) -> bool {
        self.entries.remove(&id).is_some()
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Preflights every `id` in `referenced` before any render pass opens:
    /// - verifies every referenced ID is registered (else
    ///   [`SceneError::UnresolvedExternalTexture`]), and
    /// - when `target_texture` is supplied, verifies no referenced texture
    ///   aliases the active render target (else [`RenderError::Graphics`]).
    pub(crate) fn preflight(
        &self,
        referenced: &[ExternalTextureId],
        target_texture: Option<&wgpu::Texture>,
    ) -> Result<(), RenderError> {
        preflight_lookup(
            referenced,
            |id| self.entries.get(&id).map(|entry| &entry.texture),
            target_texture,
            compat::same_texture,
        )
    }

    pub(crate) fn bind(
        &self,
        id: ExternalTextureId,
        filter: usize,
    ) -> Result<&wgpu::BindGroup, RenderError> {
        let entry = self.entries.get(&id).ok_or(RenderError::Drawing(
            SceneError::UnresolvedExternalTexture(id),
        ))?;
        entry
            .bind_groups
            .get(filter)
            .ok_or_else(|| RenderError::Graphics("missing external texture sampler binding".into()))
    }
}

/// Shared pure preflight check, testable without a live GPU device.
pub(crate) fn preflight_lookup<'a, T: 'a>(
    referenced: &[ExternalTextureId],
    lookup: impl Fn(ExternalTextureId) -> Option<&'a T>,
    target: Option<&T>,
    same: impl Fn(&T, &T) -> bool,
) -> Result<(), RenderError> {
    for &id in referenced {
        let Some(registered) = lookup(id) else {
            return Err(RenderError::Drawing(SceneError::UnresolvedExternalTexture(
                id,
            )));
        };
        if let Some(target) = target
            && same(registered, target)
        {
            return Err(RenderError::Graphics(format!(
                "external texture {} aliases the active render target",
                id.raw()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
