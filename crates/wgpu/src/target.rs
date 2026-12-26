//! Backend-version-independent target placement, load policy, and submission
//! generation types shared across `wgpu` 31 and `v30` renderers.

use crate::RenderError;
use pert_ui_scene::{
    Color, DisplayList, ExternalTextureId, FrameMapping, LimitError, PhysicalExtent,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

static NEXT_RENDERER_ID: AtomicU64 = AtomicU64::new(1);

/// Destination attachment placement for `SceneRenderer::prepare` and
/// `SceneRenderer::prepare_arc`.
///
/// `TargetSpec` separates the full destination texture extent
/// ([`Self::attachment_size`]) from the physical UI frame extent
/// ([`Self::frame_extent`]) and signed physical offset ([`Self::origin`]),
/// allowing a UI scene to render either across the full attachment or inside
/// a clipped sub-viewport without allocating an intermediate target.
///
/// Placement is baked at preparation time into vertices, analytic shape and
/// shadow records, stroke composite offsets, gradient offsets, and isolated
/// layer composite records, so changing `attachment_size`, `frame_extent`, or
/// `origin` requires re-preparing the scene.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TargetSpec {
    attachment_size: PhysicalExtent,
    frame_extent: PhysicalExtent,
    origin: [i32; 2],
}

impl TargetSpec {
    /// Creates a target placement covering the entire attachment of physical
    /// size `extent` at origin `[0, 0]`.
    #[must_use]
    pub const fn full(extent: PhysicalExtent) -> Self {
        Self {
            attachment_size: extent,
            frame_extent: extent,
            origin: [0, 0],
        }
    }

    /// Creates a sub-viewport target placement inside an attachment of physical
    /// size `attachment_size`, mapping the UI frame to physical extent
    /// `frame_extent` starting at signed physical pixel offset `origin`.
    ///
    /// Negative or partially offscreen origins are supported and clipped to
    /// `[0, attachment_size)` via [`Self::visible_rect`]. When the UI frame
    /// does not intersect the attachment (or either extent is empty),
    /// [`Self::visible_rect`] returns `None` and `SceneRenderer::encode`
    /// emits no render passes.
    #[must_use]
    pub const fn sub_viewport(
        attachment_size: PhysicalExtent,
        frame_extent: PhysicalExtent,
        origin: [i32; 2],
    ) -> Self {
        Self {
            attachment_size,
            frame_extent,
            origin,
        }
    }

    /// Returns the full destination attachment size in physical pixels.
    #[must_use]
    pub const fn attachment_size(self) -> PhysicalExtent {
        self.attachment_size
    }

    /// Returns the UI frame size in physical pixels driving coordinate mapping.
    #[must_use]
    pub const fn frame_extent(self) -> PhysicalExtent {
        self.frame_extent
    }

    /// Returns the signed physical pixel offset `[x, y]` of the UI frame's
    /// top-left corner inside the destination attachment.
    #[must_use]
    pub const fn origin(self) -> [i32; 2] {
        self.origin
    }

    /// Returns the visible intersection `[x, y, width, height]` of the UI frame
    /// with `[0, attachment_size)` in physical attachment pixels, or `None`
    /// when either extent is empty or the frame lies completely outside the
    /// attachment.
    ///
    /// Uses widened `i64` arithmetic so extreme `origin` values near
    /// [`i32::MIN`] or [`i32::MAX`] never overflow.
    #[must_use]
    pub fn visible_rect(self) -> Option<[u32; 4]> {
        if self.attachment_size.is_empty() || self.frame_extent.is_empty() {
            return None;
        }
        let att_w = i64::from(self.attachment_size.width());
        let att_h = i64::from(self.attachment_size.height());
        let x0 = i64::from(self.origin[0]);
        let y0 = i64::from(self.origin[1]);
        let x1 = x0 + i64::from(self.frame_extent.width());
        let y1 = y0 + i64::from(self.frame_extent.height());
        let left = x0.clamp(0, att_w);
        let top = y0.clamp(0, att_h);
        let right = x1.clamp(0, att_w);
        let bottom = y1.clamp(0, att_h);
        if right <= left || bottom <= top {
            return None;
        }
        Some([
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ])
    }

