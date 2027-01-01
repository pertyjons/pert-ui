//! Backend-independent retained display lists and the commands they record.

use crate::{Color, MaskId, MaskImage, Rect, SceneError, Viewport};

/// Luminance-aware contrast strength for [`MaskBlend::Text`].
///
/// Kept within `[-1, 1]` so `alpha + alpha * (1 - alpha) * k` stays strictly
/// monotonic on `[0, 1]` while preserving exact `0.0` and `1.0` endpoints.
const TEXT_CONTRAST: f32 = 0.45;

/// How a coverage mask's alpha is shaped before linear source-over blending.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum MaskBlend {
    /// Blend raw coverage directly in linear light (vector fills, SVGs and
    /// general masks).
    #[default]
    Linear,
    /// Apply foreground-luminance contrast compensation for glyph coverage so
    /// light-on-dark text avoids over-bright linear halos and dark-on-light
    /// text retains crisp weight on sRGB surfaces.
    Text,
    /// Square the filtered sample before blending. Blurred shadows store
    /// square-root coverage to retain faint tails in an eight-bit mask.
    /// Use this mode only with samples encoded that way.
    Squared,
}

impl MaskBlend {
    /// Returns the per-color contrast factor `k` used to shape coverage
    /// `alpha` via `(alpha + alpha * (1.0 - alpha) * k).clamp(0.0, 1.0)`.
    ///
    /// Returns `0.0` for [`Self::Linear`] and `-1.0` for [`Self::Squared`],
    /// reducing the formula to `alpha²`. For [`Self::Text`], computes the
    /// foreground's IEC sRGB lightness `l` from its linear luminance and
    /// returns `0.45 * (1.0 - 2.0 * l)` (negative for light text on dark
    /// surfaces, positive for dark text on light surfaces).
    #[must_use]
    pub fn contrast_factor(self, color: Color) -> f32 {
        match self {
            Self::Linear => 0.0,
            Self::Squared => -1.0,
            Self::Text => {
                let [r, g, b, _] = color.channels();
                let y = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
                let l = if y <= 0.003_130_8 {
                    12.92 * y
                } else {
                    1.055 * y.powf(1.0 / 2.4) - 0.055
                };
                TEXT_CONTRAST * (1.0 - 2.0 * l)
            }
        }
    }

    /// Applies a precomputed [`Self::contrast_factor`] `contrast_factor` to raw
    /// mask `coverage` (clamped to `0.0..=1.0`).
    ///
    /// Renderers that evaluate many pixels of the same color can compute
    /// `contrast_factor` once per command and pass it here for each sample,
    /// avoiding repeated luminance work while sharing the exact formula with
    /// [`Self::adjust_coverage`].
    #[must_use]
    pub fn apply_contrast(coverage: f32, contrast_factor: f32) -> f32 {
        let alpha = coverage.clamp(0.0, 1.0);
        if contrast_factor == 0.0 {
            alpha
        } else if contrast_factor == -1.0 {
            alpha * alpha
        } else {
            (alpha + alpha * (1.0 - alpha) * contrast_factor).clamp(0.0, 1.0)
        }
    }

    /// Shapes raw mask `coverage` (in `0.0..=1.0`) for straight linear
    /// foreground `color` before premultiplied linear source-over blending.
    ///
    /// Both `pert-ui-cpu` and `pert-ui-wgpu` evaluate this formula.
    #[must_use]
    pub fn adjust_coverage(self, coverage: f32, color: Color) -> f32 {
        Self::apply_contrast(coverage, self.contrast_factor(color))
    }
}

