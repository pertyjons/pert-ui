//! Backend-independent retained rectangle drawing for custom components.

use crate::{
    Color, DisplayList, DrawCommand, GradientError, MaskBlend, MaskImage, PathError, Rect,
    SceneError, StrokePrepareError, Viewport,
};

/// Crate-internal validated `const` color helper backed by [`Color::from_linear`].
pub(crate) const fn const_linear_rgb(red: f32, green: f32, blue: f32) -> Color {
    const_linear_rgba(red, green, blue, 1.0)
}

/// Crate-internal validated `const` RGBA color helper backed by [`Color::from_linear`].
pub(crate) const fn const_linear_rgba(red: f32, green: f32, blue: f32, alpha: f32) -> Color {
    match Color::from_linear(red, green, blue, alpha) {
        Ok(color) => color,
        Err(_) => panic!("invalid built-in linear color literal"),
    }
}

/// Crate-internal validated `const` opacity helper backed by [`crate::Opacity::new`].
pub(crate) const fn const_opacity(value: f32) -> crate::Opacity {
    match crate::Opacity::new(value) {
        Ok(opacity) => opacity,
        Err(_) => panic!("invalid built-in opacity literal"),
    }
}

/// Invalid drawing input or lifecycle use, the error of
/// [`Component::paint`](crate::Component::paint).
///
/// Drawing sits above [`RuntimeError`](crate::RuntimeError) and
/// [`SceneError`](crate::SceneError): every runtime failure during paint,
/// including invalid geometry and text preparation, is [`Self::Runtime`], and
/// `?` converts each leaf error such as [`GeometryError`](crate::GeometryError)
/// into that form. Scene-level failures (colors, images, vectors, gradients,
/// strokes and layer nesting) are carried transparently in [`Self::Scene`].
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{DrawError, GeometryError, Rect, RuntimeError};
/// fn bar() -> Result<Rect, DrawError> {
///     Ok(Rect::new(0.0, 0.0, -1.0, 4.0)?)
/// }
/// assert_eq!(
///     bar(),
///     Err(DrawError::Runtime(RuntimeError::Geometry(GeometryError::Negative)))
/// );
/// ```
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum DrawError {
    /// Invalid scene data, missing resource reference, or vector/stroke/layer
    /// preparation failure.
    #[error(transparent)]
    Scene(SceneError),
    /// Invalid state-relative theme paint source.
    #[error(transparent)]
    ThemePaint(#[from] crate::ThemePaintError),
    /// Updates must be flushed before recording the scene.
    #[error("flush pending component updates before painting")]
    PendingUpdates,
    /// The UI runtime rejected the operation, geometry was invalid, or text could
    /// not be prepared.
    #[error(transparent)]
    Runtime(#[from] crate::RuntimeError),
}
impl From<SceneError> for DrawError {
    fn from(error: SceneError) -> Self {
        match error {
            SceneError::Geometry(error) => Self::Runtime(crate::RuntimeError::Geometry(error)),
            error => Self::Scene(error),
        }
    }
}
impl From<GradientError> for DrawError {
    fn from(error: GradientError) -> Self {
        Self::Scene(SceneError::Gradient(error))
    }
}
impl From<PathError> for DrawError {
    fn from(error: PathError) -> Self {
        Self::Scene(SceneError::Path(error))
    }
}
impl From<StrokePrepareError> for DrawError {
    fn from(error: StrokePrepareError) -> Self {
        Self::Scene(SceneError::Stroke(error))
    }
}
crate::error::leaf_conversions!(DrawError => DrawError::Runtime);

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

/// Command recorder passed to [`crate::Component::paint`].
///
/// Record from retained component data. Binding reads belong in `update`, where
/// dependency tracking happens. Paint must not mutate state or perform I/O.
/// Commands remain cached until this component updates, a read theme role changes,
/// or the viewport changes.
pub struct Painter {
    pub(crate) font_reads: std::cell::Cell<u64>,
    pub(crate) text_drawn: std::cell::Cell<bool>,
    /// Whether this drawing placed something on the physical pixel grid, so
    /// that it is drawn again when the component's sub-pixel position changes.
    pub(crate) grid_aligned: std::cell::Cell<bool>,
    pub(crate) text_rendering: crate::TextRenderingMode,
    pub(crate) physical_origin: [f64; 2],
    pub(crate) physical_scale: f64,
    pub(crate) text: std::rc::Rc<crate::text::TextCache>,
    pub(crate) profiler: crate::tooling::profiling::Profiler,
    pub(crate) focus_within: bool,
    pub(crate) view_scale: f32,
    pub(crate) window_scale: f64,
    pub(crate) focus_read: std::cell::Cell<bool>,
    pub(crate) metrics: crate::ThemeMetrics,
    pub(crate) metric_roles: std::cell::Cell<u64>,
    /// Whether this drawing read the window extent through [`Self::viewport`].
    pub(crate) viewport_read: std::cell::Cell<bool>,
    pub(crate) paints: std::rc::Rc<Vec<(crate::ThemePaint, crate::theme::paint::Resolved)>>,
    pub(crate) paint_roles: std::cell::Cell<u64>,
    pub(crate) palette: crate::Palette,
    pub(crate) roles: std::cell::Cell<u64>,
    pub(crate) size: crate::Size,
    pub(crate) clip: Option<Rect>,
    pub(crate) child_clip: Option<crate::LayerClip>,
    pub(crate) in_foreground: bool,
    pub(crate) list: DisplayList,
}

/// Shows the component's size and clip and how many commands it has recorded,
/// not the commands or the caches.
impl std::fmt::Debug for Painter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Painter")
            .field("size", &self.size)
            .field("clip", &self.clip)
            .field("commands", &self.list.len())
            .finish_non_exhaustive()
    }
}
impl Painter {
    /// Resolves a component-state fill against its unclipped local rectangle.
    /// Subscribe even for an empty rectangle, which returns `None`. Positive
    /// bounds use the role override, group recipe or default palette source.
    /// A collapsed theme gradient uses its final stop as a solid.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, DrawError, Element, PaintGroup, PaintRole, Painter, Rect,
    ///     Runtime, RuntimeError, ThemeMode, ThemePaint, ThemePoint, ThemeSource, UpdateContext, Viewport};
    /// struct Sample;
    /// impl Component for Sample {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(),RuntimeError> { Ok(()) }
    ///     fn paint(&self, p:&mut Painter)->Result<(),DrawError>{
    ///         let bounds=Rect::from_size(p.size());
    ///         if let Some(fill)=p.resolve_paint(PaintRole::ButtonFrame,bounds) {
    ///             p.fill_rect(bounds,fill);
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui=Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(80.,24.,1.)?)?;
    /// let raised=ThemePaint::linear(ThemePoint::fraction(0.,0.)?,ThemePoint::fraction(0.,1.)?,
    ///     [(0.,ThemeSource::base_tone(0.08)?),(1.,ThemeSource::BASE)])?;
    /// ui.theme().set_group_paint(ThemeMode::Dark,PaintGroup::ControlSurface,raised)?;
    /// ui.mount_tree(Element::new("sample",Sample))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(ui.paint()?.gradients().len(),1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn resolve_paint(&self, role: crate::PaintRole, rect: Rect) -> Option<crate::Paint> {
        self.paint_roles.set(self.paint_roles.get() | role.mask());
        self.paints[role as usize].1.place(rect)
    }

    /// Prepares text for presentation inside geometry already reserved in layout.
    /// Use `MeasureContext::text` when content affects preferred size. This method
    /// tracks the style's size as a paint dependency; it never requests layout or
    /// reads bindings. Read binding content in `Component::update` with `read_paint`.
    ///
    /// Width is optional logical wrapping space. Preparation uses the same UI-local
    /// cache, configured font source (falling back only to that source's initial
    /// families, not to custom registrations or mutable role defaults), effective
    /// scale, 4096-entry/16 MiB budget and typed text errors as
    /// `MeasureContext::text`. Repainting identical text reuses its coverage.
    /// Returned owned layouts can outlive cache eviction.
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`] holding the errors of
    /// [`MeasureContext::text`](crate::MeasureContext::text):
    /// [`RuntimeError::Text`](crate::RuntimeError::Text) with
    /// [`TextError::NoFont`](crate::TextError::NoFont) when no font is available for
    /// `format`'s role, [`TextError::Geometry`](crate::TextError::Geometry) for
    /// invalid geometry (a non-finite or negative width or a zero font size),
    /// [`TextError::Font`](crate::TextError::Font) for an unreadable font, or
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) for a result beyond a
    /// [`TextLimit`](crate::TextLimit);
    /// [`RuntimeError::TextEdit`](crate::RuntimeError::TextEdit) with
    /// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge) for text longer than
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES); and
    /// [`RuntimeError::BorrowConflict`](crate::RuntimeError::BorrowConflict) when
    /// text is prepared reentrantly. The failed paint stays pending for retry.
    pub fn text(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, DrawError> {
        let format = format.into();
        let _timing = self.profiler.span(crate::ProfileOperation::Text, None, "");
        let size = self.metric(format.metric());
        Ok(self.text.prepare(
            text,
            crate::text::TextRequest::new(format, size, &self.font_reads)
                .width(width)
                .scale(crate::Viewport::raster_scale(
                    self.window_scale,
                    self.view_scale,
                )),
        )?)
    }
    /// Prepares plain text to fit `width` logical pixels inside geometry already
    /// reserved in layout, as
    /// [`MeasureContext::fitted_text`](crate::MeasureContext::fitted_text) does
    /// during layout: wrapped at the width, or kept on one line with an ellipsis
    /// replacing the grapheme clusters that do not fit.
    ///
    /// Use it for text whose width is known only while painting, such as the
    /// name inside a clip of a timeline or a node of a canvas. Tracks the
    /// style's size as a paint dependency, like [`Self::text`]. The cut is
    /// remembered per text, font, size, scale and width, so repainting the same
    /// name at the same width usually searches nothing again: the memory holds
    /// a bounded number of recent cuts. When even the ellipsis
    /// alone does not fit, the result shows the ellipsis and is wider than
    /// `width`; paint it inside [`Self::with_clip`].
    ///
    /// Inspection sees only what the component reports: report the full text
    /// yourself, and [`FittedText::shown`](crate::FittedText::shown) if the cut
    /// matters.
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`] holding the errors of
    /// [`MeasureContext::fitted_text`](crate::MeasureContext::fitted_text). The
    /// failed paint stays pending for retry.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     ColorRole, Component, Constraints, DrawError, MeasureContext, Painter, Point, Rect,
    ///     RuntimeError, Size, TextOverflow, TextStyle, UpdateContext,
    /// };
    ///
    /// /// Named items at positions of the application's own model.
    /// struct Lane(Vec<(Rect, String)>);
    /// impl Component for Lane {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(400.0, 32.0)?)
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let color = painter.color(ColorRole::OnSurface);
    ///         for (item, name) in &self.0 {
    ///             let name = painter.fitted_text(
    ///                 name,
    ///                 item.width(),
    ///                 TextStyle::Caption,
    ///                 TextOverflow::Ellipsis,
    ///             )?;
    ///             painter.with_clip(*item, |painter| {
    ///                 name.layout()
    ///                     .paint(painter, Point::new(item.x(), item.y())?, color)
    ///             })?;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// ```
    pub fn fitted_text(
        &self,
        text: &str,
        width: f32,
        format: impl Into<crate::TextFormat>,
        overflow: crate::TextOverflow,
    ) -> Result<crate::FittedText, DrawError> {
        let format = format.into();
        let _timing = self.profiler.span(crate::ProfileOperation::Text, None, "");
        let size = self.metric(format.metric());
        Ok(self.text.fit(
            text,
            crate::text::TextRequest::new(format, size, &self.font_reads).scale(
                crate::Viewport::raster_scale(self.window_scale, self.view_scale),
            ),
            width,
            overflow,
        )?)
    }
    /// Prepares rich text for geometry already reserved in layout. Font/icon and
    /// size reads subscribe paint only. Prefer `MeasureContext::rich_text` when
    /// content affects preferred size. Span colors resolve when the layout is painted.
    /// Width is optional logical wrapping space, as for [`Self::text`].
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`] holding the errors of
    /// [`MeasureContext::rich_text`](crate::MeasureContext::rich_text).
    pub fn rich_text(
        &self,
        text: &crate::RichText,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, DrawError> {
        let format = format.into();
        let _timing = self.profiler.span(crate::ProfileOperation::Text, None, "");
        let (icon_size, gap, sizes) = text.metrics(|role| self.metric(role));
        let size = self.metric(format.metric());
        Ok(self.text.prepare_rich(
            text,
            crate::text::TextRequest::new(format, size, &self.font_reads)
                .width(width)
                .scale(crate::Viewport::raster_scale(
                    self.window_scale,
                    self.view_scale,
                ))
                .inline(icon_size, gap)
                .span_sizes(&sizes),
        )?)
    }
    /// Paints a standard or custom font icon centered inside reserved logical bounds.
    /// Nominal font size is the shorter side. Ink is centered and shrunk uniformly
    /// only if it overflows, preserving aspect ratio. Coverage uses the next power
    /// of two in physical pixels, capped at
    /// [`TextError::MAX_FONT_PIXELS`](crate::TextError::MAX_FONT_PIXELS); larger
    /// icons upscale that bounded raster. Sizes in the same bucket share coverage during resize.
    /// Zero-area bounds draw nothing. Mapping reads invalidate paint only;
    /// the caller owns layout/hit bounds. Built-in indicators use this same path.
    ///
    /// # Errors
    /// As [`Self::icon_turned`].
    pub fn icon(
        &mut self,
        icon: impl Into<crate::IconSource>,
        rect: Rect,
        color: Color,
    ) -> Result<(), DrawError> {
        self.icon_turned(icon, rect, color, crate::QuarterTurn::None)
    }
    /// Paints an icon turned by a quarter turn, centered inside `rect` with the
    /// rules of [`Self::icon`]. The upright icon's coverage is reused, so a
    /// disclosure arrow can point four ways from one rasterization.
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`] holding
    /// [`RuntimeError::Font`](crate::RuntimeError::Font) with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont) for a custom icon glyph
    /// of another runtime, or [`RuntimeError::Text`](crate::RuntimeError::Text) when the
    /// icon's coverage cannot be prepared (see
    /// [`MeasureContext::rich_text`](crate::MeasureContext::rich_text)).
    /// Zero-area bounds never fail.
    pub fn icon_turned(
        &mut self,
        icon: impl Into<crate::IconSource>,
        rect: Rect,
        color: Color,
        turn: crate::QuarterTurn,
    ) -> Result<(), DrawError> {
        let [_, _, w, h] = rect.values();
        if w == 0.0 || h == 0.0 {
            return Ok(());
        }
        let size = w.min(h);
        let physical =
            (f64::from(size) * self.pixel_scale()).clamp(1.0, crate::text::MAX_FONT_PIXELS);
        let raster_size = (physical.ceil() as u32).next_power_of_two() as f32;
        let text = self.text.prepare_rich(
            &crate::RichText::new().icon(icon),
            crate::text::TextRequest::new(crate::TextStyle::Body, raster_size, &self.font_reads)
                .inline(raster_size, 0.0),
        )?;
        text.paint_icon(self, rect, color, size / raster_size, turn)
    }

    /// Whether this component or a descendant has focus. Reading subscribes paint
    /// to focus transfers, loss, hiding and removal; it does not make this component
    /// focusable. Useful for a panel outline containing focused controls.
    #[must_use]
    pub fn focus_within(&self) -> bool {
        self.focus_read.set(true);
        self.focus_within
    }

    /// Resolves a logical theme measurement and tracks a paint-only dependency.
    /// Use `MeasureContext::metric` instead when a value affects layout or hit regions.
    #[must_use]
    pub fn metric(&self, role: crate::MetricRole) -> f32 {
        self.metric_roles.set(self.metric_roles.get() | role.mask());
        self.metrics.metric(role)
    }

    /// Resolves a semantic color and tracks a paint dependency for this component.
    ///
    /// Reads in both paint callbacks are collected together on successful recording.
    /// Changing a read role refreshes this component without invalidating geometry;
    /// roles no longer read are unsubscribed. Literal `Color` values remain fixed.
    /// This is the same public path used by standard controls.
    #[must_use]
    pub fn color(&self, role: crate::ColorRole) -> Color {
        self.roles.set(self.roles.get() | role.mask());
        self.palette.color(role)
    }

    pub(crate) fn intern_paint(&mut self, paint: crate::Paint) -> crate::RecordedPaint {
        paint.record(&mut self.list)
    }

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
    /// [`SceneError::UnresolvedExternalTexture`] rather than drawing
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
    /// The component's allocation in its own local logical pixels, which may
    /// be empty. A component draws relative to its own top-left origin, so
    /// `Rect::from_size(painter.size())` covers exactly its allocation.
    ///
    /// Every painted component has been laid out: the runtime paints only
    /// after layout has given each presented component its allocation.
    #[must_use]
    pub const fn size(&self) -> crate::Size {
        self.size
    }
    /// The active clip rectangle in local coordinates, or `None` when no clip
    /// is currently active.
    #[must_use]
    pub const fn clip_rect(&self) -> Option<Rect> {
        self.clip
    }
    /// Records a clipped group in local coordinates, intersecting any outer clip.
    /// The previous clip is restored even if the callback returns an error.
    ///
    /// Local clips compose with the ancestor clip applied during composition and the
    /// viewport clip applied by the backend. A group's clip never leaks to later
    /// siblings, including when its callback panics.
    pub fn with_clip<T>(&mut self, clip: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        let previous = self.clip;
        self.clip = Some(previous.map_or(clip, |outer| outer.intersection(clip)));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(self)));
        self.clip = previous;
        match result {
            Ok(value) => value,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// Records a drawing group clipped to a rectangular silhouette (`Round`,
    /// `Cut`, or per-corner mixed) in component-local logical coordinates.
    ///
    /// Restores the prior clip even if `draw` returns an error or panics. When
    /// `shape == Shape::RECTANGLE`, behaves identically to [`Self::with_clip`]
    /// without opening an isolated layer. During scene composition, if every
    /// recorded command stays strictly clear of all four corner exclusion
    /// regions, the layer is elided with zero offscreen overhead.
    ///
    /// ```
    /// use pert_ui_runtime::{
    ///     Color, Component, DrawError, Element, Length, Painter, Rect, Runtime, RuntimeError,
    ///     Shape, UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct ClippedBanner;
    /// impl Component for ClippedBanner {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::from_size(painter.size());
    ///         painter.with_shape_clip(rect, Shape::rounded(Length::from(8)), |p| {
    ///             p.fill_rect(rect, Color::ACCENT);
    ///             Ok(())
    ///         })
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// ui.set_viewport(Viewport::new(80.0, 40.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("banner", ClippedBanner))?;
    /// ui.flush(Duration::ZERO)?;
    /// let _scene = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_shape_clip<T>(
        &mut self,
        rect: Rect,
        shape: crate::Shape,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if shape == crate::Shape::RECTANGLE {
            return self.with_clip(rect, draw);
        }
        let previous = self.clip;
        let mark = self.list.len();
        self.clip = Some(previous.map_or(rect, |outer| outer.intersection(rect)));
        self.list.push(DrawCommand::push_layer(
            rect,
            Some(crate::LayerClip::new(rect, shape)),
            crate::Opacity::OPAQUE,
        ));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(self)));
        self.clip = previous;
        match result {
            Ok(value) => {
                if self.list.len() == mark + 1 {
                    self.list.commands_mut().truncate(mark);
                } else {
                    self.list.push(DrawCommand::PopLayer);
                }
                value
            }
            Err(panic) => {
                self.list.commands_mut().truncate(mark);
                std::panic::resume_unwind(panic);
            }
        }
    }

    /// Records an isolated drawing group composited once with `opacity`.
    ///
    /// Overlapping commands inside `draw` composite at full coverage first and
    /// fade together once, eliminating double-blending. Restores layer state
    /// even if `draw` returns an error or panics. When `opacity.is_opaque()`,
    /// runs `draw` directly without opening a layer. When
    /// `opacity.is_transparent()`, runs `draw` (preserving validation errors
    /// and theme reads) and discards the group's recorded commands.
    ///
    /// ```
    /// use pert_ui_runtime::{
    ///     Color, Component, DrawError, Element, Opacity, Painter, Rect, Runtime, RuntimeError,
    ///     UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct OverlapGroup;
    /// impl Component for OverlapGroup {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         painter.with_opacity(Opacity::new(0.5)?, |p| {
    ///             p.fill_rect(Rect::new(0.0, 0.0, 30.0, 30.0)?, Color::ACCENT);
    ///             p.fill_rect(Rect::new(10.0, 10.0, 30.0, 30.0)?, Color::WHITE);
    ///             Ok(())
    ///         })
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// ui.set_viewport(Viewport::new(64.0, 64.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("group", OverlapGroup))?;
    /// ui.flush(Duration::ZERO)?;
    /// let _scene = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_opacity<T>(
        &mut self,
        opacity: crate::Opacity,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if opacity.is_opaque() {
            return draw(self);
        }
        let mark = self.list.len();
        if opacity.is_transparent() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(self)));
            self.list.commands_mut().truncate(mark);
            return match result {
                Ok(value) => value,
                Err(panic) => std::panic::resume_unwind(panic),
            };
        }
        self.list.push(DrawCommand::push_layer(
            Rect::from_size(crate::Size::ZERO),
            None,
            opacity,
        ));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(self)));
        match result {
            Ok(value) => {
                if self.list.len() == mark + 1 {
                    self.list.commands_mut().truncate(mark);
                } else {
                    self.list.push(DrawCommand::PopLayer);
                }
                value
            }
            Err(panic) => {
                self.list.commands_mut().truncate(mark);
                std::panic::resume_unwind(panic);
            }
        }
    }

    /// Sets a shaped clip applied exclusively to this component's non-surface
    /// children during scene composition, in component-local logical
    /// coordinates.
    ///
    /// Call from [`Component::paint`](crate::Component::paint); calling from
    /// [`Component::paint_foreground`](crate::Component::paint_foreground) has
    /// no effect because children have already been composed. Later calls in
    /// the same `paint` replace the earlier clip. All commands recorded by
    /// `paint` draw before the child clip opens, and all commands recorded by
    /// `paint_foreground` draw after the child clip closes. Has no effect when
    /// [`Component::clips_children`](crate::Component::clips_children) returns
    /// `false`, or when `clip.shape() == Shape::RECTANGLE` and
    /// `clip.inset().get() == 0.0`.
    ///
    /// ```
    /// use pert_ui_runtime::{
    ///     Color, Component, DrawError, Element, LayerClip, Length, Painter, Rect, Runtime,
    ///     RuntimeError, Shape, UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct Inside;
    /// impl Component for Inside {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct RoundedFrame(Option<Element>);
    /// impl Component for RoundedFrame {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         self.0.take().into_iter().collect()
    ///     }
    ///     fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::from_size(painter.size());
    ///         let shape = Shape::rounded(Length::from(10));
    ///         painter.fill_shape(rect, shape, Color::SURFACE)?;
    ///         painter.clip_children_shape(LayerClip::new(rect, shape).with_inset(Length::from(1)));
    ///         Ok(())
    ///     }
    ///     fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
    ///         let rect = Rect::from_size(painter.size());
    ///         painter.stroke_shape(rect, Shape::rounded(Length::from(10)), Length::from(1), Color::WHITE)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new(
    ///     "frame",
    ///     RoundedFrame(Some(Element::new("child", Inside))),
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// let _scene = ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn clip_children_shape(&mut self, clip: crate::LayerClip) {
        if !self.in_foreground {
            self.child_clip = Some(clip);
        }
    }

    /// Current logical window size, and the scale at which this component's
    /// coverage is prepared. This is not component layout bounds.
    ///
    /// The scale is [`Self::pixel_scale`]. The extent stays the window's and
    /// is not converted.
    ///
    /// Reading it makes this drawing depend on the window extent: a resize
    /// paints the component again even when its own size is unchanged. A
    /// drawing that needs only the scale reads [`Self::pixel_scale`], which a
    /// same-scale resize does not repaint.
    #[must_use]
    pub fn viewport(&self) -> Viewport {
        self.viewport_read.set(true);
        self.list.viewport()
    }
    /// Physical pixels per local logical pixel that raster coverage is
    /// prepared at: the window's effective scale outside a
    /// [view transform](crate::ViewTransform), and that scale times
    /// [`Self::view_scale`] inside one. A magnifying view is held at the
    /// greater of the window scale and eight physical pixels per local pixel
    /// (coverage is stretched beyond that); a shrinking view is not held.
    ///
    /// Use it to align drawing to physical pixels, as for a one-pixel line.
    /// A scale change paints the component again; reading it adds no
    /// dependency on the window extent, unlike [`Self::viewport`].
    #[must_use]
    pub const fn pixel_scale(&self) -> f64 {
        self.list.viewport().scale()
    }
    /// Accumulated [view scale](crate::ViewTransform) of this component's local
    /// space that this drawing is prepared for, 1 outside any view transform.
    ///
    /// Everything recorded here is magnified by the view, stroke widths
    /// included. Divide a length by this scale to keep a constant on-screen size,
    /// such as a cable that stays two pixels wide at every zoom. During a
    /// continuous zoom the runtime keeps a component's drawing and stretches it
    /// until the scale rests, so this is then the scale it was last prepared at,
    /// and the component paints again at the scale it is shown at once the
    /// gesture rests; see [`Component::child_transform`](crate::Component::child_transform).
    #[must_use]
    pub const fn view_scale(&self) -> f32 {
        self.view_scale
    }
    /// Fills a thin straight line, such as a separator, an underline or a
    /// caret, so that it shows at every display scale.
    ///
    /// `rect` is the line in logical pixels; its smaller side is the
    /// thickness. A [filled rectangle](Self::fill_rect) covers the pixels
    /// whose centers it contains, so a line thinner than a physical pixel can
    /// cover none, and equal lines at different positions can differ by a
    /// pixel. This rounds the thickness to whole physical pixels, at least
    /// one, about the line's own center, and the line then covers that many
    /// pixel rows or columns wherever it lies: whenever the component is
    /// prepared at its current physical scale (outside a
    /// [view transform](crate::ViewTransform), or inside a settled one within
    /// the raster-scale cap of [`Self::pixel_scale`]), its edges are moved
    /// onto the nearest physical pixel boundaries and the component is painted
    /// again when its sub-pixel position changes. While a zoom gesture is in
    /// flight or magnified past that cap, the thickness is rounded the same
    /// way and the position is not moved, so the count can differ by one
    /// there. A line that grows this way
    /// and lay inside the component's bounds and the active clip stays
    /// inside them where they have room for it. A zero thickness draws
    /// nothing.
    /// The length is unchanged, and layout is not moved.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::*;
    ///
    /// fn underline(painter: &mut Painter, width: f32, y: f32) -> Result<(), DrawError> {
    ///     let thickness = painter.metric(MetricRole::BorderWidth);
    ///     let color = painter.color(ColorRole::Divider);
    ///     painter.fill_line(Rect::new(0.0, y, width, thickness)?, color);
    ///     Ok(())
    /// }
    /// ```
    pub fn fill_line(&mut self, rect: Rect, color: Color) {
        let [x, y, w, h] = rect.values();
        let thickness = w.min(h);
        if thickness <= 0.0 {
            return;
        }
        let scale = self.pixel_scale();
        let pixels = (f64::from(thickness) * scale).round().max(1.0);
        // A span of exactly `pixels` physical pixels contains that many pixel
        // centers wherever it starts. Rounding to `f32` must not shorten it.
        let mut snapped = (pixels / scale) as f32;
        if f64::from(snapped) * scale < pixels {
            snapped = f32::from_bits(snapped.to_bits() + 1);
        }
        let grown = snapped - thickness;
        // A line that grew keeps an edge it had inside the component and the
        // active clip, so an edge line is not cut thin again; a line outside
        // them stays outside.
        let [cx, cy, cw, ch] = self
            .clip
            .map_or(Rect::from_size(self.size()), |clip| {
                clip.intersection(Rect::from_size(self.size()))
            })
            .values();
        // Without a view transform the component's own position on the
        // physical grid is known, and the line's edges go onto pixel
        // boundaries, half a pixel from every center.
        let aligned = (self.physical_scale - scale).abs() < 1e-6;
        if aligned {
            self.grid_aligned.set(true);
        }
        let place = |start: f32, low: f32, extent: f32, origin: f64| {
            let centered = start - grown / 2.0;
            let inside = start >= low && start + thickness <= low + extent;
            let kept = inside && extent >= snapped;
            // Rounding can put the upper limit a unit below the lower one.
            let high = (low + extent - snapped).max(low);
            let placed = if grown > 0.0 && kept {
                centered.clamp(low, high)
            } else {
                centered
            };
            if !aligned {
                return placed;
            }
            let physical = origin + f64::from(placed) * scale;
            let local = |edge: f64| ((edge - origin) / scale) as f32;
            let nearest = local(physical.round());
            // A line kept inside its limits is not rounded out of them.
            if kept && nearest < low {
                local(physical.ceil())
            } else if kept && nearest > high {
                local(physical.floor())
            } else {
                nearest
            }
        };
        let [ox, oy] = self.physical_origin;
        let line = if h <= w {
            Rect::new(x, place(y, cy, ch, oy), w, snapped)
        } else {
            Rect::new(place(x, cx, cw, ox), y, snapped, h)
        };
        // The inputs are a valid rectangle and a finite positive scale.
        if let Ok(line) = line {
            self.fill_rect(line, color);
        }
    }
    /// Fills a rectangle with a solid color or a component-local gradient.
    /// A gradient uses the analytic rectangle's pixel-center coverage. Its
    /// positions stay anchored when the rectangle or ancestor clip changes.
    /// Later commands draw over earlier commands.
    ///
    /// A solid rectangle is intersected with the active clip when recorded and only the
    /// result is kept, since intersecting a rectangle with a rectangle is exact. An
    /// empty intersection is a zero-area rectangle, never a negative one, and
    /// produces no pixels. Compare [`Self::draw_mask`], which must carry its clip.
    pub fn fill_rect(&mut self, rect: Rect, paint: impl Into<crate::Paint>) {
        let color = match paint.into() {
            crate::Paint::Solid(c) => c,
            crate::Paint::Gradient(g) => {
                if !rect.is_empty() {
                    let fill = crate::Paint::Gradient(self.list.intern_gradient(&g));
                    self.list.push(DrawCommand::draw_shape(
                        crate::ShapeGeometry::Rect {
                            rect,
                            shape: crate::Shape::RECTANGLE,
                        },
                        Some(fill),
                        None,
                        self.clip,
                    ));
                }
                return;
            }
            _ => return,
        };
        let rect = self.clip.map_or(rect, |clip| rect.intersection(clip));
        self.list.push(DrawCommand::FillRect { rect, color });
    }
}

#[cfg(test)]
mod tests;
