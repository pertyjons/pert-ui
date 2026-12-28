//! Coverage masks, images and textures the application draws itself.

use super::painter::Painter;
use crate::{Color, DrawCommand, MaskBlend, MaskImage, Rect};

/// Drawing options for [`Painter::draw_external_texture`].
///
/// Defaults to [`ImageSampling::Linear`](crate::ImageSampling::Linear),
/// [`QuarterTurn::None`](crate::QuarterTurn::None),
/// [`ExternalTextureAlpha::Premultiplied`](crate::ExternalTextureAlpha::Premultiplied),
/// and [`Color::WHITE`] tint.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Color, ExternalTextureAlpha, ExternalTextureOptions, ImageSampling, QuarterTurn};
///
/// let options = ExternalTextureOptions::new()
///     .with_sampling(ImageSampling::Nearest)
///     .with_turn(QuarterTurn::Right)
///     .with_alpha(ExternalTextureAlpha::Opaque)
///     .with_tint(Color::from_linear(1.0, 1.0, 1.0, 0.5)?);
/// assert_eq!(options.sampling(), ImageSampling::Nearest);
/// assert_eq!(options.turn(), QuarterTurn::Right);
/// assert_eq!(options.alpha(), ExternalTextureAlpha::Opaque);
/// assert_eq!(options.tint().alpha(), 0.5);
/// # Ok::<(), pert_ui::SceneError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct ExternalTextureOptions {
    sampling: crate::ImageSampling,
    turn: crate::QuarterTurn,
    alpha: crate::ExternalTextureAlpha,
    tint: Color,
}

impl Default for ExternalTextureOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalTextureOptions {
    /// Creates options with [`ImageSampling::Linear`](crate::ImageSampling::Linear),
    /// [`QuarterTurn::None`](crate::QuarterTurn::None),
    /// [`ExternalTextureAlpha::Premultiplied`](crate::ExternalTextureAlpha::Premultiplied),
    /// and [`Color::WHITE`] tint.
    pub const fn new() -> Self {
        Self {
            sampling: crate::ImageSampling::Linear,
            turn: crate::QuarterTurn::None,
            alpha: crate::ExternalTextureAlpha::Premultiplied,
            tint: Color::WHITE,
        }
    }

    /// Sets how source pixels are filtered onto covered physical pixels.
    pub const fn with_sampling(mut self, sampling: crate::ImageSampling) -> Self {
        self.sampling = sampling;
        self
    }

    /// Sets the quarter turn of the source inside the destination rectangle.
    pub const fn with_turn(mut self, turn: crate::QuarterTurn) -> Self {
        self.turn = turn;
        self
    }

    /// Sets how sampled source alpha is interpreted before tinting and blending.
    pub const fn with_alpha(mut self, alpha: crate::ExternalTextureAlpha) -> Self {
        self.alpha = alpha;
        self
    }

    /// Sets the straight-alpha linear multiplier applied to sampled pixels.
    pub const fn with_tint(mut self, tint: Color) -> Self {
        self.tint = tint;
        self
    }

    /// How source pixels are filtered.
    #[must_use]
    pub const fn sampling(self) -> crate::ImageSampling {
        self.sampling
    }

    /// Quarter turn of the source inside the destination rectangle.
    #[must_use]
    pub const fn turn(self) -> crate::QuarterTurn {
        self.turn
    }

    /// How sampled source alpha is interpreted.
    #[must_use]
    pub const fn alpha(self) -> crate::ExternalTextureAlpha {
        self.alpha
    }

    /// Straight-alpha linear tint multiplier.
    #[must_use]
    pub const fn tint(self) -> Color {
        self.tint
    }
}