/// A backend-independent drawing operation, in logical window coordinates.
///
/// Backends interpret commands in order, clip to the display list's viewport, and
/// blend in linear light: straight-alpha colors for fills and masks, premultiplied
/// pixels for images. Convert to the destination color space at output. An
/// adapter must report unsupported future commands rather than silently dropping
/// them. These are drawing primitives, not application/widget semantics.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum DrawCommand {
    /// Preserved vector geometry. Backends may tessellate, use
    /// [`crate::VectorRasterizer`] or, for a stroke, evaluate
    /// [`crate::PreparedStroke`].
    DrawVector {
        /// Resource in this display list's vector table.
        vector: crate::VectorId,
        /// Translation from geometry-local coordinates into the window.
        origin: crate::Point,
        /// Uniform magnification of the geometry about `origin`, from the view
        /// transforms of the recording component's ancestors; 1 outside any.
        /// Geometry and stroke widths both scale, and a backend prepares the
        /// result at the viewport scale times this factor so it stays sharp.
        scale: f32,
        /// Straight-alpha linear color or scene-local gradient fill/stroke paint.
        paint: crate::RecordedPaint,
        /// Additional window-coordinate clipping rectangle.
        clip: Option<Rect>,
    },
    /// Fill a rectangle with a solid color.
    FillRect {
        /// Finite logical bounds; zero area produces no pixels.
        rect: Rect,
        /// Straight-alpha linear RGBA fill.
        color: Color,
    },
    /// Draw an alpha-coverage mask, tinted by a solid color or scene-local gradient.
    ///
    /// Backends sample the mask using `turn`, shape the sampled coverage with
    /// [`MaskBlend::adjust_coverage`] using the paint's straight RGB
    /// at each pixel, multiply `paint`'s premultiplied linear color
    /// by the result, and blend in linear light.
    DrawMask {
        /// Destination bounds in logical pixels; the full source maps to these bounds.
        rect: Rect,
        /// Resource reference, valid only within this display list.
        mask: MaskId,
        /// Solid color or scene-local gradient tint; mask coverage scales its output.
        paint: crate::RecordedPaint,
        /// Quarter turn of the source inside `rect`; see
        /// [`QuarterTurn::corners`](crate::QuarterTurn::corners).
        turn: crate::QuarterTurn,
        /// Coverage shaping applied before linear source-over blending.
        blend: MaskBlend,
        /// Additional window-coordinate clip; cropping must preserve source UVs.
        clip: Option<Rect>,
    },
    /// Draw a color raster image, multiplied by a straight-alpha tint.
    ///
    /// The whole image maps onto `rect`, whatever its pixel dimensions, and a clip
    /// crops the quad and its source region together, exactly as for
    /// [`DrawCommand::DrawMask`]. Pixels are premultiplied sRGB-encoded RGBA8
    /// (see [`RasterImage`](crate::RasterImage)); a backend samples them as
    /// linear light, multiplies each by the tint's color scaled by its alpha and
    /// by its alpha, and blends the premultiplied result over the destination.
    DrawImage {
        /// Destination bounds in logical pixels; the full source maps to these bounds.
        rect: Rect,
        /// Resource reference, valid only within this display list.
        image: crate::ImageId,
        /// Straight-alpha linear multiplier; [`Color::WHITE`] leaves pixels unchanged
        /// and a lower alpha fades the image uniformly.
        tint: Color,
        /// How source pixels are filtered onto the physical pixels they cover.
        sampling: crate::ImageSampling,
        /// Quarter turn of the source inside `rect`, as for
        /// [`DrawCommand::DrawMask`].
        turn: crate::QuarterTurn,
        /// Additional window-coordinate clip; cropping must preserve source UVs.
        clip: Option<Rect>,
    },
    /// Draw a host-owned external texture resolved by the renderer at encode
    /// or CPU render time, multiplied by a straight-alpha linear tint.
    ///
    /// Unlike [`DrawCommand::DrawImage`], the scene carries only an opaque
    /// [`ExternalTextureId`](crate::ExternalTextureId) handle, not pixel data.
    /// The whole texture maps onto `rect` and `clip` crops the quad and source
    /// region together, preserving source UVs. How sampled alpha is interpreted
    /// before tint multiplication and linear-light source-over blending is
    /// governed by `alpha` ([`ExternalTextureAlpha`](crate::ExternalTextureAlpha)).
    /// Renderers that have not registered `texture` (or cannot resolve it)
    /// report [`SceneError::UnresolvedExternalTexture`] rather than drawing
    /// placeholder pixels or silently dropping the command.
    #[non_exhaustive]
    DrawExternalTexture {
        /// Destination bounds in logical pixels; the full source maps to these bounds.
        rect: Rect,
        /// Opaque host-managed external texture handle.
        texture: crate::ExternalTextureId,
        /// How source pixels are filtered onto the physical pixels they cover.
        sampling: crate::ImageSampling,
        /// Quarter turn of the source inside `rect`, as for
        /// [`DrawCommand::DrawImage`].
        turn: crate::QuarterTurn,
        /// How sampled source alpha is interpreted before tinting and blending.
        alpha: crate::ExternalTextureAlpha,
        /// Straight-alpha linear multiplier; [`Color::WHITE`] leaves pixels unchanged
        /// and a lower alpha fades the texture uniformly.
        tint: Color,
        /// Additional window-coordinate clip; cropping must preserve source UVs.
        clip: Option<Rect>,
    },
    /// Draw a rounded or cut rectangle, a circular arc or a triangle whose
    /// coverage a backend computes per pixel from the geometry.
    ///
    /// A backend prepares the command with
    /// [`PreparedShape::new`](crate::PreparedShape::new), which maps, snaps
    /// and clips it for the frame, and evaluates the prepared parameters at
    /// each pixel center of its span as
    /// [`PreparedShape::coverage`](crate::PreparedShape::coverage) does; that
    /// evaluation is the reference. With the silhouette's coverage `c_o`, the
    /// border's share `c_b` and premultiplied linear paints `F` (fill) and
    /// `B` (border), zero when absent, the source is
    /// `B·c_b + F·(c_o − B.a·c_b)`, blended once, source-over. Only a
    /// rectangle may have a border; a border on an arc or a triangle is
    /// refused as
    /// [`ShapePrepareError::BorderNotAllowed`](crate::ShapePrepareError::BorderNotAllowed).
    /// An arc and a triangle are painted with `fill`. A backend that meets a
    /// geometry or a paint it does not know reports the command as
    /// unsupported; it never drops it.
    #[non_exhaustive]
    DrawShape {
        /// What to draw, in window logical coordinates.
        geometry: crate::ShapeGeometry,
        /// The paint of the silhouette's interior.
        fill: Option<crate::RecordedPaint>,
        /// A rectangle's border, inside its edges.
        border: Option<crate::Border>,
        /// Additional window-coordinate clipping rectangle.
        clip: Option<Rect>,
    },
    /// Draw a shadow cast by a box, a coverage mask or vector geometry.
    /// [`ShadowCaster::InnerShape`](crate::ShadowCaster::InnerShape) uses
    /// [`PreparedShadow::inner`](crate::PreparedShadow::inner) and the
    /// receiving boundary described by [`crate::PreparedShadow::receiver`].
    ///
    /// A [`ShadowCaster::Shape`](crate::ShadowCaster::Shape) is analytic: a
    /// backend prepares it with
    /// [`PreparedShadow::new`](crate::PreparedShadow::new) and evaluates per
    /// pixel center as [`PreparedShadow::coverage`](crate::PreparedShadow::coverage)
    /// defines, multiplying the straight-alpha linear `color` by coverage and
    /// blending premultiplied source-over in linear light. A
    /// [`ShadowCaster::Mask`](crate::ShadowCaster::Mask) or
    /// [`ShadowCaster::Vector`](crate::ShadowCaster::Vector) casts from
    /// coverage: [`VectorRasterizer::prepare`](crate::VectorRasterizer::prepare)
    /// and [`VectorRasterizer::prepare_fills`](crate::VectorRasterizer::prepare_fills)
    /// lower it to [`DrawCommand::DrawMask`] (or, for an unblurred and
    /// unspread vector, to a [`DrawCommand::DrawVector`] at the offset), so a
    /// backend that lowers its scenes through them draws only box shadows
    /// itself. A backend that meets a caster it does not support reports the
    /// command as unsupported; it never drops it.
    #[non_exhaustive]
    DrawShadow {
        /// What casts the shadow, in window logical coordinates.
        caster: crate::ShadowCaster,
        /// Shadow offset, blur radius and spread in window logical coordinates.
        shadow: crate::Shadow,
        /// Straight-alpha linear RGBA shadow color.
        color: Color,
        /// Additional window-coordinate clipping rectangle.
        clip: Option<Rect>,
    },
    /// Open an isolated offscreen compositing layer for a shaped clip, group
    /// opacity, or both.
    ///
    /// Commands up to the matching [`DrawCommand::PopLayer`] render into an
    /// 8-bit sRGB-encoded premultiplied RGBA buffer cleared to transparent
    /// black and clipped to `bounds`, then composite once onto the enclosing
    /// layer in linear light multiplied by `opacity` and (when present) the
    /// silhouette coverage of `clip`. Every `PushLayer` must have a matching
    /// `PopLayer`, and nesting depth must not exceed
    /// [`DisplayList::MAX_LAYER_DEPTH`].
    #[non_exhaustive]
    PushLayer {
        /// Clipped window logical bounds of the isolated layer buffer,
        /// intersected with ancestor clips and tight around visible content.
        bounds: Rect,
        /// Optional shaped clip silhouette applied once on [`DrawCommand::PopLayer`].
        clip: Option<crate::LayerClip>,
        /// Uniform group opacity applied once on [`DrawCommand::PopLayer`].
        opacity: crate::Opacity,
    },
    /// Close the innermost open [`DrawCommand::PushLayer`] and composite it
    /// onto its parent layer in linear light.
    PopLayer,
}