    pub(crate) const fn is_full_attachment(self) -> bool {
        self.origin[0] == 0
            && self.origin[1] == 0
            && self.frame_extent.width() == self.attachment_size.width()
            && self.frame_extent.height() == self.attachment_size.height()
    }
}

/// How `SceneRenderer::encode` initializes the destination render target
/// before drawing the prepared scene.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TargetLoad {
    /// Preserves existing pixels in the destination attachment.
    ///
    /// Use this for HUD overlays composited over an already-rendered 3D or 2D
    /// scene, or when the host clears the attachment itself.
    Load,
    /// Clears the visible UI frame region to the prepared scene's linear
    /// background RGB with alpha `1.0` (matching opaque native surfaces).
    ///
    /// When the prepared [`TargetSpec`] covers the full attachment
    /// (`origin == [0, 0]` and `frame_extent == attachment_size`), this uses
    /// `wgpu::LoadOp::Clear`. For sub-viewports, this uses `wgpu::LoadOp::Load`
    /// plus a scissored replace-blend background quad so pixels outside the
    /// sub-viewport are preserved.
    ClearOpaque,
    /// Clears the visible UI frame region to the prepared scene's
    /// premultiplied linear background color (`[r * a, g * a, b * a, a]`).
    ///
    /// When the prepared [`TargetSpec`] covers the full attachment, this uses
    /// `wgpu::LoadOp::Clear`. For sub-viewports, this uses `wgpu::LoadOp::Load`
    /// plus a scissored replace-blend background quad so pixels outside the
    /// sub-viewport are preserved.
    ClearPremultiplied,
}

/// Generation token returned by `SceneRenderer::encode` and acknowledged via
/// `SceneRenderer::mark_submitted` after `wgpu::Queue::submit`.
///
/// Bound to both the issuing `SceneRenderer` instance and its monotonic
/// preparation generation. Passing a stale token (from an earlier prepared
/// generation, before a failed preparation, or from another `SceneRenderer`)
/// to `SceneRenderer::mark_submitted` is safely ignored. Abandoning an
/// encoded command buffer without calling `mark_submitted` leaves the renderer
/// usable and merely causes stroke coverage pages to be re-drawn conservatively
/// on the next frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use = "pass this token to SceneRenderer::mark_submitted after queue.submit"]
pub struct EncodedFrame {
    renderer_id: u64,
    generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClearKind {
    Opaque,
    Premultiplied,
}

pub(crate) fn clear_quad_range(kind: ClearKind) -> std::ops::Range<u32> {
    match kind {
        ClearKind::Opaque => 0..6,
        ClearKind::Premultiplied => 6..12,
    }
}

pub(crate) fn validate_target_spec(target: TargetSpec, max_dim: u32) -> Result<(), LimitError> {
    let att = target.attachment_size();
    if !att.is_empty() && (att.width() > max_dim || att.height() > max_dim) {
        return Err(LimitError::SurfaceExtent {
            width: att.width(),
            height: att.height(),
            max: max_dim,
        });
    }
    if target.visible_rect().is_some() {
        let frame = target.frame_extent();
        if frame.width() > max_dim || frame.height() > max_dim {
            return Err(LimitError::SurfaceExtent {
                width: frame.width(),
                height: frame.height(),
                max: max_dim,
            });
        }
    }
    Ok(())
}

pub(crate) enum PreparedScene {
    Owned(Box<DisplayList>),
    Shared(Arc<DisplayList>),
}

impl PreparedScene {
    pub(crate) fn owned(scene: DisplayList) -> Self {
        Self::Owned(Box::new(scene))
    }

    fn as_display_list(&self) -> &DisplayList {
        match self {
            Self::Owned(scene) => scene,
            Self::Shared(scene) => scene,
        }
    }

    fn matches_ref(&self, scene: &DisplayList) -> bool {
        self.as_display_list() == scene
    }

