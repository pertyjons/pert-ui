//! Vector path recording on [`Painter`](crate::Painter).
use crate::{DrawError, FillRule, Painter, Path, Point, Rect, StrokeStyle};

impl Painter {
    /// Fills a path with antialiased coverage in local logical coordinates.
    ///
    /// Every subpath is closed implicitly; `rule` decides which overlapping or
    /// nested regions are inside. Coverage approximates the area of each physical
    /// pixel inside the path at the effective scale, from four sub-scanlines per
    /// pixel row with exact horizontal overlap, quantized to 8 bits. Curves are
    /// flattened within 0.2 physical pixels. Overlapping parts of one path are
    /// covered once, so a translucent color never doubles up within it.
    ///
    /// Records original geometry in [`DrawCommand::DrawVector`](crate::DrawCommand::DrawVector).
    /// Adapters can consume curves directly or retain a [`crate::VectorRasterizer`]
    /// to lower them to coverage masks. The fallback implements the coverage
    /// rules above, clips before allocating pixels and caches unchanged geometry.
    /// Component recording itself does not flatten or allocate a coverage raster.
    ///
    /// # Errors
    /// A validated path cannot fail recording. Backend preparation can fail with
    /// `CoverageTooLarge` when the cropped coverage exceeds
    /// [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS) or `Path(TooLarge)`
    /// when flattening exceeds its segment budget, or [`SceneError::TooComplex`](crate::SceneError::TooComplex)
    /// when active coverage exceeds [`crate::VectorRasterizer::MAX_COVERAGE_WORK`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// struct Badge;
    /// impl Component for Badge {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let square = |x, y, side| -> Result<Vec<Point>, RuntimeError> {
    ///             Ok(vec![
    ///                 Point::new(x, y)?,
    ///                 Point::new(x + side, y)?,
    ///                 Point::new(x + side, y + side)?,
    ///                 Point::new(x, y + side)?,
    ///             ])
    ///         };
    ///         // Two nested squares; even-odd leaves the inner one as a hole.
    ///         let mut builder = PathBuilder::new();
    ///         for ring in [square(0.0, 0.0, 24.0)?, square(8.0, 8.0, 8.0)?] {
    ///             builder = builder.move_to(ring[0]);
    ///             for point in &ring[1..] {
    ///                 builder = builder.line_to(*point);
    ///             }
    ///             builder = builder.close();
    ///         }
    ///         p.fill_path(&builder.build()?, FillRule::EvenOdd, p.color(ColorRole::Primary))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(32.0, 32.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("badge", Badge))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let scene = ui.paint()?.rasterized()?;
    /// let DrawCommand::DrawMask { mask, .. } = scene.commands()[0] else {
    ///     return Err("the rasterized path is one mask".into());
    /// };
    /// let mask = scene.mask(mask).ok_or("mask")?;
    /// assert_eq!(mask.pixels()[4 * 24 + 4], 255); // filled ring
    /// assert_eq!(mask.pixels()[12 * 24 + 12], 0); // hole
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fill_path(
        &mut self,
        path: &Path,
        rule: FillRule,
        paint: impl Into<crate::Paint>,
    ) -> Result<(), DrawError> {
        self.record_vector(path, crate::VectorStyle::Fill(rule), paint.into());
        Ok(())
    }

    /// Strokes a path with a centered outline of the given style.
    ///
    /// Half the width lies on each side of the path, so the stroke extends
    /// past the path's bounds: by half the width along a segment, and further
    /// at miter joins and square caps. [`Self::stroke_shape`] strokes a
    /// rectangle with square, round or cut corners inward instead, keeping
    /// the whole stroke inside the shape; [`Self::stroke_ellipse`] strokes an
    /// ellipse centered on its outline. Open subpaths receive the
    /// style's cap at both ends; closed subpaths join at their start instead.
    /// Joins apply between consecutive segments, including between the flattened
    /// pieces of a curve, where the turn is small. Zero-length subpaths draw a
    /// dot or square for round and square caps and nothing for butt caps. A zero
    /// width draws nothing. The stroke is covered as one region, so self-overlap
    /// and joins are covered once.
    ///
    /// Coverage is evaluated per physical pixel center from the distance to
    /// the stroke's edge, as [`PreparedStroke`](crate::PreparedStroke)
    /// defines: curves are flattened to chords within 0.2 physical pixels at
    /// the displayed size, joins inside a flattened curve are round and caps
    /// and joins at a curve's end follow its tangent, the edge is antialiased
    /// over one pixel, a stroke narrower than a physical pixel is drawn one
    /// pixel wide and faded by its width, and a magnifying view keeps it
    /// sharp. Both of pert-ui's renderers draw strokes this way without a
    /// mask; [`VectorRasterizer`](crate::VectorRasterizer) and
    /// [`DisplayList::rasterized`](crate::DisplayList::rasterized) sample the
    /// same coverage into a mask on the frame's pixels for a renderer without
    /// that path.
    ///
    /// # Errors
    /// Recording cannot fail. Preparing the stroke for a frame reports the
    /// errors of [`PreparedStroke::new`](crate::PreparedStroke::new): its
    /// segment and tile budgets, the range it is evaluated in and the
    /// flattening budget. As a mask it can also fail with `CoverageTooLarge`
    /// when its span on the frame exceeds
    /// [`MaskImage::MAX_PIXELS`](crate::MaskImage::MAX_PIXELS).
    pub fn stroke_path(
        &mut self,
        path: &Path,
        style: StrokeStyle,
        paint: impl Into<crate::Paint>,
    ) -> Result<(), DrawError> {
        if style.width().get() != 0.0 {
            self.record_vector(path, crate::VectorStyle::Stroke(style), paint.into());
        }
        Ok(())
    }