impl DrawCommand {
    /// Creates a [`DrawCommand::DrawShape`] command.
    #[must_use]
    pub const fn draw_shape(
        geometry: crate::ShapeGeometry,
        fill: Option<crate::RecordedPaint>,
        border: Option<crate::Border>,
        clip: Option<Rect>,
    ) -> Self {
        Self::DrawShape {
            geometry,
            fill,
            border,
            clip,
        }
    }
    /// Creates a [`DrawCommand::DrawShadow`] command.
    #[must_use]
    pub const fn draw_shadow(
        caster: crate::ShadowCaster,
        shadow: crate::Shadow,
        color: Color,
        clip: Option<Rect>,
    ) -> Self {
        Self::DrawShadow {
            caster,
            shadow,
            color,
            clip,
        }
    }
    /// Creates a [`DrawCommand::PushLayer`] command.
    #[must_use]
    pub const fn push_layer(
        bounds: Rect,
        clip: Option<crate::LayerClip>,
        opacity: crate::Opacity,
    ) -> Self {
        Self::PushLayer {
            bounds,
            clip,
            opacity,
        }
    }
    /// Creates a [`DrawCommand::DrawExternalTexture`] command.
    #[must_use]
    pub const fn draw_external_texture(
        rect: Rect,
        texture: crate::ExternalTextureId,
        sampling: crate::ImageSampling,
        turn: crate::QuarterTurn,
        alpha: crate::ExternalTextureAlpha,
        tint: Color,
        clip: Option<Rect>,
    ) -> Self {
        Self::DrawExternalTexture {
            rect,
            texture,
            sampling,
            turn,
            alpha,
            tint,
            clip,
        }
    }
}