    fn matches_arc(&self, scene: &Arc<DisplayList>) -> bool {
        match self {
            Self::Shared(current) if Arc::ptr_eq(current, scene) => true,
            _ => self.as_display_list() == scene.as_ref(),
        }
    }
}

pub(crate) struct PreparedState {
    renderer_id: u64,
    source_scene: Option<PreparedScene>,
    scene: Option<DisplayList>,
    mapping: Option<FrameMapping>,
    target: Option<TargetSpec>,
    referenced_external_textures: Vec<ExternalTextureId>,
    next_generation: u64,
    prepared_generation: Option<u64>,
}

impl Default for PreparedState {
    fn default() -> Self {
        Self {
            renderer_id: NEXT_RENDERER_ID.fetch_add(1, Ordering::Relaxed),
            source_scene: None,
            scene: None,
            mapping: None,
            target: None,
            referenced_external_textures: Vec::new(),
            next_generation: 0,
            prepared_generation: None,
        }
    }
}

impl PreparedState {
    pub(crate) fn is_prepared(&self) -> bool {
        self.prepared_generation.is_some()
    }

    pub(crate) fn scene(&self) -> Option<&DisplayList> {
        self.scene.as_ref()
    }

    pub(crate) fn mapping(&self) -> Option<FrameMapping> {
        self.mapping
    }

    pub(crate) fn target(&self) -> Option<TargetSpec> {
        self.target
    }

    // The slice `encode_inputs` lends to preflight, empty while unprepared.
    pub(crate) fn referenced_external_textures(&self) -> &[ExternalTextureId] {
        &self.referenced_external_textures
    }

    pub(crate) fn background(&self) -> Color {
        self.scene
            .as_ref()
            .map_or(Color::BACKGROUND, DisplayList::background)
    }

    pub(crate) fn matches_ref(&self, scene: &DisplayList, target: TargetSpec) -> bool {
        self.prepared_generation.is_some()
            && self.target == Some(target)
            && self
                .source_scene
                .as_ref()
                .is_some_and(|prepared| prepared.matches_ref(scene))
    }

    pub(crate) fn try_fast_path_arc(
        &mut self,
        scene: &Arc<DisplayList>,
        target: TargetSpec,
    ) -> bool {
        if self.prepared_generation.is_some()
            && self.target == Some(target)
            && self
                .source_scene
                .as_ref()
                .is_some_and(|prepared| prepared.matches_arc(scene))
        {
            // Retain the caller's `Arc` so subsequent calls with clones of it
            // take the O(1) `Arc::ptr_eq` shortcut.
            if !matches!(&self.source_scene, Some(PreparedScene::Shared(cur)) if Arc::ptr_eq(cur, scene))
            {
                self.source_scene = Some(PreparedScene::Shared(Arc::clone(scene)));
            }
            return true;
        }
        false
    }

    pub(crate) fn update_source(&mut self, source: Option<PreparedScene>) {
        self.source_scene = source;
    }

    pub(crate) fn clear(&mut self) {
        self.source_scene = None;
        self.scene = None;
        self.mapping = None;
        self.target = None;
        self.referenced_external_textures.clear();
        self.prepared_generation = None;
    }

    pub(crate) fn commit(
        &mut self,
        source: Option<PreparedScene>,
        rasterized: DisplayList,
        mapping: Option<FrameMapping>,
        target: TargetSpec,
        referenced_external_textures: Vec<ExternalTextureId>,
    ) {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.prepared_generation = Some(self.next_generation);
        self.source_scene = source;
        self.scene = Some(rasterized);
        self.mapping = mapping;
        self.target = Some(target);
        self.referenced_external_textures = referenced_external_textures;
    }

    pub(crate) fn encode_inputs(
        &self,
    ) -> Result<(EncodedFrame, TargetSpec, &DisplayList, &[ExternalTextureId]), RenderError> {
        let (Some(generation), Some(target), Some(scene)) =
            (self.prepared_generation, self.target, self.scene.as_ref())
        else {
            return Err(RenderError::NotPrepared);
        };
        Ok((
            EncodedFrame {
                renderer_id: self.renderer_id,
                generation,
            },
            target,
            scene,
            self.referenced_external_textures(),
        ))
    }

    pub(crate) fn accepts_submission(&self, frame: EncodedFrame) -> bool {
        frame.renderer_id == self.renderer_id && self.prepared_generation == Some(frame.generation)
    }
}