    /// Strokes an open polyline through points, the usual form of a trace or graph.
    ///
    /// Equivalent to stroking [`Path::polyline`] of the same points, without
    /// retaining a path. The stroke is centered on the line, as for
    /// [`Self::stroke_path`]; [`Self::stroke_shape`] is the inward stroke of a
    /// closed shape. A polyline has only straight segments, so it is
    /// covered on the fast path described at [`Self::stroke_path`], whatever
    /// its join. An empty slice draws nothing and a single point is a
    /// zero-length subpath. At most [`Path::MAX_POINTS`] points are accepted.
    ///
    /// # Errors
    /// Returns [`SceneError::Path`](crate::SceneError::Path) with `PathError::TooLarge` above the point
    /// limit, otherwise as for [`Self::stroke_path`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// struct Trace(Vec<Point>);
    /// impl Component for Trace {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
    ///         let style = StrokeStyle::new(Length::new(1.5)?)
    ///             .with_join(LineJoin::Round);
    ///         p.stroke_polyline(&self.0, style, p.color(ColorRole::Primary))
    ///     }
    /// }
    /// let points = (0..64)
    ///     .map(|i| Point::new(i as f32 * 2.0, 16.0 + 12.0 * (i as f32 * 0.3).sin()))
    ///     .collect::<Result<Vec<_>, _>>()?;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(128.0, 32.0, 2.0)?)?;
    /// ui.mount_tree(Element::new("trace", Trace(points)))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(ui.paint()?.vectors().len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn stroke_polyline(
        &mut self,
        points: &[Point],
        style: StrokeStyle,
        paint: impl Into<crate::Paint>,
    ) -> Result<(), DrawError> {
        if points.is_empty() {
            return Ok(());
        }
        self.stroke_path(&Path::polyline(points.iter().copied())?, style, paint)
    }

    /// Fills the ellipse inscribed in a rectangle, as [`Path::ellipse`] filled
    /// with [`Self::fill_path`].
    ///
    /// # Errors
    /// As for [`Path::ellipse`] and [`Self::fill_path`].
    pub fn fill_ellipse(
        &mut self,
        rect: Rect,
        paint: impl Into<crate::Paint>,
    ) -> Result<(), DrawError> {
        self.fill_path(&Path::ellipse(rect)?, FillRule::NonZero, paint)
    }
    /// Strokes the ellipse inscribed in a rectangle, centered on its outline, as
    /// [`Path::ellipse`] stroked with [`Self::stroke_path`]. Unlike
    /// [`Self::stroke_shape`], which strokes inward, half the width lies outside
    /// the rectangle.
    ///
    /// # Errors
    /// As for [`Path::ellipse`] and [`Self::stroke_path`].
    pub fn stroke_ellipse(
        &mut self,
        rect: Rect,
        style: StrokeStyle,
        paint: impl Into<crate::Paint>,
    ) -> Result<(), DrawError> {
        self.stroke_path(&Path::ellipse(rect)?, style, paint)
    }
    fn record_vector(&mut self, path: &Path, style: crate::VectorStyle, paint: crate::Paint) {
        let _timing = self
            .profiler
            .span(crate::ProfileOperation::Geometry, None, "");
        let vector = crate::VectorGeometry::new(path.clone(), style);
        let id = self.list.intern_vector(&vector);
        let paint = self.intern_paint(paint);
        self.list.push(crate::DrawCommand::DrawVector {
            vector: id,
            origin: Point::default(),
            scale: 1.0,
            paint,
            clip: self.clip,
        });
    }
}