/// Owned drawing commands with no window, GPU handles or live component references.
///
/// Produced by `Runtime::paint`. Commands are retained per component;
/// scene composition resolves local coordinates and ancestor clips into ordered
/// window-coordinate commands. Text uses coverage masks; vectors retain paths and
/// styles for backend preparation. Arbitrary transforms
/// remain future work.
///
/// The scene owns typed tables of coverage masks, color images and vectors,
/// addressed by [`MaskId`], [`ImageId`](crate::ImageId) and [`crate::VectorId`]. Each table
/// holds equal content once, so repeated uses of one mask or image share one ID,
/// and holds only resources that a command in [`DisplayList::commands`]
/// references. A resource's content, not its allocation, is its identity, which
/// is what lets a backend cache uploads across scenes.
///
/// Extracted scene values (`DisplayList`, [`DisplayListParts`] and
/// [`crate::VectorRasterizer`]) are `Send + Sync` so a host can move or share
/// an owned scene (for example in an `Arc<DisplayList>`) with a dedicated
/// rendering thread, while the UI runtime, widget identities and focus state
/// remain UI-thread-owned.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayList {
    pub(crate) background: Color,
    pub(crate) viewport: Viewport,
    pub(crate) commands: Vec<DrawCommand>,
    pub(crate) masks: crate::resources::Arena<MaskImage>,
    pub(crate) images: crate::resources::Arena<crate::RasterImage>,
    pub(crate) gradients: Option<Box<crate::resources::Arena<crate::Gradient>>>,
    pub(crate) vectors: crate::resources::Arena<crate::VectorGeometry>,
}
impl Default for DisplayList {
    fn default() -> Self {
        Self {
            background: Color::BACKGROUND,
            viewport: Viewport::default(),
            commands: Vec::new(),
            masks: crate::resources::Arena::default(),
            images: crate::resources::Arena::default(),
            gradients: None,
            vectors: crate::resources::Arena::default(),
        }
    }
}
/// Owned commands and deduplicated resources taken out of a [`DisplayList`].
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayListParts {
    /// Ordered drawing commands.
    pub commands: Vec<DrawCommand>,
    /// Owned coverage masks indexed by [`MaskId`].
    pub masks: Vec<MaskImage>,
    /// Owned raster images indexed by [`ImageId`](crate::ImageId).
    pub images: Vec<crate::RasterImage>,
    /// Owned gradient descriptions indexed by [`GradientId`](crate::GradientId).
    pub gradients: Vec<crate::Gradient>,
    /// Owned vector geometries indexed by [`VectorId`](crate::VectorId).
    pub vectors: Vec<crate::VectorGeometry>,
}

