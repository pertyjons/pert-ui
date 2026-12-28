//! Surface-free, per-target GPU scene renderer for embedded and host-owned
//! `wgpu` integration.

use super::{
    external_textures::{ExternalTextureBinding, ExternalTextureRegistry},
    geometry::{
        Batch, MaskVariant, Source, collect_external_textures, frame_mapping, prepared_for,
        push_quad,
    },
    gradients, layers,
    pipelines::{ActivePipeline, PassState, Pipelines, SceneShared},
    retained::{RetainedGeometry, upload_retained_buffer, upload_storage_binding},
    strokes, textures, wgpu,
};
use crate::{
    EncodedFrame, RenderError, TargetLoad, TargetSpec,
    target::{ClearKind, PreparedScene, PreparedState, clear_quad_range, validate_target_spec},
};
use pert_ui_scene::{
    Color, DisplayList, ExternalTextureAlpha, ExternalTextureId, LimitError, MaskImage, RasterImage,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RootPassPlan {
    pub(crate) scissor: [u32; 4],
    pub(crate) load_op: wgpu::LoadOp<wgpu::Color>,
    pub(crate) sub_viewport_clear: Option<ClearKind>,
}

pub(crate) fn clear_color(color: Color, kind: ClearKind) -> wgpu::Color {
    let [r, g, b, a] = color.channels().map(f64::from);
    match kind {
        ClearKind::Opaque => wgpu::Color { r, g, b, a: 1.0 },
        ClearKind::Premultiplied => wgpu::Color {
            r: r * a,
            g: g * a,
            b: b * a,
            a,
        },
    }
}

pub(crate) fn root_pass_plan(
    target: TargetSpec,
    background: Color,
    load: TargetLoad,
) -> Option<RootPassPlan> {
    let scissor = target.visible_rect()?;
    let (load_op, sub_viewport_clear) = match load {
        TargetLoad::Load => (wgpu::LoadOp::Load, None),
        TargetLoad::ClearOpaque => {
            if target.is_full_attachment() {
                (
                    wgpu::LoadOp::Clear(clear_color(background, ClearKind::Opaque)),
                    None,
                )
            } else {
                (wgpu::LoadOp::Load, Some(ClearKind::Opaque))
            }
        }
        TargetLoad::ClearPremultiplied => {
            if target.is_full_attachment() {
                (
                    wgpu::LoadOp::Clear(clear_color(background, ClearKind::Premultiplied)),
                    None,
                )
            } else {
                (wgpu::LoadOp::Load, Some(ClearKind::Premultiplied))
            }
        }
    };
    Some(RootPassPlan {
        scissor,
        load_op,
        sub_viewport_clear,
    })
}

// Encodes two 6-vertex quads covering `target.visible_rect()` in attachment
// NDC when `target` is a visible sub-viewport: vertices `0..6` hold the opaque
// linear background (`[r, g, b, 1.0]`) and vertices `6..12` hold the
// premultiplied linear background (`[r * a, g * a, b * a, a]`). Both are drawn
// with `BlendState::REPLACE` under the root scissor rect so pixels outside the
// sub-viewport are preserved.
pub(crate) fn build_clear_quad(target: TargetSpec, background: Color) -> Vec<u8> {
    let Some([vx, vy, vw, vh]) = target.visible_rect() else {
        return Vec::new();
    };
    if target.is_full_attachment() {
        return Vec::new();
    }
    let placement = layers::TargetPlacement {
        page_size: [
            target.attachment_size().width(),
            target.attachment_size().height(),
        ],
        shift: [0, 0],
    };
    let [l, t, r, b] = placement.ndc_u32([vx, vy, vx + vw, vy + vh]);
    let [red, green, blue, alpha] = background.channels();
    let opaque = [red, green, blue, 1.0];
    let premul = [red * alpha, green * alpha, blue * alpha, alpha];
    let mut bytes = Vec::with_capacity(12 * 32);
    for [cr, cg, cb, ca] in [opaque, premul] {
        push_quad(
            &mut bytes,
            [[l, t], [l, b], [r, t], [r, t], [l, b], [r, b]]
                .map(|[x, y]| [x, y, cr, cg, cb, ca, 0.0, 0.0]),
        );
    }
    bytes
}

pub(crate) fn validate_view_metadata(
    expected_format: wgpu::TextureFormat,
    target: TargetSpec,
    dimension: wgpu::TextureDimension,
    sample_count: u32,
    texture_format: wgpu::TextureFormat,
    texture_size: wgpu::Extent3d,
    mip_level_count: u32,
) -> Result<(), RenderError> {
    if dimension != wgpu::TextureDimension::D2 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "target view texture dimension {dimension:?} is not 2D"
        )));
    }
    if sample_count != 1 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "target view sample count {sample_count} is unsupported; single-sampled targets are required"
        )));
    }
    if texture_format.add_srgb_suffix() != expected_format {
        return Err(RenderError::UnsupportedGraphics(format!(
            "target view texture format {texture_format:?} is incompatible with renderer format {expected_format:?}"
        )));
    }
    let expected = target.attachment_size();
    let size_ok = if mip_level_count <= 1 {
        texture_size.width == expected.width() && texture_size.height == expected.height()
    } else {
        expected.width() <= texture_size.width && expected.height() <= texture_size.height
    };
    if !size_ok {
        return Err(RenderError::Graphics(format!(
            "target view texture extent {}x{} (mips: {mip_level_count}) does not match prepared attachment_size {}x{}",
            texture_size.width,
            texture_size.height,
            expected.width(),
            expected.height(),
        )));
    }
    Ok(())
}