impl Painter {
    /// Records a shared coverage image at local logical bounds, using the active clip.
    /// Adapters multiply image coverage by the solid or gradient paint and blend in linear space.
    ///
    /// The whole image maps onto `rect`, whatever its pixel dimensions. Unlike
    /// [`Self::fill_rect`], the destination is recorded unclipped and the active
    /// clip travels with the command, because shrinking the destination would
    /// rescale the image rather than crop it; the backend crops the quad and its
    /// source region together, so a cropped mask keeps the sampling it would have
    /// had uncropped.
    pub fn draw_mask(&mut self, image: &MaskImage, rect: Rect, paint: impl Into<crate::Paint>) {
        self.draw_mask_turned(image, rect, paint, crate::QuarterTurn::None);
    }
    /// Records a coverage image turned by a quarter turn inside `rect`.
    ///
    /// `rect` is where the turned picture appears, so for
    /// [`QuarterTurn::Right`](crate::QuarterTurn::Right) and
    /// [`QuarterTurn::Left`](crate::QuarterTurn::Left) its width corresponds to the
    /// image's height. The same coverage is sampled: nothing is rasterized again
    /// and the scene shares the resource with upright uses. A gradient paint stays
    /// anchored in destination coordinates while the mask's source UVs turn.
    /// Placement and clipping are otherwise those of [`Self::draw_mask`].
    pub fn draw_mask_turned(
        &mut self,
        image: &MaskImage,
        rect: Rect,
        paint: impl Into<crate::Paint>,
        turn: crate::QuarterTurn,
    ) {
        self.draw_mask_blended(image, rect, paint, turn, MaskBlend::Linear);
    }
    /// Records a coverage mask turned by `turn` inside `rect` with an explicit
    /// [`MaskBlend`] mode, using the active clip.
    ///
    /// Placement, quarter-turn orientation, resource sharing and clipping match
    /// [`Self::draw_mask_turned`]. [`TextLayout::paint`](crate::TextLayout::paint)
    /// and [`TextLayout::paint_turned`](crate::TextLayout::paint_turned) record
    /// [`MaskBlend::Text`] so glyph edges receive foreground-luminance contrast
    /// compensation under linear-light blending; vector fills,
    /// [`Self::draw_mask`] and [`Self::draw_mask_turned`] use
    /// [`MaskBlend::Linear`].
    pub fn draw_mask_blended(
        &mut self,
        image: &MaskImage,
        rect: Rect,
        paint: impl Into<crate::Paint>,
        turn: crate::QuarterTurn,
        blend: MaskBlend,
    ) {
        let mask = self.list.intern_mask(image);
        let paint = self.intern_paint(paint.into());
        self.list.push(DrawCommand::DrawMask {
            rect,
            mask,
            paint,
            turn,
            blend,
            clip: self.clip,
        });
    }
    /// Records a color image at local logical bounds, using the active clip.
    ///
    /// The whole image maps onto `rect`, whatever its pixel dimensions, so the
    /// caller chooses the aspect ratio; `Image` does that for
    /// ordinary use. As with [`Self::draw_mask`], the destination is recorded
    /// unclipped and the active clip travels with the command, so a clip crops
    /// the image rather than rescaling it. Recording clones a shared handle; it
    /// neither copies nor converts pixels, and equal images recorded several times
    /// share one entry in the scene.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # use pert_ui::{component::*, prelude::*};
    /// struct Swatch(RasterImage);
    /// impl Component for Swatch {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::new(0.0, 0.0, 32.0, 32.0)?;
    ///         painter.draw_image(&self.0, rect, ImageSampling::Nearest);
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    /// let pixels = [0, 0, 0, 255, 255, 255, 255, 255].repeat(2);
    /// ui.mount_tree(Element::new("swatch", Swatch(RasterImage::from_srgba8(2, 2, pixels)?)))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert_eq!(scene.images().len(), 1);
    /// assert!(matches!(
    ///     scene.commands()[0],
    ///     DrawCommand::DrawImage { sampling: ImageSampling::Nearest, .. }
    /// ));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn draw_image(
        &mut self,
        image: &crate::RasterImage,
        rect: Rect,
        sampling: crate::ImageSampling,
    ) {
        self.draw_image_tinted(image, rect, sampling, Color::WHITE);
    }
    /// Records a color image multiplied by a straight-alpha linear tint.
    ///
    /// Each pixel's color is multiplied by the tint's color and its alpha by the
    /// tint's alpha, so `Color::from_linear(1.0, 1.0, 1.0, 0.5)` fades the image to half
    /// opacity and [`Color::WHITE`] leaves it unchanged. A fully transparent tint
    /// draws nothing. Placement and clipping are those of [`Self::draw_image`].
    pub fn draw_image_tinted(
        &mut self,
        image: &crate::RasterImage,
        rect: Rect,
        sampling: crate::ImageSampling,
        tint: Color,
    ) {
        self.draw_image_turned(image, rect, sampling, tint, crate::QuarterTurn::None);
    }
    /// Records a tinted color image turned by a quarter turn inside `rect`, with
    /// the placement rule of [`Self::draw_mask_turned`].
    pub fn draw_image_turned(
        &mut self,
        image: &crate::RasterImage,
        rect: Rect,
        sampling: crate::ImageSampling,
        tint: Color,
        turn: crate::QuarterTurn,
    ) {
        let id = self.list.intern_image(image);
        self.list.push(DrawCommand::DrawImage {
            rect,
            image: id,
            tint,
            sampling,
            turn,
            clip: self.clip,
        });
    }
    /// Records a host-owned external texture at local logical bounds `rect`,
    /// using the active clip and `options`.
    ///
    /// The whole texture maps onto `rect`, and the active clip travels with
    /// the command so clipping crops the texture and its source UVs together,
    /// matching [`Self::draw_image`]. The scene stores only the opaque
    /// [`ExternalTextureId`](crate::ExternalTextureId); the host's renderer
    /// resolves it when encoding or rendering. A renderer that has not
    /// registered `texture` reports
    /// [`SceneError::UnresolvedExternalTexture`](crate::SceneError::UnresolvedExternalTexture) rather than drawing
    /// placeholder pixels or silently dropping the command.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # use pert_ui::{component::*, prelude::*};
    /// struct ViewportCard(ExternalTextureId);
    /// impl Component for ViewportCard {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::new(4.0, 4.0, 32.0, 24.0)?;
    ///         painter.draw_external_texture(
    ///             self.0,
    ///             rect,
    ///             ExternalTextureOptions::new().with_alpha(ExternalTextureAlpha::Opaque),
    ///         );
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    /// let id = ExternalTextureId::from_raw(1).ok_or("non-zero")?;
    /// ui.mount_tree(Element::new("card", ViewportCard(id)))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert!(matches!(
    ///     scene.commands()[0],
    ///     DrawCommand::DrawExternalTexture {
    ///         texture,
    ///         alpha: ExternalTextureAlpha::Opaque,
    ///         ..
    ///     } if texture == id
    /// ));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn draw_external_texture(
        &mut self,
        texture: crate::ExternalTextureId,
        rect: Rect,
        options: ExternalTextureOptions,
    ) {
        self.list.push(DrawCommand::draw_external_texture(
            rect,
            texture,
            options.sampling(),
            options.turn(),
            options.alpha(),
            options.tint(),
            self.clip,
        ));
    }
}