impl DisplayList {
    /// Creates an empty display list with the given `viewport` and `background`.
    #[must_use]
    pub fn new(viewport: Viewport, background: Color) -> Self {
        Self {
            background,
            viewport,
            ..Default::default()
        }
    }
    /// Appends a drawing command to this scene.
    pub fn push(&mut self, command: DrawCommand) {
        self.commands.push(command);
    }
    /// Mutable access to the ordered drawing commands for composition passes.
    pub fn commands_mut(&mut self) -> &mut Vec<DrawCommand> {
        &mut self.commands
    }
    /// Interns a coverage mask, returning its scene-local [`MaskId`].
    pub fn intern_mask(&mut self, mask: &MaskImage) -> MaskId {
        MaskId(self.masks.intern(mask))
    }
    /// Interns a raster image, returning its scene-local [`ImageId`](crate::ImageId).
    pub fn intern_image(&mut self, image: &crate::RasterImage) -> crate::ImageId {
        crate::ImageId(self.images.intern(image))
    }
    /// Interns a vector geometry, returning its scene-local [`VectorId`](crate::VectorId).
    pub fn intern_vector(&mut self, vector: &crate::VectorGeometry) -> crate::VectorId {
        crate::VectorId(self.vectors.intern(vector))
    }
    /// Consumes the display list into its commands and resource tables.
    #[must_use]
    pub fn into_parts(self) -> DisplayListParts {
        DisplayListParts {
            commands: self.commands,
            masks: self.masks.into_items(),
            images: self.images.into_items(),
            gradients: self
                .gradients
                .map_or_else(Vec::new, |arena| arena.into_items()),
            vectors: self.vectors.into_items(),
        }
    }
    /// Positioned gradient descriptions owned by this scene, in ID order.
    pub fn gradients(&self) -> &[crate::Gradient] {
        self.gradients
            .as_deref()
            .map_or(&[], crate::resources::Arena::items)
    }
    /// Resolves an ID within this scene. Foreign IDs may name different paints.
    pub fn gradient(&self, id: crate::GradientId) -> Option<&crate::Gradient> {
        self.gradients().get(id.index())
    }
    /// Interns a gradient description, returning its scene-local [`GradientId`](crate::GradientId).
    pub fn intern_gradient(&mut self, g: &crate::Gradient) -> crate::GradientId {
        crate::GradientId(
            self.gradients
                .get_or_insert_with(Default::default)
                .intern(g),
        )
    }
    /// Preserved vector resources, indexed by [`crate::VectorId`].
    pub fn vectors(&self) -> &[crate::VectorGeometry] {
        self.vectors.items()
    }
    /// Resolves a scene-local vector ID; a foreign ID may refer to different content.
    pub fn vector(&self, id: crate::VectorId) -> Option<&crate::VectorGeometry> {
        self.vectors.items().get(id.0)
    }
    /// Explicit CPU coverage fallback. Prefer retaining a [`crate::VectorRasterizer`]
    /// in a backend to reuse unchanged geometry.
    /// The input scene remains intact on failure.
    ///
    /// Every vector becomes a mask, strokes included. A stroke's mask holds
    /// the coverage of [`PreparedStroke`](crate::PreparedStroke), which
    /// pert-ui's renderers draw, quantized to eight bits, one texel per pixel
    /// of the frame the viewport maps to.
    ///
    /// # Errors
    /// The errors of [`VectorRasterizer::prepare`](crate::VectorRasterizer::prepare).
    pub fn rasterized(&self) -> Result<Self, SceneError> {
        crate::VectorRasterizer::default().prepare(self)
    }