/// Per-target GPU renderer that prepares a backend-independent [`DisplayList`]
/// and encodes its render passes onto a host-supplied `wgpu::TextureView`.
///
/// Unlike `Renderer`, `SceneRenderer` owns no window,
/// `wgpu::Instance`, `wgpu::Surface`, `wgpu::Adapter`, or `wgpu::Queue`, and
/// never submits command buffers or installs device error callbacks. Hosts with
/// their own rendering loop create one [`SceneShared`] per `wgpu::Device` and
/// one `SceneRenderer` per render target sharing it.
///
/// On native targets [`SceneShared`], `SceneRenderer`, [`TargetSpec`],
/// [`TargetLoad`], and [`EncodedFrame`] are all `Send + Sync`. Use one
/// `SceneRenderer` per target per `queue.submit(...)` call: preparing a second
/// scene before submitting the first command buffer overwrites the target's
/// retained vertex and record buffers. Never call preparation or encoding from
/// a time-critical producer callback.
///
/// # Lifecycle
///
/// 1. Construct with `SceneRenderer::new` (native) or
///    `SceneRenderer::new_async` (`wasm32`). A fresh renderer starts
///    unprepared; calling [`Self::encode`] before a successful preparation
///    returns [`RenderError::NotPrepared`] without modifying the encoder.
/// 2. Call [`Self::prepare`] or [`Self::prepare_arc`] with a [`TargetSpec`].
///    Equal unlowered scenes with the same target skip vector fill lowering
///    and buffer encoding (`prepare_arc` checks `Arc::ptr_eq` first in O(1)).
///    Any failure clears prepared state so [`Self::encode`] fails with
///    [`RenderError::NotPrepared`] until a later preparation succeeds.
/// 3. Call [`Self::encode`] with a [`TargetLoad`] policy to record passes and
///    obtain an [`EncodedFrame`] token.
/// 4. Submit the command buffer to `queue` and call
///    [`Self::mark_submitted`] with the token.
///
#[doc = super::compat::scene_renderer_example!()]
pub struct SceneRenderer {
    shared: SceneShared,
    format: wgpu::TextureFormat,
    pub(crate) pipelines: Pipelines,
    pub(crate) bound_masks: textures::BoundTextures<MaskImage>,
    pub(crate) bound_images: textures::BoundTextures<RasterImage>,
    external_textures: ExternalTextureRegistry,
    pub(crate) vertices: Option<wgpu::Buffer>,
    clear_vertices: Option<wgpu::Buffer>,
    clear_bytes: Vec<u8>,
    // The storage buffer of shape records and its binding.
    records: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    // The storage buffer of shadow records and its binding.
    shadow_records: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    // The storage buffer of layer composite records and its binding.
    layer_records: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    pub(crate) gradients: gradients::Table,
    pub(crate) atlas: strokes::Atlas,
    layer_atlas: layers::Atlas,
    state: PreparedState,
    pub(crate) rasterizer: pert_ui_scene::VectorRasterizer,
    pub(crate) encoded: RetainedGeometry,
}

#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SceneShared>();
    assert_send_sync::<SceneRenderer>();
    assert_send_sync::<TargetSpec>();
    assert_send_sync::<TargetLoad>();
    assert_send_sync::<EncodedFrame>();
};

/// Shows the target texture format, prepared status, and last prepared target
/// placement, not the device, buffers, or retained geometry.
impl std::fmt::Debug for SceneRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneRenderer")
            .field("format", &self.format)
            .field("prepared", &self.state.is_prepared())
            .field("target", &self.state.target())
            .field("external_textures", &self.external_textures.len())
            .finish_non_exhaustive()
    }
}

impl SceneRenderer {
    /// The most bytes of coverage pages one frame's strokes may use: 128 MiB.
    ///
    /// The first coverage page is always allowed even when a target's own page
    /// exceeds this budget; any further page beyond the budget is refused with
    /// [`LimitError::StrokeCoverage`]. Matches `Renderer::STROKE_COVERAGE_BUDGET`.
    pub const STROKE_COVERAGE_BUDGET: u64 = strokes::COVERAGE_BUDGET;

    /// Byte budget for isolated layer atlas textures (256 MiB); scenes
    /// exceeding it fail with [`LimitError::LayerBudget`].
    ///
    /// Matches `Renderer::LAYER_BUDGET`.
    pub const LAYER_BUDGET: u64 = layers::LAYER_BUDGET;

