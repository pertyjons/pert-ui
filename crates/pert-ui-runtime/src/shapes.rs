//! Shapes drawn as one command each: rectangles with round or cut corners,
//! arcs and triangles, whose coverage a renderer computes per pixel.
use crate::{
    ArcGeometry, Border, Color, CornerPosition, DrawCommand, DrawError, Length, Paint, Painter,
    Point, Rect, Shadow, Shape, ShapeGeometry, ShapeStyle, TriangleGeometry,
};

impl Painter {
    /// Strokes a circular arc with round end caps in local logical coordinates.
    /// Angles are degrees clockwise from the rightward radius in screen coordinates.
    /// `start_degrees` may be any finite angle; `sweep_degrees` must be in 0..=360.
    /// Radius is measured to the stroke center. Zero sweep or width draws nothing;
    /// 360 degrees draws a complete ring. The stroke extends half its width on
    /// either side of the radius. Layout and hit bounds remain the widget's own.
    /// The width is not snapped to whole pixels. A stroke narrower than one
    /// physical pixel is drawn one pixel wide with its coverage scaled by its
    /// width, so it fades out as it narrows.
    ///
    /// The arc is recorded as one [`DrawCommand::DrawShape`]: a renderer
    /// computes its coverage per pixel, so nothing is rasterized or cached on
    /// the UI thread, and a new angle, size or width costs the same as a
    /// repeated one. No backend types are exposed.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ColorRole, Component, DrawCommand, DrawError, Element, Length,
    ///     Painter, Point, Runtime, RuntimeError, UpdateContext, Viewport};
    /// struct ArcWidget;
    /// impl Component for ArcWidget {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         p.stroke_arc(Point::new(20.0, 20.0)?, Length::new(16.0)?, 135.0, 180.0,
    ///             Length::new(2.0)?, p.color(ColorRole::Primary))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(40.0, 40.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("arc", ArcWidget))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert!(matches!(scene.commands(), [DrawCommand::DrawShape { .. }]));
    /// assert!(scene.masks().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`SceneError::Path`](crate::SceneError::Path) with
    /// [`PathError::InvalidParameter`](crate::PathError::InvalidParameter) for a non-finite
    /// angle or a sweep outside `0..=360`, and [`DrawError::Runtime`] holding
    /// [`RuntimeError::Geometry`](crate::RuntimeError::Geometry) for unrepresentable
    /// bounds.
    pub fn stroke_arc(
        &mut self,
        center: Point,
        radius: Length,
        start_degrees: f32,
        sweep_degrees: f32,
        width: Length,
        paint: impl Into<Paint>,
    ) -> Result<(), DrawError> {
        if !start_degrees.is_finite()
            || !sweep_degrees.is_finite()
            || !(0.0..=360.0).contains(&sweep_degrees)
        {
            return Err(crate::PathError::InvalidParameter.into());
        }
        if sweep_degrees == 0.0 || width.get() == 0.0 {
            return Ok(());
        }
        let extent = radius.get() + width.get() * 0.5;
        Rect::new(
            center.x() - extent,
            center.y() - extent,
            extent * 2.0,
            extent * 2.0,
        )?;
        let arc = ArcGeometry::new(center, radius, start_degrees, sweep_degrees, width)?;
        let fill = self.intern_paint(paint.into());
        self.list.push(DrawCommand::draw_shape(
            ShapeGeometry::Arc(arc),
            Some(fill),
            None,
            self.clip,
        ));
        Ok(())
    }
    /// Fills a triangle defined by three local logical points, in either winding order.
    /// Collinear/coincident points draw nothing. The triangle is recorded as
    /// one [`DrawCommand::DrawShape`], antialiased per pixel by the renderer
    /// at the current DPI/zoom; nothing is rasterized or cached on the UI
    /// thread. Clipping preserves coordinates. No backend types or
    /// application-side cache management are required.
    ///
    /// # Errors
    /// Returns [`DrawError::Runtime`] holding
    /// [`RuntimeError::Geometry`](crate::RuntimeError::Geometry) for an unrepresentable
    /// bounding rectangle.
    pub fn fill_triangle(
        &mut self,
        vertices: [Point; 3],
        paint: impl Into<Paint>,
    ) -> Result<(), DrawError> {
        // Collinear points draw nothing, whatever their extent.
        let Some(triangle) = TriangleGeometry::new(vertices) else {
            return Ok(());
        };
        let [a, b, c] = vertices;
        let x = a.x().min(b.x()).min(c.x());
        let y = a.y().min(b.y()).min(c.y());
        let width = a.x().max(b.x()).max(c.x()) - x;
        let height = a.y().max(b.y()).max(c.y()) - y;
        Rect::new(x, y, width, height)?;
        let fill = self.intern_paint(paint.into());
        self.list.push(DrawCommand::draw_shape(
            ShapeGeometry::Triangle(triangle),
            Some(fill),
            None,
            self.clip,
        ));
        Ok(())
    }
    /// Fills a silhouette with antialiased coverage. A shape whose corners
    /// all have size zero, such as [`Shape::RECTANGLE`], is recorded as a
    /// [`DrawCommand::FillRect`], as [`Self::fill_rect`] records it; any other shape is
    /// recorded as [`Self::draw_shape`] records a fill, with that method's
    /// pixel snapping and corner rules. Zero area draws nothing. No backend
    /// or OS types are required.
    ///
    /// Fill and then [`Self::stroke_shape`] are two commands, each
    /// antialiased on its own; [`Self::draw_shape`] draws both as one
    /// silhouette.
    ///
    /// # Errors
    /// As [`Self::draw_shape`].
    pub fn fill_shape(
        &mut self,
        rect: Rect,
        shape: Shape,
        color: impl Into<Paint>,
    ) -> Result<(), DrawError> {
        let square = [
            CornerPosition::TopLeft,
            CornerPosition::TopRight,
            CornerPosition::BottomRight,
            CornerPosition::BottomLeft,
        ]
        .iter()
        .all(|at| shape.corner(*at).size().get() == 0.0);
        if square {
            self.fill_rect(rect, color);
            return Ok(());
        }
        self.draw_shape(rect, shape, ShapeStyle::fill(color))
    }
    /// Draws a silhouette's fill, its border, or both as **one** command: the
    /// border lies inside `rect` over the fill, and the two are composited as
    /// one covered silhouette, so no background shows between them. Fill and
    /// then [`Self::stroke_shape`] are two commands, each antialiased on its
    /// own.
    ///
    /// The command is [`DrawCommand::DrawShape`]: a backend computes coverage
    /// per pixel from the geometry, so nothing is rasterized or cached on the
    /// UI thread, and any size, corner or border costs the same. The
    /// rectangle's edges snap to physical pixels as a filled rectangle's do,
    /// the border is a whole number of physical pixels wide (at least one for
    /// a positive width), and corners that do not fit are scaled down together
    /// as CSS does. A zero-area rectangle, a style with neither a fill nor a
    /// border of positive width, draws nothing.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ColorRole, Component, Corner, CornerPosition, DrawCommand, DrawError,
    ///     Element, Length, Painter, Rect, Runtime, RuntimeError, Shape, ShapeStyle,
    ///     UpdateContext, Viewport};
    /// struct Card;
    /// impl Component for Card {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let shape = Shape::rounded(Length::new(8.0)?)
    ///             .with_corner(CornerPosition::TopRight, Corner::cut(Length::new(12.0)?));
    ///         let style = ShapeStyle::fill(p.color(ColorRole::SurfaceContainer))
    ///             .with_border(Length::new(1.0)?, p.color(ColorRole::Outline));
    ///         p.draw_shape(Rect::new(10.0, 10.0, 200.0, 120.0)?, shape, style)
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(240.0, 160.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("card", Card))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert!(matches!(scene.commands(), [DrawCommand::DrawShape { .. }]));
    /// assert!(scene.masks().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// None today; the result is reserved for geometry a later paint kind
    /// cannot represent.
    pub fn draw_shape(
        &mut self,
        rect: Rect,
        shape: Shape,
        style: ShapeStyle,
    ) -> Result<(), DrawError> {
        let [_, _, w, h] = rect.values();
        let (fill, border, inset) = style.into_parts();
        let border = border.filter(|(width, _)| width.get() > 0.0);
        if w == 0.0 || h == 0.0 || (fill.is_none() && border.is_none()) {
            return Ok(());
        }
        let fill = fill.map(|p| p.record(&mut self.list));
        let border = border.map(|(w, p)| Border::new(w, p.record(&mut self.list)));
        self.list.push(DrawCommand::draw_shape(
            if inset.get() > 0.0 {
                ShapeGeometry::InsetRect { rect, shape, inset }
            } else {
                ShapeGeometry::Rect { rect, shape }
            },
            fill,
            border,
            self.clip,
        ));
        Ok(())
    }
    /// Draws an outer drop shadow behind the silhouette `(rect, shape)` with
    /// `shadow` geometry and straight-alpha linear `color`.
    ///
    /// Recorded as one [`DrawCommand::DrawShadow`]: a backend evaluates its
    /// analytic coverage per pixel without blur passes or cached shadow masks.
    /// Zero alpha, zero area, or a negative spread that collapses the shadow
    /// box records nothing. Call this before filling the casting shape so the
    /// shadow lies behind it; the shadow covers the interior as well (no
    /// interior cutout), so painting an opaque fill directly over it avoids
    /// edge halos at antialiased corners.
    ///
    /// Unlike ordinary drawing commands, an outer shadow extends outside this
    /// component's own allocated bounds up to its ancestor clip intersected
    /// with any explicit [`Self::with_clip`]. A clipping parent such as
    /// `Container` or `ScrollArea`
    /// still clips its children's shadows at its edge. Shadows draw in normal
    /// paint order, so a later sibling's shadow paints over an earlier sibling.
    /// Presentation culling follows the existing contract: a hidden or fully
    /// clipped component casts no shadow back across its clip boundary, and
    /// single-component captures crop to the component's own `border_box`.
    /// Physical shadow spans or parameters beyond `PreparedShadow`'s
    /// 65 536-pixel evaluation domain are refused by the renderer with
    /// `ShapePrepareError::OutOfRange`.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Shadow, Color, ColorRole, Component, DrawCommand, DrawError,
    ///     Element, Length, Painter, Point, Rect, Runtime, RuntimeError, Shape,
    ///     UpdateContext, Viewport};
    /// struct ElevatedCard;
    /// impl Component for ElevatedCard {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let bounds = Rect::new(20.0, 20.0, 120.0, 60.0)?;
    ///         let shape = Shape::rounded(Length::new(8.0)?);
    ///         let shadow = Shadow::new(Length::new(12.0)?)
    ///             .with_offset(Point::new(0.0, 4.0)?);
    ///         p.shadow_shape(bounds, shape, shadow, Color::from_linear(0.0, 0.0, 0.0, 0.4)?);
    ///         p.fill_shape(bounds, shape, p.color(ColorRole::Surface))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(200.0, 140.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("card", ElevatedCard))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert!(matches!(
    ///     scene.commands(),
    ///     [DrawCommand::DrawShadow { .. }, DrawCommand::DrawShape { .. }]
    /// ));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shadow_shape(&mut self, rect: Rect, shape: Shape, shadow: Shadow, color: Color) {
        if color.alpha() == 0.0 {
            return;
        }
        let [_, _, w, h] = rect.values().map(f64::from);
        let spread = f64::from(shadow.spread());
        if w == 0.0 || h == 0.0 || !(w + 2.0 * spread > 0.0 && h + 2.0 * spread > 0.0) {
            return;
        }
        self.list.push(DrawCommand::draw_shadow(
            crate::ShadowCaster::shape(rect, shape),
            shadow,
            color,
            self.clip,
        ));
    }

    /// Shades the inside rim of a shape, usually after filling it.
    /// Positive spread thickens the rim. A positive y offset darkens the
    /// top. The stationary shape clips the shadow, including rounded or cut
    /// corners, together with the ordinary component and painter clips.
    /// A zero-area rectangle or transparent color records nothing.
    /// Uses the same physical evaluation limits as [`Self::shadow_shape`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Painter, Rect, Shape, Length, Shadow, Color, DrawError};
    /// fn well(p: &mut Painter) -> Result<(), DrawError> {
    ///     let rect = Rect::new(4., 4., 60., 30.)?;
    ///     let shape = Shape::rounded(Length::from(6));
    ///     p.fill_shape(rect, shape, Color::WHITE)?;
    ///     p.inner_shadow_shape(rect, shape, Shadow::new(Length::from(5)),
    ///         Color::from_srgb8(0, 0, 0, 100));
    ///     Ok(())
    /// }
    /// ```
    pub fn inner_shadow_shape(&mut self, rect: Rect, shape: Shape, shadow: Shadow, color: Color) {
        if !rect.is_empty() && color.alpha() != 0. {
            self.list.push(DrawCommand::draw_shadow(
                crate::ShadowCaster::inner_shape(rect, shape),
                shadow,
                color,
                self.clip,
            ));
        }
    }

    /// Draws an outer shadow cast by the coverage of `image` drawn over
    /// `rect`, with `shadow` geometry and straight-alpha linear `color`: a
    /// drop shadow, a glow or an outline, as [`Shadow`] shows.
    ///
    /// Call it before [`Self::draw_mask`] with the same image and rectangle
    /// so the shadow lies behind the mask. Recorded as one
    /// [`DrawCommand::DrawShadow`] with a
    /// [`ShadowCaster::Mask`](crate::ShadowCaster::Mask); a zero alpha or a
    /// zero-area rectangle records nothing. The shadow extends outside this
    /// component's allocation up to its ancestor clip, as
    /// [`Self::shadow_shape`] describes.
    ///
    /// A renderer derives the shadow once from the mask's coverage, at the
    /// mask's own resolution, and reuses it while consecutive frames draw it
    /// unchanged; see [`VectorRasterizer`](crate::VectorRasterizer). Changing
    /// the color costs nothing extra, while a blur radius, spread or mask
    /// that changes every frame derives a new shadow every frame. Use it for
    /// masks drawn near their pixel size: one drawn much smaller than its
    /// pixels can exceed [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS)
    /// once grown by the shadow's reach, which a renderer refuses with
    /// [`SceneError::CoverageTooLarge`](crate::SceneError::CoverageTooLarge).
    /// The derived shadow is one mask, so it also counts toward a renderer's
    /// own mask limits, such as the GPU renderer's largest texture side.
    /// With a zero blur radius the offset is rounded to whole physical
    /// pixels, so a hard shadow stays as crisp as the mask.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Color, Component, DrawCommand, DrawError, Element, Length, MaskImage,
    ///     Painter, Rect, Runtime, RuntimeError, Shadow, ShadowCaster,
    ///     UpdateContext, Viewport};
    /// struct Glowing;
    /// impl Component for Glowing {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let mask = MaskImage::new(2, 2, vec![255, 0, 0, 255])?;
    ///         let rect = Rect::new(20.0, 20.0, 16.0, 16.0)?;
    ///         let glow = Shadow::new(Length::new(6.0)?).with_spread(1.0)?;
    ///         p.shadow_mask(&mask, rect, glow, Color::from_linear(1.0, 0.8, 0.2, 0.8)?);
    ///         p.draw_mask(&mask, rect, Color::WHITE);
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(60.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("glow", Glowing))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert!(matches!(
    ///     scene.commands(),
    ///     [DrawCommand::DrawShadow { caster: ShadowCaster::Mask { .. }, .. },
    ///      DrawCommand::DrawMask { .. }]
    /// ));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shadow_mask(
        &mut self,
        image: &crate::MaskImage,
        rect: Rect,
        shadow: Shadow,
        color: Color,
    ) {
        self.shadow_mask_turned(image, rect, shadow, color, crate::QuarterTurn::None);
    }

    /// Draws the shadow of a coverage mask turned by a quarter turn inside
    /// `rect`, as [`Self::draw_mask_turned`] places the mask. The shadow's
    /// offset stays in window directions whatever the turn; otherwise as
    /// [`Self::shadow_mask`].
    pub fn shadow_mask_turned(
        &mut self,
        image: &crate::MaskImage,
        rect: Rect,
        shadow: Shadow,
        color: Color,
        turn: crate::QuarterTurn,
    ) {
        let [_, _, w, h] = rect.values();
        if color.alpha() == 0.0 || w == 0.0 || h == 0.0 {
            return;
        }
        let mask = self.list.intern_mask(image);
        self.list.push(DrawCommand::draw_shadow(
            crate::ShadowCaster::mask(rect, mask, turn),
            shadow,
            color,
            self.clip,
        ));
    }

    /// Draws an outer shadow cast by `path` filled or stroked as `style`
    /// describes, with `shadow` geometry and straight-alpha linear `color`.
    ///
    /// Call it before [`Self::fill_path`], [`Self::stroke_path`] or
    /// [`Self::stroke_polyline`] with the same geometry, so the shadow lies
    /// behind it; a polyline is [`Path::polyline`](crate::Path::polyline).
    /// Recorded as one [`DrawCommand::DrawShadow`] with a
    /// [`ShadowCaster::Vector`](crate::ShadowCaster::Vector); a zero alpha
    /// or a zero-width stroke records nothing. The shadow extends outside
    /// this component's allocation up to its ancestor clip, as
    /// [`Self::shadow_shape`] describes, and geometry just outside the clip
    /// or the window still casts into it.
    ///
    /// A renderer covers the geometry at the shadow's offset and, for a
    /// positive blur radius or a nonzero spread, derives the shadow from that
    /// coverage once and reuses it while consecutive frames draw it
    /// unchanged; an unblurred, unspread shadow is drawn as the geometry
    /// itself. See [`Self::shadow_mask`] for what changes cost and the
    /// limits on the derived mask, which spans the visible part of the
    /// shadow at the frame's resolution.
    ///
    /// # Errors
    /// Recording cannot fail; the `Result` matches [`Self::stroke_path`].
    /// Preparing the shadow for a frame reports the errors of
    /// [`VectorRasterizer::prepare`](crate::VectorRasterizer::prepare).
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Color, Component, DrawError, Element, Length, Painter, Path, Point,
    ///     Runtime, RuntimeError, Shadow, StrokeStyle, UpdateContext, VectorStyle, Viewport};
    /// struct Trace;
    /// impl Component for Trace {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let points = [Point::new(10.0, 40.0)?, Point::new(50.0, 10.0)?, Point::new(90.0, 30.0)?];
    ///         let line = Path::polyline(points)?;
    ///         let style = StrokeStyle::new(Length::new(2.0)?);
    ///         let shadow = Shadow::new(Length::new(4.0)?).with_offset(Point::new(0.0, 3.0)?);
    ///         p.shadow_path(&line, VectorStyle::Stroke(style), shadow, Color::from_linear(0.0, 0.0, 0.0, 0.5)?)?;
    ///         p.stroke_path(&line, style, Color::WHITE)
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("trace", Trace))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(ui.paint()?.commands().len(), 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shadow_path(
        &mut self,
        path: &crate::Path,
        style: crate::VectorStyle,
        shadow: Shadow,
        color: Color,
    ) -> Result<(), DrawError> {
        if color.alpha() == 0.0
            || matches!(style, crate::VectorStyle::Stroke(stroke) if stroke.width().get() == 0.0)
        {
            return Ok(());
        }
        let vector = crate::VectorGeometry::new(path.clone(), style);
        let vector = self.list.intern_vector(&vector);
        self.list.push(DrawCommand::draw_shadow(
            crate::ShadowCaster::vector(vector, Point::default(), 1.0),
            shadow,
            color,
            self.clip,
        ));
        Ok(())
    }
    /// Draws one inward keyboard focus outline along `shape` at the edges of
    /// `rect`, using [`ColorRole::FocusRing`](crate::ColorRole::FocusRing) at
    /// [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth).
    /// A positive width snaps to at least one physical pixel on every side.
    /// The interior keeps its original paint. A tiny shape may be entirely
    /// covered by the stroke. Call this after drawing the control.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, DrawCommand, DrawError, Element, Length, Painter, Rect,
    ///     Runtime, RuntimeError, Shape, UpdateContext, Viewport};
    /// struct Focused;
    /// impl Component for Focused {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         p.focus_ring(Rect::new(4.0, 4.0, 80.0, 24.0)?, Shape::rounded(Length::new(4.0)?))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 40.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("focused", Focused))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?;
    /// assert!(matches!(
    ///     scene.commands(),
    ///     [DrawCommand::DrawShape { .. }]
    /// ));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// A theme whose `FocusWidth` is zero draws nothing.
    ///
    /// # Errors
    /// As [`Self::draw_shape`].
    pub fn focus_ring(&mut self, rect: Rect, shape: Shape) -> Result<(), DrawError> {
        self.stroke_shape(
            rect,
            shape,
            Length::new(self.metric(crate::MetricRole::FocusWidth))?,
            self.color(crate::ColorRole::FocusRing),
        )
    }

    /// Explicitly draws an optional inner contrast stroke for custom artwork.
    /// Built-in controls use only [`Self::focus_ring`]. The stroke is inset by
    /// `FocusWidth` and omitted when that width is zero.
    ///
    /// # Errors
    /// As [`Self::draw_shape`].
    pub fn focus_contrast(&mut self, rect: Rect, shape: Shape) -> Result<(), DrawError> {
        let width = self.metric(crate::MetricRole::FocusWidth);
        if width <= 0.0 {
            return Ok(());
        }
        self.draw_shape(
            rect,
            shape,
            ShapeStyle::border(
                Length::new(Self::FOCUS_CONTRAST_WIDTH)?,
                self.color(crate::ColorRole::FocusRingContrast),
            )
            .inset(Length::new(width)?),
        )
    }
    /// Opts a custom frame into a second stroke based on its fill.
    ///
    /// Keeps a single outline when the opaque focus color contrasts at least
    /// 3:1 with the window background and 1.5:1 with the opaque solid fill.
    /// The lower threshold only checks separation at the inner edge. For a
    /// similar fill, gradient or translucent color this draws the inner band
    /// with [`Self::focus_contrast`]. Layout and hit bounds are unchanged.
    /// Use [`Self::focus_ring`] when the underlying paint is unknown.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{ColorRole, DrawError, Length, MetricRole, Paint, Painter, Rect, Shape, ShapeStyle};
    /// fn paint_frame(p: &mut Painter, rect: Rect) -> Result<(), DrawError> {
    ///     let fill = p.color(ColorRole::Surface);
    ///     let width = Length::new(p.metric(MetricRole::FocusWidth))?;
    ///     let style = ShapeStyle::fill(fill).with_border(width, p.color(ColorRole::FocusRing));
    ///     p.draw_shape(rect, Shape::RECTANGLE, style)?;
    ///     p.focus_contrast_on(rect, Shape::RECTANGLE, &Paint::Solid(fill))
    /// }
    /// ```
    ///
    /// # Errors
    /// As [`Self::focus_contrast`].
    pub fn focus_contrast_on(
        &mut self,
        rect: Rect,
        shape: Shape,
        fill: &Paint,
    ) -> Result<(), DrawError> {
        use crate::{ColorRole, OpaqueColor};
        if let Paint::Solid(color) = fill
            && let (Ok(ring), Ok(surface), Ok(background)) = (
                OpaqueColor::try_from(self.color(ColorRole::FocusRing)),
                OpaqueColor::try_from(*color),
                OpaqueColor::try_from(self.color(ColorRole::Background)),
            )
            && ring.contrast_ratio(background) >= 3.0
            && ring.contrast_ratio(surface) >= 1.5
        {
            return Ok(());
        }
        self.focus_contrast(rect, shape)
    }

    /// Logical width of the optional stroke drawn by [`Self::focus_contrast`].
    /// Built-in controls retain this space as unpainted clearance.
    pub const FOCUS_CONTRAST_WIDTH: f32 = 1.0;

    /// Paints the shared framed control silhouette used by buttons and dropdown
    /// triggers: resolves `role` at [`MetricRole::CornerRadius`](crate::MetricRole::CornerRadius),
    /// adds an [`ColorRole::Outline`](crate::ColorRole::Outline) border on
    /// disabled control frame roles, and draws a focus outline when
    /// `focused` is true, including while pressed.
    ///
    /// Use [`ControlState::button_paint_role`](crate::ControlState::button_paint_role)
    /// to pick `role` from interaction state, and
    /// [`ControlState::button_foreground`](crate::ControlState::button_foreground)
    /// for the paired text/icon color. If `role` resolves to no paint, nothing
    /// is drawn (including the focus ring). Custom components that want their
    /// painted background or border reported by inspection populate
    /// [`ComponentDetails::box_model`](crate::ComponentDetails::box_model)
    /// themselves.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, ControlState, DrawError, Element, MeasureContext, Constraints,
    ///     Painter, Rect, Runtime, RuntimeError, Size, UpdateContext, Viewport,
    /// };
    /// #[derive(Debug)]
    /// struct Pill;
    /// impl Component for Pill {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::from([80, 32]))
    ///     }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let state = ControlState::new().focused(true);
    ///         p.control_frame(Rect::from_size(p.size()), state.button_paint_role(), state.is_focused())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(120.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("pill", Pill))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert!(!ui.paint()?.commands().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// As [`Self::draw_shape`].
    pub fn control_frame(
        &mut self,
        rect: Rect,
        role: crate::PaintRole,
        focused: bool,
    ) -> Result<(), DrawError> {
        let shape = Shape::rounded(Length::new(self.metric(crate::MetricRole::CornerRadius))?);
        let Some(background) = self.resolve_paint(role, rect) else {
            return Ok(());
        };
        let width = self.metric(crate::MetricRole::BorderWidth);
        let border = (matches!(
            role,
            crate::PaintRole::ButtonFrameDisabled
                | crate::PaintRole::SelectFrameDisabled
                | crate::PaintRole::MultiSelectFrameDisabled
        ) && width > 0.0)
            .then(|| (width, self.color(crate::ColorRole::Outline)));
        let mut style = ShapeStyle::fill(background);
        if let Some((width, color)) = border {
            style = style.with_border(Length::new(width)?, color);
        } else if focused {
            style = style.with_border(
                Length::new(self.metric(crate::MetricRole::FocusWidth))?,
                self.color(crate::ColorRole::FocusRing),
            );
        }
        self.draw_shape(rect, shape, style)?;
        if focused && border.is_some() {
            self.focus_ring(rect, shape)?;
        }
        Ok(())
    }

    /// Paints the shared editable-field frame used by text, search and numeric
    /// fields: a [`ColorRole::Surface`](crate::ColorRole::Surface) fill (or
    /// [`ColorRole::SurfaceHover`](crate::ColorRole::SurfaceHover) when enabled
    /// and hovered) with a rounded outline at
    /// [`MetricRole::CornerRadius`](crate::MetricRole::CornerRadius) —
    /// [`ColorRole::Error`](crate::ColorRole::Error) when invalid, at
    /// [`MetricRole::BorderWidth`](crate::MetricRole::BorderWidth) at rest and
    /// [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth) during focus,
    /// a single focus outline when focused, and
    /// [`ColorRole::Outline`](crate::ColorRole::Outline) at
    /// [`MetricRole::BorderWidth`](crate::MetricRole::BorderWidth) at rest.
    /// Reads `enabled`, `hovered`, `focused` and `invalid` from `state`;
    /// `pressed` and `read_only` do not alter the field frame.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Constraints, ControlState, DrawError, Element, MeasureContext,
    ///     Painter, Rect, Runtime, RuntimeError, Size, UpdateContext, Viewport,
    /// };
    /// #[derive(Debug)]
    /// struct InputBox;
    /// impl Component for InputBox {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::from([120, 32]))
    ///     }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         p.field_frame(Rect::from_size(p.size()), ControlState::new().hovered(true))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(160.0, 60.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("box", InputBox))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert!(!ui.paint()?.commands().is_empty());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// As [`Self::draw_shape`].
    pub fn field_frame(&mut self, rect: Rect, state: crate::ControlState) -> Result<(), DrawError> {
        let shape = Shape::rounded(Length::new(self.metric(crate::MetricRole::CornerRadius))?);
        let fill = self.color(if state.is_hovered() && state.is_enabled() {
            crate::ColorRole::SurfaceHover
        } else {
            crate::ColorRole::Surface
        });
        let role = if state.is_invalid() {
            crate::ColorRole::Error
        } else if state.is_focused() {
            crate::ColorRole::FocusRing
        } else {
            crate::ColorRole::Outline
        };
        let width = if state.is_focused() {
            crate::MetricRole::FocusWidth
        } else {
            crate::MetricRole::BorderWidth
        };
        self.draw_shape(
            rect,
            shape,
            ShapeStyle::fill(fill).with_border(Length::new(self.metric(width))?, self.color(role)),
        )?;
        Ok(())
    }
    /// Strokes a silhouette inward, without changing layout or painting its center.
    /// Width is a validated logical length.
    ///
    /// The whole stroke lies inside `rect`. Path strokes, such as
    /// [`Self::stroke_path`], [`Self::stroke_polyline`] and
    /// [`Self::stroke_ellipse`], are centered on their outline instead, so half
    /// their width lies outside it; they take a
    /// [`StrokeStyle`](crate::StrokeStyle) for caps and joins and keep a width
    /// below one physical pixel as faint coverage rather than widening it. To
    /// keep a path stroke inside the same rectangle, stroke a path inset by
    /// half its width; the two agree in placement, not pixel for pixel.
    ///
    /// The stroke is recorded as [`Self::draw_shape`] records a border: its
    /// width is a whole number of physical pixels, at least one for a
    /// positive width, so its straight sides remain visible at fractional
    /// scales; zero width or area draws nothing. A stroke with no interior
    /// left fills the shape. Clipping preserves shape coordinates.
    ///
    /// # Errors
    /// As [`Self::draw_shape`].
    pub fn stroke_shape(
        &mut self,
        rect: Rect,
        shape: Shape,
        width: Length,
        color: Color,
    ) -> Result<(), DrawError> {
        self.draw_shape(rect, shape, ShapeStyle::border(width, color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ColorRole, Component, Constraints, DrawCommand, MeasureContext, Palette, RuntimeError,
        Size, UpdateContext, Viewport,
    };
    use crate::{FrameMapping, Inner, PreparedShape, ShapeParameters};
    use std::time::Duration;

    struct FocusRingScene;

    impl Component for FocusRingScene {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }

        fn measure(
            &self,
            _: &MeasureContext<'_>,
            available: Constraints,
        ) -> Result<Size, RuntimeError> {
            Ok(Size::new(
                available.width().unwrap_or(0.0),
                available.height().unwrap_or(0.0),
            )?)
        }

        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            painter.focus_ring(
                Rect::new(10.5, 3.0, 100.0, 30.0)?,
                Shape::rounded(Length::new(4.0)?),
            )
        }
    }

    /// The absolute frame edges of a prepared rectangle's outer boundary and
    /// of the area inside its border.
    fn bands(
        geometry: &ShapeGeometry,
        border: &Border,
        mapping: &FrameMapping,
    ) -> Result<([f32; 4], [f32; 4]), Box<dyn std::error::Error>> {
        let prepared =
            PreparedShape::new(geometry, Some(border), None, mapping)?.ok_or("nothing drawn")?;
        let ShapeParameters::Rect {
            outer,
            inner: Inner::Area(inner),
        } = prepared.parameters()
        else {
            return Err("the band has no inner area".into());
        };
        let [x, y, ..] = prepared.span();
        let absolute = |edges: [f32; 4]| {
            [
                edges[0] + x as f32,
                edges[1] + y as f32,
                edges[2] + x as f32,
                edges[3] + y as f32,
            ]
        };
        Ok((absolute(outer.edges()), absolute(inner.edges())))
    }

    #[test]
    fn invalid_fields_keep_one_error_border_that_thickens_on_focus()
    -> Result<(), Box<dyn std::error::Error>> {
        struct InvalidFields;
        impl Component for InvalidFields {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn measure(
                &self,
                _: &MeasureContext<'_>,
                _: Constraints,
            ) -> Result<Size, RuntimeError> {
                Ok(Size::new(120., 40.)?)
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                for (x, focused) in [(0., false), (60., true)] {
                    p.field_frame(
                        Rect::new(x, 0., 60., 40.)?,
                        crate::ControlState::new().invalid(true).focused(focused),
                    )?;
                }
                Ok(())
            }
        }
        let mut ui = crate::Runtime::with_fonts(crate::FontSource::none());
        ui.set_viewport(Viewport::new(120., 40., 1.)?)?;
        ui.mount_tree(crate::Element::new("fields", InvalidFields))?;
        ui.flush(Duration::ZERO)?;
        let scene = ui.paint()?;
        let borders: Vec<_> = scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawShape {
                    border: Some(b), ..
                } => Some((b.paint(), b.width().get())),
                _ => None,
            })
            .collect();
        let error = Paint::Solid(Palette::dark().color(ColorRole::Error));
        assert_eq!(borders, [(error, 1.), (error, 2.)]);
        Ok(())
    }

    #[test]
    fn focus_is_one_stroke_on_every_side_at_any_zoom() -> Result<(), Box<dyn std::error::Error>> {
        let palette = Palette::dark();
        let ring = Paint::Solid(palette.color(ColorRole::FocusRing));
        for scale in [0.23, 0.69, 0.75, 0.99, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let mut ui = crate::text::fonts::test_runtime();
            let viewport = Viewport::new(120.0, 50.0, scale)?;
            ui.set_viewport(viewport)?;
            ui.mount_tree(crate::Element::new("ring", FocusRingScene))?;
            ui.flush(Duration::ZERO)?;
            let scene = ui.paint()?;
            let extent = viewport.frame_extent();
            let mapping = FrameMapping::new(extent.width(), extent.height(), viewport)?;
            let [
                DrawCommand::DrawShape {
                    geometry: outer,
                    fill: None,
                    border: Some(outer_border),
                    ..
                },
            ] = scene.commands()
            else {
                return Err(format!("unexpected commands at scale {scale}").into());
            };
            assert_eq!(outer_border.paint(), ring, "scale {scale}");
            let (outer, inner) = bands(outer, outer_border, &mapping)?;
            for side in 0..4 {
                let width = (inner[side] - outer[side]).abs();
                assert!(
                    width >= 1.0 && width.fract() == 0.0,
                    "side {side} is {width} pixels at scale {scale}"
                );
            }
            assert_eq!(inner[0] - outer[0], outer[2] - inner[2], "scale {scale}");
            assert_eq!(inner[1] - outer[1], outer[3] - inner[3], "scale {scale}");
        }
        Ok(())
    }

    #[test]
    fn a_zero_focus_width_draws_no_ring_at_all() -> Result<(), Box<dyn std::error::Error>> {
        let mut ui = crate::text::fonts::test_runtime();
        ui.set_viewport(Viewport::new(120.0, 50.0, 1.0)?)?;
        let metrics = ui
            .theme()
            .metrics(crate::Density::Standard)?
            .with_metric(crate::MetricRole::FocusWidth, Length::ZERO)?;
        ui.theme().set_metrics(crate::Density::Standard, metrics)?;
        ui.mount_tree(crate::Element::new("ring", FocusRingScene))?;
        ui.flush(Duration::ZERO)?;
        assert!(ui.paint()?.commands().is_empty());
        Ok(())
    }

    /// A scene that paints whatever its closure draws.
    type Paints = Box<dyn Fn(&mut Painter) -> Result<(), DrawError>>;
    struct Drawn(Paints);

    impl Component for Drawn {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }

        fn measure(
            &self,
            _: &MeasureContext<'_>,
            available: Constraints,
        ) -> Result<Size, RuntimeError> {
            Ok(Size::new(
                available.width().unwrap_or(0.0),
                available.height().unwrap_or(0.0),
            )?)
        }

        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            (self.0)(painter)
        }
    }

    fn drawn(
        paint: impl Fn(&mut Painter) -> Result<(), DrawError> + 'static,
    ) -> Result<crate::DisplayList, Box<dyn std::error::Error>> {
        let mut ui = crate::text::fonts::test_runtime();
        ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
        ui.mount_tree(crate::Element::new("scene", Drawn(Box::new(paint))))?;
        ui.flush(Duration::ZERO)?;
        Ok(ui.paint()?)
    }

    fn shape_commands(scene: &crate::DisplayList) -> usize {
        scene
            .commands()
            .iter()
            .filter(|command| matches!(command, DrawCommand::DrawShape { .. }))
            .count()
    }

    #[test]
    fn draw_shape_is_one_command_without_coverage() -> Result<(), Box<dyn std::error::Error>> {
        let scene = drawn(|p| {
            let rect = Rect::new(10.0, 10.0, 100.0, 40.0)?;
            let shape = Shape::rounded(Length::new(8.0)?);
            let color = p.color(ColorRole::Primary);
            p.draw_shape(
                rect,
                shape,
                ShapeStyle::fill(color).with_border(Length::new(2.0)?, color),
            )?;
            // Nothing to draw: no area, no paint, or only a zero-width border.
            p.draw_shape(
                Rect::new(10.0, 10.0, 0.0, 40.0)?,
                shape,
                ShapeStyle::fill(color),
            )?;
            p.draw_shape(rect, shape, ShapeStyle::border(Length::new(0.0)?, color))
        })?;
        let [
            DrawCommand::DrawShape {
                geometry,
                fill,
                border,
                clip,
                ..
            },
        ] = scene.commands()
        else {
            return Err(format!("{:?}", scene.commands()).into());
        };
        assert!(matches!(geometry, ShapeGeometry::Rect { .. }));
        assert!(fill.is_some() && border.is_some_and(|border| border.width().get() == 2.0));
        // Composition gives the command its component's clip.
        assert_eq!(clip.map(Rect::values), Some([0.0, 0.0, 200.0, 100.0]));
        assert!(scene.masks().is_empty() && scene.images().is_empty());
        Ok(())
    }

    #[test]
    fn every_shape_method_records_shape_commands_only() -> Result<(), Box<dyn std::error::Error>> {
        let scene = drawn(|p: &mut Painter| -> Result<(), DrawError> {
            let color = p.color(ColorRole::Primary);
            let rect = Rect::new(10.0, 10.0, 100.0, 40.0)?;
            p.fill_shape(rect, Shape::rounded(Length::new(8.0)?), color)?;
            p.stroke_shape(
                rect,
                Shape::rounded_top(Length::new(8.0)?),
                Length::new(1.0)?,
                color,
            )?;
            p.stroke_shape(rect, Shape::RECTANGLE, Length::new(1.0)?, color)?;
            p.focus_ring(rect, Shape::cut_top_right(Length::new(6.0)?))?;
            p.stroke_arc(
                Point::new(150.0, 50.0)?,
                Length::new(20.0)?,
                0.0,
                200.0,
                Length::new(3.0)?,
                color,
            )?;
            p.fill_triangle(
                [
                    Point::new(1.0, 60.0)?,
                    Point::new(9.0, 60.0)?,
                    Point::new(5.0, 70.0)?,
                ],
                color,
            )
        })?;
        // One command per call, including focus.
        assert_eq!(scene.commands().len(), 6);
        assert_eq!(shape_commands(&scene), 6);
        assert!(scene.masks().is_empty() && scene.images().is_empty());
        // A fill without corners stays a solid rectangle, and zero strokes,
        // empty arcs and collinear triangles draw nothing.
        let plain = drawn(|p| {
            let color = p.color(ColorRole::Primary);
            let rect = Rect::new(1.0, 1.0, 5.0, 5.0)?;
            p.fill_shape(rect, Shape::RECTANGLE, color)?;
            p.fill_shape(rect, Shape::rounded(Length::new(0.0)?), color)?;
            p.stroke_shape(
                rect,
                Shape::rounded(Length::new(2.0)?),
                Length::new(0.0)?,
                color,
            )?;
            p.stroke_shape(
                Rect::new(1.0, 1.0, 0.0, 5.0)?,
                Shape::RECTANGLE,
                Length::new(1.0)?,
                color,
            )?;
            p.stroke_arc(
                Point::new(50.0, 50.0)?,
                Length::new(20.0)?,
                0.0,
                0.0,
                Length::new(3.0)?,
                color,
            )?;
            p.stroke_arc(
                Point::new(50.0, 50.0)?,
                Length::new(20.0)?,
                0.0,
                90.0,
                Length::new(0.0)?,
                color,
            )?;
            p.fill_triangle(
                [
                    Point::new(1.0, 1.0)?,
                    Point::new(2.0, 2.0)?,
                    Point::new(3.0, 3.0)?,
                ],
                color,
            )?;
            // Collinear points draw nothing even where their bounds are
            // not representable; other points with such bounds are refused.
            p.fill_triangle(
                [
                    Point::new(-f32::MAX, 0.0)?,
                    Point::new(0.0, 0.0)?,
                    Point::new(f32::MAX, 0.0)?,
                ],
                color,
            )?;
            assert!(
                p.fill_triangle(
                    [
                        Point::new(-f32::MAX, 0.0)?,
                        Point::new(0.0, 1.0)?,
                        Point::new(f32::MAX, 0.0)?,
                    ],
                    color,
                )
                .is_err()
            );
            Ok(())
        })?;
        assert!(matches!(
            plain.commands(),
            [DrawCommand::FillRect { .. }, DrawCommand::FillRect { .. }]
        ));
        Ok(())
    }

    #[test]
    fn a_shape_the_clip_removes_costs_no_command() -> Result<(), Box<dyn std::error::Error>> {
        let scene = drawn(|p| {
            let color = p.color(ColorRole::Primary);
            let round = Shape::rounded(Length::new(4.0)?);
            let arc = |p: &mut Painter, x: f32| {
                p.stroke_arc(
                    Point::new(x, 20.0)?,
                    Length::new(8.0)?,
                    0.0,
                    360.0,
                    Length::new(4.0)?,
                    color,
                )
            };
            p.with_clip(Rect::new(100.0, 0.0, 50.0, 50.0)?, |p| {
                // Outside the clip, and touching it from outside: dropped.
                p.fill_shape(Rect::new(10.0, 10.0, 40.0, 20.0)?, round, color)?;
                p.fill_shape(Rect::new(60.0, 10.0, 40.0, 20.0)?, round, color)?;
                arc(p, 60.0)?;
                // Reaching into it, and an arc whose antialiasing may: kept.
                p.fill_shape(Rect::new(61.0, 10.0, 40.0, 20.0)?, round, color)?;
                arc(p, 89.5)
            })
        })?;
        assert_eq!(shape_commands(&scene), 2);
        assert_eq!(scene.commands().len(), 2);
        Ok(())
    }

    #[test]
    fn an_oversized_top_radius_follows_the_overlap_rule() -> Result<(), Box<dyn std::error::Error>>
    {
        // On a 100×20 rectangle a top radius of 15 fits by the overlap rule;
        // it is not clamped to half the smaller side.
        let scene = drawn(|p| {
            let color = p.color(ColorRole::Primary);
            p.fill_shape(
                Rect::new(10.0, 10.0, 100.0, 20.0)?,
                Shape::rounded_top(Length::new(15.0)?),
                color,
            )
        })?;
        let [DrawCommand::DrawShape { geometry, .. }] = scene.commands() else {
            return Err("not one shape".into());
        };
        let mapping = FrameMapping::new(200, 100, scene.viewport())?;
        let prepared = PreparedShape::new(geometry, None, None, &mapping)?.ok_or("nothing")?;
        let ShapeParameters::Rect { outer, .. } = prepared.parameters() else {
            return Err("not a rectangle".into());
        };
        assert_eq!(outer.corners()[0].size(), 15.0);
        Ok(())
    }

    #[test]
    fn composition_places_and_scales_a_shape() -> Result<(), Box<dyn std::error::Error>> {
        let length = |value: f32| Length::new(value);
        let rect = ShapeGeometry::Rect {
            rect: Rect::new(2.0, 3.0, 10.0, 20.0)?,
            shape: Shape::rounded(length(4.0)?),
        };
        // A component at (100, 50) under a view scale of 2.
        let Some(ShapeGeometry::Rect {
            rect: placed,
            shape,
        }) = rect.placed((100.0, 50.0), 2.0)?
        else {
            return Err("not a rectangle".into());
        };
        assert_eq!(placed.values(), [104.0, 56.0, 20.0, 40.0]);
        assert_eq!(shape, Shape::rounded(length(8.0)?));
        let arc = ShapeGeometry::Arc(ArcGeometry::new(
            Point::new(5.0, 6.0)?,
            length(10.0)?,
            30.0,
            90.0,
            length(2.0)?,
        )?);
        let Some(ShapeGeometry::Arc(placed)) = arc.placed((100.0, 50.0), 2.0)? else {
            return Err("not an arc".into());
        };
        assert_eq!(
            (placed.center(), placed.radius(), placed.width()),
            (Point::new(110.0, 62.0)?, length(20.0)?, length(4.0)?)
        );
        assert_eq!(
            (placed.start_degrees(), placed.sweep_degrees()),
            (30.0, 90.0)
        );
        let triangle = ShapeGeometry::Triangle(
            TriangleGeometry::new([
                Point::new(0.0, 0.0)?,
                Point::new(4.0, 0.0)?,
                Point::new(0.0, 4.0)?,
            ])
            .ok_or("degenerate")?,
        );
        let Some(ShapeGeometry::Triangle(placed)) = triangle.placed((100.0, 50.0), 2.0)? else {
            return Err("not a triangle".into());
        };
        assert_eq!(placed.vertices()[1], Point::new(108.0, 50.0)?);
        // The border scales with the view too.
        let border = Border::new(length(1.5)?, Paint::Solid(Color::WHITE)).scaled(2.0)?;
        assert_eq!(border.width(), length(3.0)?);
        Ok(())
    }

    /// A 40×40 component that draws one bordered shape, in `paint` or in
    /// `paint_foreground`.
    struct Tile {
        foreground: bool,
        /// How many times the tile was painted.
        paints: std::rc::Rc<std::cell::Cell<u32>>,
    }

    impl Tile {
        fn draw(p: &mut Painter) -> Result<(), DrawError> {
            let color = p.color(ColorRole::Primary);
            p.draw_shape(
                Rect::new(2.0, 3.0, 10.0, 20.0)?,
                Shape::rounded(Length::new(4.0)?),
                ShapeStyle::fill(color).with_border(Length::new(1.5)?, color),
            )?;
            p.fill_shape(
                Rect::new(20.0, 3.0, 10.0, 20.0)?,
                Shape::rounded(Length::new(4.0)?),
                color,
            )
        }
    }

    impl Component for Tile {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }

        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(40.0, 40.0)?)
        }

        fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
            self.paints.set(self.paints.get() + 1);
            if self.foreground {
                Ok(())
            } else {
                Self::draw(painter)
            }
        }

        fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
            if self.foreground {
                Self::draw(painter)
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn foreground_drawing_records_shapes_too() -> Result<(), Box<dyn std::error::Error>> {
        let mut ui = crate::text::fonts::test_runtime();
        ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
        ui.mount_tree(crate::Element::new(
            "tile",
            Tile {
                foreground: true,
                paints: Default::default(),
            },
        ))?;
        ui.flush(Duration::ZERO)?;
        let scene = ui.paint()?;
        assert_eq!(shape_commands(&scene), 2);
        assert!(scene.masks().is_empty());
        Ok(())
    }
}