    /// Maximum permitted nesting depth of [`DrawCommand::PushLayer`] /
    /// [`DrawCommand::PopLayer`] pairs. Renderers refuse deeper nesting with
    /// [`LimitError::LayerDepth`](crate::LimitError::LayerDepth).
    pub const MAX_LAYER_DEPTH: u32 = 16;

    /// Scene clear color: the host's override for the window when set,
    /// otherwise the active theme's Background role.
    /// Adapters clear to this linear RGBA color before drawing ordered commands.
    /// An empty display list still has a background; default is the built-in dark one.
    #[must_use]
    pub const fn background(&self) -> Color {
        self.background
    }

    /// Resolves a mask resource in this scene, or `None` for a foreign/out-of-range index.
    /// IDs cannot detect same-index references copied from another display list.
    #[must_use]
    pub fn mask(&self, id: MaskId) -> Option<&MaskImage> {
        self.masks.items().get(id.0)
    }
    /// All owned coverage resources, each distinct content once, indexed by
    /// [`MaskId`]. Adapters may cache uploads while these remain used.
    #[must_use]
    pub fn masks(&self) -> &[MaskImage] {
        self.masks.items()
    }
    /// Resolves a color image in this scene, or `None` for a foreign/out-of-range
    /// index. IDs cannot detect same-index references copied from another scene.
    #[must_use]
    pub fn image(&self, id: crate::ImageId) -> Option<&crate::RasterImage> {
        self.images.items().get(id.0)
    }
    /// All owned color images, each distinct content once, indexed by
    /// [`ImageId`](crate::ImageId). Adapters may cache uploads while these remain used.
    #[must_use]
    pub fn images(&self) -> &[crate::RasterImage] {
        self.images.items()
    }
    /// Window extent and scale for interpreting commands in any graphics backend.
    #[must_use]
    pub const fn viewport(&self) -> Viewport {
        self.viewport
    }
    /// Ordered immutable primitives; this slice borrows no component or GPU state.
    ///
    /// External adapters can rasterize these into a texture, canvas or host UI.
    /// Window creation and presentation remain the adapter/host's responsibility.
    #[must_use]
    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }

    /// Number of commands in the scene, including fully transparent ones.
    ///
    /// Composition omits a command that its clip has already reduced to nothing,
    /// so this counts what a backend has to encode, not what the components in the
    /// tree recorded.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }
    /// Whether no commands were recorded; the same as `len() == 0`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

// Compile-time guarantee that extracted scenes and vector preparation state can
// cross thread boundaries safely into a host's render thread.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<DisplayList>();
    assert_send_sync::<DisplayListParts>();
    assert_send_sync::<crate::VectorRasterizer>();
};

#[cfg(test)]
mod tests;
