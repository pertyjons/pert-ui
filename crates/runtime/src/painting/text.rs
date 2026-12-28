//! Text and icons prepared for one drawing.

use super::{error::DrawError, painter::Painter};
use crate::{Color, Rect};

impl Painter {
    /// Text of the theme's size for `format` at the drawing's scale, which
    /// subscribes to what it reads.
    fn request(&self, format: crate::TextFormat) -> crate::text::TextRequest<'_> {
        let size = self.metric(format.metric());
        crate::text::TextRequest::new(format, size, &self.reads.fonts).scale(
            crate::Viewport::raster_scale(self.window_scale, self.view_scale),
        )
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
        let _timing = self.time(crate::ProfileOperation::Text);
        let request = self.request(format).width(width);
        Ok(self.text.prepare(text, request)?)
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
        let _timing = self.time(crate::ProfileOperation::Text);
        Ok(self.text.fit(text, self.request(format), width, overflow)?)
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
        let _timing = self.time(crate::ProfileOperation::Text);
        let (icon_size, gap, sizes) = text.metrics(|role| self.metric(role));
        let request = self.request(format).width(width);
        let request = request.inline(icon_size, gap).span_sizes(&sizes);
        Ok(self.text.prepare_rich(text, request)?)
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
        if rect.is_empty() {
            return Ok(());
        }
        let size = rect.width().min(rect.height());
        let physical =
            (f64::from(size) * self.pixel_scale()).clamp(1.0, crate::text::MAX_FONT_PIXELS);
        let raster_size = (physical.ceil() as u32).next_power_of_two() as f32;
        let text = self.text.prepare_rich(
            &crate::RichText::new().icon(icon),
            crate::text::TextRequest::new(crate::TextStyle::Body, raster_size, &self.reads.fonts)
                .inline(raster_size, 0.0),
        )?;
        text.paint_icon(self, rect, color, size / raster_size, turn)
    }
}

/// Where text prepared at the window's physical scale is drawn so that its
/// horizontal stems stay crisp: its rows on whole physical pixels, and its
/// columns too when a phase makes up for the rest.
pub(crate) struct TextSnap {
    /// The physical position of the masks.
    pub(crate) pixel: [f64; 2],
    /// The same position in local coordinates.
    pub(crate) origin: [f32; 2],
    /// The local position of the text itself, for its decorations.
    pub(crate) lines: [f32; 2],
    /// The quarter pixels from the masks' column to the text, or `None` for
    /// masks at the text's exact horizontal position.
    pub(crate) phase: Option<u8>,
}

/// The nearest whole number, the greater of two.
pub(crate) fn nearest(value: f64) -> f64 {
    (value + 0.5).floor()
}

impl Painter {
    /// The physical position of a local one.
    pub(crate) fn to_physical(&self, [x, y]: [f32; 2]) -> [f64; 2] {
        let [left, top] = self.physical_origin;
        [
            left + f64::from(x) * self.physical_scale,
            top + f64::from(y) * self.physical_scale,
        ]
    }
    /// The local position of a physical one.
    pub(crate) fn to_local(&self, [x, y]: [f64; 2]) -> [f32; 2] {
        let [left, top] = self.physical_origin;
        [
            ((x - left) / self.physical_scale) as f32,
            ((y - top) / self.physical_scale) as f32,
        ]
    }
    /// Whether a mask rasterized at `scale` is drawn pixel for pixel.
    pub(crate) fn at_raster_scale(&self, scale: f32) -> bool {
        (self.physical_scale - f64::from(scale)).abs() < 0.001
    }
    /// Snaps upright text at the local `origin`, across to a quarter pixel when
    /// `phased`. Vertical baselines take whole pixels, so that phase caches hold
    /// 4 phases instead of 16.
    pub(crate) fn snap_text(&self, origin: crate::Point, phased: bool) -> TextSnap {
        let [x, y] = self.to_physical([origin.x(), origin.y()]);
        let row = nearest(y);
        if phased {
            let quarter = nearest(x * 4.0) * 0.25;
            let pixel = [quarter.floor(), row];
            TextSnap {
                pixel,
                origin: self.to_local(pixel),
                lines: self.to_local([quarter, row]),
                phase: Some(((quarter - pixel[0]) * 4.0) as u8),
            }
        } else {
            // The exact horizontal alignment stays, for example of
            // right-aligned monospace readouts.
            let [_, top] = self.to_local([x, row]);
            TextSnap {
                pixel: [x, row],
                origin: [origin.x(), top],
                lines: [origin.x(), top],
                phase: None,
            }
        }
    }
}