    /// Creates a per-target scene renderer backed by `shared` for targets with
    /// the 8-bit sRGB texture format `format`.
    ///
    /// Reuses cached pipelines from `shared` when `format` was already built,
    /// or builds and caches them on first use. The new renderer starts
    /// unprepared until [`Self::prepare`] or [`Self::prepare_arc`] succeeds.
    ///
    /// # Errors
    /// - [`RenderError::UnsupportedGraphics`] when `format` is not a supported
    ///   8-bit sRGB format (`Rgba8UnormSrgb` or `Bgra8UnormSrgb`).
    /// - [`RenderError::Graphics`] when GPU pipeline validation fails or the
    ///   shared pipeline cache lock is poisoned.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(shared: &SceneShared, format: wgpu::TextureFormat) -> Result<Self, RenderError> {
        let pipelines = shared.pipelines(format)?;
        Ok(Self::from_parts(shared.clone(), format, pipelines))
    }

    /// Creates a per-target scene renderer asynchronously on WebGPU, backed by
    /// `shared` for targets with the 8-bit sRGB texture format `format`.
    ///
    /// Reuses cached pipelines from `shared` when `format` was pre-warmed, or
    /// creates and validates them asynchronously on first use. The new renderer
    /// starts unprepared until [`Self::prepare`] or [`Self::prepare_arc`]
    /// succeeds.
    ///
    /// # Errors
    /// - [`RenderError::UnsupportedGraphics`] when `format` is not a supported
    ///   8-bit sRGB format.
    /// - [`RenderError::Graphics`] when WebGPU pipeline validation fails or the
    ///   shared pipeline cache lock is poisoned.
    #[cfg(target_arch = "wasm32")]
    pub async fn new_async(
        shared: &SceneShared,
        format: wgpu::TextureFormat,
    ) -> Result<Self, RenderError> {
        let pipelines = shared.pipelines_async(format).await?;
        Ok(Self::from_parts(shared.clone(), format, pipelines))
    }

    fn from_parts(shared: SceneShared, format: wgpu::TextureFormat, pipelines: Pipelines) -> Self {
        let bound_masks = textures::BoundTextures::new(shared.masks().clone());
        let bound_images = textures::BoundTextures::new(shared.images().clone());
        Self {
            shared,
            format,
            pipelines,
            bound_masks,
            bound_images,
            external_textures: ExternalTextureRegistry::default(),
            vertices: None,
            clear_vertices: None,
            clear_bytes: Vec::new(),
            records: None,
            shadow_records: None,
            layer_records: None,
            gradients: Default::default(),
            atlas: Default::default(),
            layer_atlas: Default::default(),
            state: Default::default(),
            rasterizer: Default::default(),
            encoded: Default::default(),
        }
    }

    /// Returns the 8-bit sRGB texture format this renderer encodes for.
    #[must_use]
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Returns the device-wide [`SceneShared`] handle backing this renderer.
    #[must_use]
    pub fn shared(&self) -> &SceneShared {
        &self.shared
    }

    /// Returns the linear background color of the currently prepared scene, or
    /// [`Color::BACKGROUND`] while unprepared (before the first successful
    /// [`Self::prepare`] / [`Self::prepare_arc`], or after a failed
    /// preparation).
    #[must_use]
    pub fn background(&self) -> Color {
        self.state.background()
    }

    /// Returns the unique external texture IDs referenced by the prepared
    /// scene, in order of first occurrence among its commands.
    ///
    /// These are exactly the IDs [`Self::encode`] checks before it records any
    /// pass, so a host can bind the views a scene needs, release those it no
    /// longer uses, or tell whether another render target feeds this scene.
    /// Reading the slice does not allocate, scan drawing commands, or access
    /// the GPU.
    ///
    /// An ID in the slice must be bound even when nothing it draws is visible:
    /// references inside skipped or zero-opacity layers, clipped-out or fully
    /// transparent draws, and scenes prepared for an empty or completely
    /// offscreen [`TargetSpec`] all count. The slice says nothing about whether
    /// an ID is registered, whether its pixels changed, or whether
    /// [`Self::encode`] will succeed.
    ///
    /// Every successful preparation makes the slice match its scene. A failed
    /// preparation empties it. Registering, replacing, or removing views, and
    /// encoding (even when it fails), leave it unchanged.
    ///
    /// The slice is also empty while unprepared (before the first successful
    /// [`Self::prepare`] / [`Self::prepare_arc`], or after a failed one). Use
    /// the preparation's result to tell that apart from a prepared scene
    /// without external textures: only the former makes [`Self::encode`] fail
    /// with [`RenderError::NotPrepared`].
    ///
    /// The slice borrows the renderer, so copy the IDs you need before calling
    /// [`Self::set_external_texture`] or [`Self::remove_external_texture`]:
    ///
    /// ```no_run
    #[doc = super::compat::referenced_external_textures_imports!()]
    /// use pert_ui_scene::ExternalTextureId;
    /// use std::collections::HashMap;
    ///
    /// /// Rebinds the recreated views that the prepared scene references and
    /// /// returns whether encoding the scene requires `camera` to be bound.
    /// fn bind_recreated_views(
    ///     renderer: &mut SceneRenderer,
    ///     recreated: &HashMap<ExternalTextureId, wgpu::TextureView>,
    ///     camera: ExternalTextureId,
    /// ) -> Result<bool, RenderError> {
    ///     let referenced = renderer.referenced_external_textures();
    ///     let needs_camera = referenced.contains(&camera);
    ///     let stale: Vec<_> = referenced
    ///         .iter()
    ///         .filter_map(|id| Some((*id, recreated.get(id)?)))
    ///         .collect();
    ///     // The borrow of `renderer` ends here, so its bindings can change.
    ///     for (id, view) in stale {
    ///         renderer.set_external_texture(id, ExternalTextureBinding::new(view)?)?;
    ///     }
    ///     Ok(needs_camera)
    /// }
    /// ```
    #[must_use]
    pub fn referenced_external_textures(&self) -> &[ExternalTextureId] {
        self.state.referenced_external_textures()
    }

    /// Registers or updates the host-owned texture view bound to `id` on this
    /// renderer.
    ///
    /// Swapping the view under an existing `id` takes effect on the next
    /// [`Self::encode`] without requiring `Runtime::paint` or [`Self::prepare`]
    /// to rebuild an unchanged [`DisplayList`]. The renderer creates and keeps
    /// Linear and Nearest bind groups for `binding.view()` until `id` is
    /// replaced, removed via [`Self::remove_external_texture`], or cleared via
    /// [`Self::clear_external_textures`].
    ///
    /// `binding`'s underlying texture must belong to the same `wgpu::Device`
    /// bound to [`Self::shared`]. Never sample the active render target texture
    /// as an external texture during [`Self::encode`]: preflight rejects target
    /// aliasing with [`RenderError::Graphics`] before opening any render pass.
    ///
    /// ```no_run
    /// # #[cfg(all(feature = "wgpu30", not(feature = "wgpu31")))]
    /// # use pert_ui_wgpu::v30::{ExternalTextureBinding, RenderError, SceneRenderer, TargetLoad};
    /// # #[cfg(feature = "wgpu31")]
    /// use pert_ui_wgpu::{ExternalTextureBinding, RenderError, SceneRenderer, TargetLoad};
    /// use pert_ui_scene::ExternalTextureId;
    /// # #[cfg(all(feature = "wgpu30", not(feature = "wgpu31")))]
    /// # use wgpu30 as wgpu;
    ///
    /// fn swap_viewport_texture(
    ///     renderer: &mut SceneRenderer,
    ///     encoder: &mut wgpu::CommandEncoder,
    ///     target_view: &wgpu::TextureView,
    ///     id: ExternalTextureId,
    ///     next_view: &wgpu::TextureView,
    /// ) -> Result<(), RenderError> {
    ///     // Replacing the bound view takes effect on the next `encode` without
    ///     // calling `prepare` again on an unchanged `DisplayList`.
    ///     renderer.set_external_texture(id, ExternalTextureBinding::new(next_view)?)?;
    ///     let _frame = renderer.encode(encoder, target_view, TargetLoad::Load)?;
    ///     Ok(())
    /// }
    /// ```
    ///
    /// # Errors
    /// Returns [`RenderError::UnsupportedGraphics`] when `binding`'s underlying
    /// texture metadata fails validation (non-2D, multisampled, missing
    /// `TEXTURE_BINDING`, or non-filterable/depth/stencil/integer format).
    pub fn set_external_texture(
        &mut self,
        id: ExternalTextureId,
        binding: ExternalTextureBinding<'_>,
    ) -> Result<(), RenderError> {
        self.external_textures
            .set(self.shared.device(), self.shared.images(), id, binding)
    }

    /// Unregisters `id` from this renderer, releasing its stored bind groups
    /// and texture reference. Returns `true` if `id` was registered.
    pub fn remove_external_texture(&mut self, id: ExternalTextureId) -> bool {
        self.external_textures.remove(id)
    }

    /// Unregisters every external texture from this renderer, releasing all
    /// stored bind groups and texture references.
    pub fn clear_external_textures(&mut self) {
        self.external_textures.clear();
    }

    #[allow(dead_code)]
    pub(crate) fn preflight_external_textures(
        &self,
        target_texture: Option<&wgpu::Texture>,
    ) -> Result<(), RenderError> {
        let (_, _, _, referenced) = self.state.encode_inputs()?;
        self.external_textures.preflight(referenced, target_texture)
    }

    #[cfg(all(test, feature = "surface"))]
    #[allow(dead_code)]
    pub(crate) fn scene(&self) -> Option<&DisplayList> {
        self.state.scene()
    }

    /// Prepares `scene` for the attachment placement `target` and uploads any
    /// changed buffers and textures through `queue`.
    ///
    /// `queue` must belong to the same `wgpu::Device` bound to [`Self::shared`].
    /// When `scene` and `target` equal the currently prepared scene and target,
    /// preparation returns `Ok(())` immediately without re-running vector fill
    /// lowering or touching GPU buffers. Passing a `target` whose
    /// [`TargetSpec::visible_rect`] is `None` (empty extent or completely
    /// offscreen sub-viewport) skips vector fill lowering and prepares an empty
    /// frame that emits no render passes on [`Self::encode`].
    ///
    /// Any failure clears the prepared state so a subsequent [`Self::encode`]
    /// returns [`RenderError::NotPrepared`] and the next successful preparation
    /// rebuilds from scratch.
    ///
    /// # Errors
    /// - [`RenderError::Limit`] when `target.attachment_size()` (or
    ///   `target.frame_extent()` when visible) exceeds the device's 2D texture
    ///   dimension, a resource exceeds its texture dimension or scene budget,
    ///   or vertices, shape/shadow/gradient/layer/stroke records, or coverage
    ///   pages exceed their limits.
    /// - [`RenderError::Shape`] when a shape cannot be prepared for
    ///   `target.frame_extent()`.
    /// - [`RenderError::Drawing`] when vector fill lowering, stroke
    ///   preparation, or gradient preparation fails.
    /// - [`RenderError::UnsupportedGraphics`] for an unknown drawing command,
    ///   paint, or sampling mode.
    /// - [`RenderError::Graphics`] for an internal scene invariant failure or
    ///   poisoned shared texture pool.
    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        scene: &DisplayList,
        target: TargetSpec,
    ) -> Result<(), RenderError> {
        if self.state.matches_ref(scene, target) {
            return Ok(());
        }
        let max_dim = self.shared.device().limits().max_texture_dimension_2d;
        if let Err(limit) = validate_target_spec(target, max_dim) {
            self.state.clear();
            return Err(limit.into());
        }
        let rasterized = if target.visible_rect().is_some() {
            match self.rasterizer.prepare_fills(scene) {
                Ok(rasterized) => rasterized,
                Err(error) => {
                    self.state.clear();
                    return Err(error.into());
                }
            }
        } else {
            scene.clone()
        };
        self.prepare_rasterized(
            queue,
            rasterized,
            target,
            Some(PreparedScene::owned(scene.clone())),
        )
    }

    /// Prepares a shared `Arc<DisplayList>` for `target` and uploads any
    /// changed buffers and textures through `queue`.
    ///
    /// Checks `Arc::ptr_eq` first for an O(1) no-op skip when the host
    /// re-submits an unchanged shared scene with the same `target`, falling
    /// back to value equality (`==`) before running vector fill lowering.
    /// On success, retains a strong reference to `scene` until replaced or
    /// cleared by a failed preparation.
    ///
    /// Error conditions and failed-preparation invalidation match
    /// [`Self::prepare`].
    ///
    /// # Errors
    /// Returns the same [`RenderError`] variants as [`Self::prepare`].
    pub fn prepare_arc(
        &mut self,
        queue: &wgpu::Queue,
        scene: Arc<DisplayList>,
        target: TargetSpec,
    ) -> Result<(), RenderError> {
        if self.state.try_fast_path_arc(&scene, target) {
            return Ok(());
        }
        let max_dim = self.shared.device().limits().max_texture_dimension_2d;
        if let Err(limit) = validate_target_spec(target, max_dim) {
            self.state.clear();
            return Err(limit.into());
        }
        let rasterized = if target.visible_rect().is_some() {
            match self.rasterizer.prepare_fills(&scene) {
                Ok(rasterized) => rasterized,
                Err(error) => {
                    self.state.clear();
                    return Err(error.into());
                }
            }
        } else {
            (*scene).clone()
        };
        self.prepare_rasterized(
            queue,
            rasterized,
            target,
            Some(PreparedScene::Shared(scene)),
        )
    }

    // Moves an owned `DisplayList` directly into `PreparedScene::Owned` without
    // cloning on rebuild (used by the `wgpu` 31 surface-owning `Renderer`;
    // unused in embedded-only and `v30` instantiations).
    #[allow(dead_code)]
    pub(crate) fn prepare_owned(
        &mut self,
        queue: &wgpu::Queue,
        scene: DisplayList,
        target: TargetSpec,
    ) -> Result<(), RenderError> {
        if self.state.matches_ref(&scene, target) {
            return Ok(());
        }
        let max_dim = self.shared.device().limits().max_texture_dimension_2d;
        if let Err(limit) = validate_target_spec(target, max_dim) {
            self.state.clear();
            return Err(limit.into());
        }
        let rasterized = if target.visible_rect().is_some() {
            match self.rasterizer.prepare_fills(&scene) {
                Ok(rasterized) => rasterized,
                Err(error) => {
                    self.state.clear();
                    return Err(error.into());
                }
            }
        } else {
            scene.clone()
        };
        self.prepare_rasterized(queue, rasterized, target, Some(PreparedScene::owned(scene)))
    }

    // Encodes and uploads a scene whose vectors are coverage masks, except
    // the strokes this renderer covers itself.
    pub(crate) fn prepare_rasterized(
        &mut self,
        queue: &wgpu::Queue,
        scene: DisplayList,
        target: TargetSpec,
        source: Option<PreparedScene>,
    ) -> Result<(), RenderError> {
        let mapping = target
            .visible_rect()
            .and_then(|_| frame_mapping(&scene, target.frame_extent()));
        if self.state.is_prepared()
            && prepared_for(
                self.state.scene(),
                self.state.mapping(),
                self.state.target(),
                &scene,
                mapping,
                target,
            )
        {
            self.state.update_source(source);
            return Ok(());
        }
        // Every failed preparation must clear prepared state and force a full
        // rebuild on the next call.
        let update_gradients = self.state.mapping() != mapping
            || self
                .state
                .scene()
                .is_none_or(|old| old.gradients() != scene.gradients());
        self.state.clear();
        let device = self.shared.device();
        let limits = device.limits();
        let record_budget = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let root_target = layers::TargetPlacement::from_target(target);
        let layer_plan = layers::plan(
            &scene,
            mapping.as_ref(),
            root_target,
            limits.max_texture_dimension_2d,
        )?;
        if update_gradients {
            self.gradients.prepare(
                (device, queue),
                &self.pipelines.shapes.gradient_layout,
                scene.gradients(),
                mapping.as_ref(),
                &layer_plan.gradient_shifts,
                record_budget,
            )?;
        } else if !scene.gradients().is_empty()
            && self.gradients.shifts_changed(&layer_plan.gradient_shifts)
        {
            self.gradients.update_shifts(
                (device, queue),
                &self.pipelines.shapes.gradient_layout,
                &layer_plan.gradient_shifts,
            )?;
        }
        let external_textures = collect_external_textures(&scene)?;
        let encoded = self.encoded.prepare_with_layers(
            &scene,
            mapping,
            target,
            &layer_plan,
            record_budget,
        )?;
        let bytes = &encoded.bytes;
        let clear_bytes = build_clear_quad(target, scene.background());
        let max = limits.max_buffer_size;
        if bytes.len() as u64 > max {
            return Err(LimitError::VertexBuffer {
                bytes: bytes.len() as u64,
                max,
            }
            .into());
        }
        if clear_bytes.len() as u64 > max {
            return Err(LimitError::VertexBuffer {
                bytes: clear_bytes.len() as u64,
                max,
            }
            .into());
        }
        let (masks, images) = if mapping.is_some() {
            (scene.masks(), scene.images())
        } else {
            (&[][..], &[][..])
        };
        self.bound_masks.prepare(device, queue, masks)?;
        self.bound_images.prepare(device, queue, images)?;
        // Nothing after this point fails, so the GPU buffers and
        // `self.encoded`, which the next upload is compared with, change
        // together.
        upload_retained_buffer(
            device,
            queue,
            &mut self.clear_vertices,
            "pert-ui sub-viewport clear",
            wgpu::BufferUsages::VERTEX,
            &self.clear_bytes,
            &clear_bytes,
            max,
        );
        upload_retained_buffer(
            device,
            queue,
            &mut self.vertices,
            "pert-ui retained vertices",
            wgpu::BufferUsages::VERTEX,
            &self.encoded.bytes,
            bytes,
            max,
        );
        upload_storage_binding(
            device,
            queue,
            &mut self.records,
            "pert-ui shape records",
            &self.encoded.records,
            &encoded.records,
            record_budget,
            |device, buffer| self.pipelines.shapes.records.bind(device, buffer),
        );
        upload_storage_binding(
            device,
            queue,
            &mut self.shadow_records,
            "pert-ui shadow records",
            &self.encoded.shadow_records,
            &encoded.shadow_records,
            record_budget,
            |device, buffer| self.pipelines.shadows.records.bind(device, buffer),
        );
        upload_storage_binding(
            device,
            queue,
            &mut self.layer_records,
            "pert-ui layer records",
            &self.encoded.layer_records,
            &encoded.layer_records,
            record_budget,
            |device, buffer| self.pipelines.layers.bind_records(device, buffer),
        );
        self.layer_atlas.prepare(
            device,
            &self.pipelines.layers,
            &layer_plan.pages,
            self.format,
        );
        self.atlas.upload(
            device,
            queue,
            &self.pipelines.strokes,
            &self.encoded.strokes,
            &encoded.strokes,
            record_budget,
        );
        self.clear_bytes = clear_bytes;
        self.encoded = encoded;
        self.state
            .commit(source, scene, mapping, target, external_textures);
        Ok(())
    }

    /// Encodes the prepared scene's stroke coverage passes, isolated layer
    /// passes, and scissored root scene pass into `encoder`, drawing into
    /// `view` according to `load`.
    ///
    /// `view` must have the single-sampled format returned by [`Self::format`]
    /// and physical dimensions matching `target.attachment_size()` from the
    /// last successful [`Self::prepare`] or [`Self::prepare_arc`]. The root
    /// render pass always sets a scissor rect to `target.visible_rect()`. After
    /// external-texture preflight succeeds, if `target.visible_rect()` is
    /// `None` (empty extent or completely offscreen sub-viewport), no render
    /// passes are recorded and `Ok(token)` is returned cleanly.
    ///
    /// After submitting the finished command buffer on the queue, pass the
    /// returned [`EncodedFrame`] token to [`Self::mark_submitted`] so unchanged
    /// stroke coverage pages can be reused on subsequent frames.
    ///
    /// Before opening any render pass, validates prepared state and checks
    /// `view.texture()` metadata (2D dimension, single sample count, compatible
    /// format family including sRGB views over linear 8-bit base textures, and
    /// matching extent for single-mip textures or bounded extent for multi-mip
    /// textures). When a view selects a specific mip level or reinterprets a
    /// linear base texture as sRGB, the caller remains responsible for matching
    /// the view's own mip dimensions and sRGB format to `target.attachment_size()`
    /// and [`Self::format`].
    ///
    /// # Errors
    /// - [`RenderError::NotPrepared`] when no scene is currently prepared
    ///   (before the first successful preparation or after a failed
    ///   preparation). `encoder` is not modified on this error.
    /// - [`RenderError::Drawing`] wrapping
    ///   [`SceneError::UnresolvedExternalTexture`](pert_ui_scene::SceneError::UnresolvedExternalTexture)
    ///   when any `DrawExternalTexture` command in the prepared scene
    ///   (including inside skipped or zero-opacity layers) references an
    ///   [`ExternalTextureId`] not currently registered on this renderer.
    ///   `encoder` is not modified on this error.
    /// - [`RenderError::UnsupportedGraphics`] when `view`'s underlying texture
    ///   is not 2D, is multisampled, or has an incompatible format. `encoder`
    ///   is not modified on this error.
    /// - [`RenderError::Graphics`] when a referenced external texture aliases
    ///   `view.texture()`, when `view`'s texture dimensions do not match the
    ///   prepared `attachment_size`, or when an internal buffer, atlas page,
    ///   pipeline, or bound texture invariant is missing. `encoder` is not
    ///   modified on preflight errors.
    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        load: TargetLoad,
    ) -> Result<EncodedFrame, RenderError> {
        let (token, target, scene, referenced_external_textures) = self.state.encode_inputs()?;
        let texture = view.texture();
        self.external_textures
            .preflight(referenced_external_textures, Some(texture))?;
        let Some(root_plan) = root_pass_plan(target, scene.background(), load) else {
            return Ok(token);
        };
        validate_view_metadata(
            self.format,
            target,
            texture.dimension(),
            texture.sample_count(),
            texture.format(),
            texture.size(),
            texture.mip_level_count(),
        )?;
        let clear_vertices = match root_plan.sub_viewport_clear {
            Some(_) => Some(self.clear_vertices.as_ref().ok_or_else(|| {
                RenderError::Graphics("sub-viewport clear buffer is missing".into())
            })?),
            None => None,
        };
        // The strokes' coverage, in passes of its own before the scene's.
        self.atlas
            .encode(encoder, &self.pipelines.strokes, &self.encoded.strokes)?;
        // Isolated layers in post-order (deepest depth down to 1) so the root
        // surface pass is never split or reloaded.
        for depth in (1..=self.encoded.max_layer_depth).rev() {
            for (page_id, spec) in self.layer_atlas.page_specs().iter().enumerate() {
                if spec.depth != depth {
                    continue;
                }
                let page_view = self.layer_atlas.page_view(page_id)?;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pert-ui isolated layer"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: page_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                if let Some(vertices) = &self.vertices {
                    pass.set_vertex_buffer(0, vertices.slice(..));
                }
                let mut state = PassState::default();
                for layer in self
                    .encoded
                    .layer_passes
                    .iter()
                    .filter(|l| l.depth == depth && l.page_id == page_id)
                {
                    let [sx, sy, sw, sh] = layer.scissor;
                    pass.set_scissor_rect(sx, sy, sw, sh);
                    let grad_offset = layer
                        .gradient_slot
                        .saturating_mul(self.gradients.offset_stride());
                    for batch in &layer.batches {
                        self.draw_batch(&mut pass, &mut state, batch, grad_offset)?;
                    }
                }
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pert-ui scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: root_plan.load_op,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let [sx, sy, sw, sh] = root_plan.scissor;
            pass.set_scissor_rect(sx, sy, sw, sh);
            if let (Some(kind), Some(clear_buf)) = (root_plan.sub_viewport_clear, clear_vertices) {
                pass.set_pipeline(&self.pipelines.clear_fill);
                pass.set_vertex_buffer(0, clear_buf.slice(..));
                pass.draw(clear_quad_range(kind), 0..1);
            }
            if let Some(vertices) = &self.vertices {
                pass.set_vertex_buffer(0, vertices.slice(..));
            }
            let mut state = PassState::default();
            for batch in &self.encoded.batches {
                self.draw_batch(&mut pass, &mut state, batch, 0)?;
            }
        }
        Ok(token)
    }

    /// Records that the command buffer produced by [`Self::encode`] for `frame`
    /// has been submitted to the GPU queue, allowing unchanged stroke coverage
    /// pages to be reused on the next frame.
    ///
    /// If `frame` does not match the renderer's current prepared generation
    /// (for example because a newer scene was prepared or a preparation failed),
    /// this call is safely ignored.
    ///
    #[doc = super::compat::mark_submitted_note!()]
    pub fn mark_submitted(&mut self, frame: EncodedFrame) {
        if self.state.accepts_submission(frame) {
            self.atlas.mark_drawn(&self.encoded.strokes);
        }
    }

    // Internal helper for native probe tests that encode custom render passes
    // directly over `self.encoded`.
    #[cfg(all(test, feature = "surface"))]
    #[allow(dead_code)]
    pub(crate) fn mark_current_submitted(&mut self) {
        if let Ok((token, _, _, _)) = self.state.encode_inputs() {
            self.mark_submitted(token);
        }
    }

    /// Draws one batch of the prepared scene into a render pass.
    pub(crate) fn draw_batch<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        state: &mut PassState,
        batch: &Batch,
        gradient_offset: u32,
    ) -> Result<(), RenderError> {
        let pipelines = &self.pipelines;
        match batch.source {
            Source::Shape | Source::GradientShape => {
                let (_, records) = self
                    .records
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("shape records are missing".into()))?;
                if batch.source == Source::GradientShape {
                    state.set_pipeline(
                        pass,
                        ActivePipeline::GradientShape,
                        &pipelines.shapes.gradient_pipeline,
                    );
                    state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
                } else {
                    state.set_pipeline(pass, ActivePipeline::Shape, &pipelines.shapes.pipeline);
                }
                pass.set_bind_group(0, records, &[]);
                // One triangle-strip quad per record, in the batch's record range.
                pass.draw(0..4, batch.range.clone());
                return Ok(());
            }
            Source::Shadow => {
                let (_, records) = self
                    .shadow_records
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("shadow records are missing".into()))?;
                state.set_pipeline(pass, ActivePipeline::Shadow, &pipelines.shadows.pipeline);
                pass.set_bind_group(0, records, &[]);
                pass.draw(0..4, batch.range.clone());
                return Ok(());
            }
            Source::Layer(page_id) => {
                let (_, records) = self
                    .layer_records
                    .as_ref()
                    .ok_or_else(|| RenderError::Graphics("layer records are missing".into()))?;
                state.set_pipeline(pass, ActivePipeline::Layer, &pipelines.layers.pipeline);
                pass.set_bind_group(0, records, &[]);
                pass.set_bind_group(1, self.layer_atlas.page_binding(page_id)?, &[]);
                state.gradient_offset = None;
                pass.draw(0..4, batch.range.clone());
                return Ok(());
            }
            Source::Stroke(page) => {
                state.set_pipeline(pass, ActivePipeline::Stroke, &pipelines.strokes.composite);
                pass.set_bind_group(0, self.atlas.page(page as usize)?, &[]);
            }
            Source::GradientStroke(page) => {
                state.set_pipeline(
                    pass,
                    ActivePipeline::GradientStroke,
                    &pipelines.strokes.gradient_composite,
                );
                pass.set_bind_group(0, self.atlas.page(page as usize)?, &[]);
                state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
            }
            Source::Fill => {
                state.set_pipeline(pass, ActivePipeline::Fill, &pipelines.fill);
            }
            Source::Mask { index, variant } => {
                state.set_pipeline(
                    pass,
                    ActivePipeline::Mask(variant),
                    pipelines.masks.pipeline(variant)?,
                );
                pass.set_bind_group(0, self.bound_masks.bind(index, 0)?, &[]);
                if variant.gradient {
                    state.set_gradients(pass, self.gradients.binding()?, gradient_offset);
                }
            }
            Source::Image { index, filter } => {
                state.set_pipeline(
                    pass,
                    ActivePipeline::Image,
                    pipelines.images.pipeline(MaskVariant::default())?,
                );
                pass.set_bind_group(0, self.bound_images.bind(index, filter)?, &[]);
            }
            Source::ExternalTexture { id, filter, alpha } => {
                let kind = match alpha {
                    ExternalTextureAlpha::Opaque => ActivePipeline::ImageOpaque,
                    _ => ActivePipeline::Image,
                };
                state.set_pipeline(pass, kind, pipelines.images.image_pipeline(alpha)?);
                pass.set_bind_group(0, self.external_textures.bind(id, filter)?, &[]);
            }
        }
        pass.draw(batch.range.clone(), 0..1);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
