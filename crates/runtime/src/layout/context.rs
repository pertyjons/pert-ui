//! What a component measures and arranges with.

use super::constraints::{Constraints, LayoutError, SizeLimits};
use crate::{Rect, Runtime, RuntimeError, Size};

/// Measures a custom container's visible children without exposing runtime internals.
///
/// Calls are UI-local, read-only and cached by child identity/constraints. Binding
/// reads belong in `Component::update`. Hidden children are absent from this list.
pub struct MeasureContext<'a> {
    pub(crate) node: &'a std::rc::Rc<crate::runtime::Node>,
    pub(crate) reads: &'a std::cell::Cell<u64>,
    pub(crate) font_reads: &'a std::cell::Cell<u64>,
    pub(crate) runtime: &'a Runtime,
    pub(crate) children: &'a [u64],
}

/// Shows the number of visible children, not their measurements.
impl std::fmt::Debug for MeasureContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasureContext")
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}
impl MeasureContext<'_> {
    /// Current logical window bounds for anchored surface sizing.
    ///
    /// Reading it makes this component's retained measurement and arrangement
    /// depend on the window extent: a resize or a scale change invalidates its
    /// layout before this value is consumed again. A component that does not
    /// read it keeps its retained layout through a resize that leaves its
    /// constraints unchanged.
    #[must_use]
    pub fn viewport(&self) -> crate::Viewport {
        self.node.viewport_layout.set(true);
        self.runtime.viewport()
    }

    /// Physical pixels per component-local logical pixel used to prepare retained
    /// raster coverage. This combines the effective window scale with accumulated
    /// ancestor [`crate::ViewTransform`] scales, using the same density as text.
    /// Magnification is capped at the greater of the window scale and 8 physical
    /// pixels per local pixel; shrinking uses the accumulated scale without that
    /// cap. Thus a denser window is never reduced by the view rasterization cap.
    ///
    /// A single view-scale change invalidates layout immediately. During a
    /// continuous zoom this value retains the prepared scale until the view
    /// settles; composition stretches existing coverage in the meantime. Panning
    /// does not change it. A promoted surface uses its native window's scale.
    /// Custom raster widgets use this value during measure/arrange and retain
    /// their resources until their physical dimensions change.
    #[must_use]
    pub fn raster_scale(&self) -> f64 {
        self.node.raster_scale()
    }

    /// Active theme density for component-specific measurements. Subscribes
    /// this layout callback even when the presets have identical metrics.
    #[must_use]
    pub fn density(&self) -> crate::Density {
        self.reads
            .set(self.reads.get() | crate::theme::metrics::DENSITY_MASK);
        self.runtime.layout_density(self.node)
    }

    /// Resolves a theme measurement and subscribes this component's current layout
    /// callback. Changes invalidate layout and paint; hidden components defer work.
    /// Limits, measure and arrange collect separate dependencies, including text
    /// size reads made by `text`. Custom widgets use the same path as built-ins.
    #[must_use]
    pub fn metric(&self, role: crate::MetricRole) -> f32 {
        self.reads.set(self.reads.get() | role.mask());
        self.runtime.metric(self.node, role)
    }

    /// Returns the font family `style` currently resolves to and subscribes
    /// this layout callback to changes of its [`FontRole`](crate::FontRole), as
    /// preparing text in that style does.
    ///
    /// Text prepared through [`Self::text`] and [`Self::paragraph`] is cached
    /// and needs no such check. Compare the identity when a component retains
    /// measurements of its own across layout passes, such as the heights of rows
    /// outside the view: two fonts can agree in every size sampled and still
    /// break lines differently. The identity covers the font family alone, so
    /// compare the style's [`metric`](crate::TextStyle::metric),
    /// [`Self::raster_scale`] and the wrapping width beside it.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::*;
    /// use std::cell::RefCell;
    /// /// Adds up many rows, and measures them again only when a measurement
    /// /// could differ.
    /// #[derive(Debug, Default)]
    /// struct Rows {
    ///     rows: Vec<String>,
    ///     measured: RefCell<Option<((FontFamilyId, f32, f64), Size)>>,
    /// }
    /// impl Component for Rows {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         let style = TextStyle::Body;
    ///         let key = (cx.font(style)?, cx.metric(style.metric()), cx.raster_scale());
    ///         if let Some((old, size)) = &*self.measured.borrow()
    ///             && *old == key
    ///         {
    ///             return Ok(*size);
    ///         }
    ///         let (mut width, mut height) = (0.0_f32, 0.0);
    ///         for row in &self.rows {
    ///             let size = cx.text(row, None, style)?.size();
    ///             width = width.max(size.width());
    ///             height += size.height();
    ///         }
    ///         let size = Size::new(width, height)?;
    ///         *self.measured.borrow_mut() = Some((key, size));
    ///         Ok(size)
    ///     }
    ///     fn paint(&self, _: &mut Painter) -> Result<(), DrawError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
    /// let rows = Rows { rows: vec!["One".into(), "Two".into()], ..Rows::default() };
    /// ui.mount_tree(Element::new("rows", rows))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Text`] with [`TextError::NoFont`](crate::TextError::NoFont)
    /// when no font is available for `style`'s role (or [`TextError::Font`](crate::TextError::Font)
    /// when initial fonts cannot be read), [`RuntimeError::Font`] with
    /// [`FontError::Discovery`](crate::FontError::Discovery) if a lazy
    /// [`FontDiscovery`](crate::FontDiscovery) session fails while resolving `style`'s
    /// role, and `BorrowConflict` when called while text is being prepared.
    pub fn font(&self, style: crate::TextStyle) -> Result<crate::FontFamilyId, RuntimeError> {
        let role = style.font_role();
        self.runtime.track_fonts(self.node);
        self.font_reads.set(self.font_reads.get() | role.mask());
        self.runtime.default_font_family_id(role)
    }

    /// Prepares shared default typography at this component's effective scale:
    /// the viewport scale times the accumulated
    /// [view scale](crate::ViewTransform) of its ancestors, so text inside a
    /// magnified view is prepared at its displayed size, subject to the cap
    /// described by [`Self::raster_scale`]. A view scale change
    /// invalidates the layout of the components under it for that reason; during
    /// a continuous zoom that happens once the scale has rested, and text is
    /// prepared at the scale it was last prepared at until then.
    ///
    /// Width is optional logical wrapping space. The UI-local service caches at
    /// most 4096 preparations and 16 MiB total for coverage and owned cache metadata,
    /// evicting oldest entries. Width changes that preserve all positioned glyphs
    /// and raster bounds reuse the same coverage. Valid preparations exceeding
    /// the cache budget remain usable without being cached.
    /// Live `TextLayout` owners retain their own shared resources beyond eviction.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Text`] with [`TextError::NoFont`](crate::TextError::NoFont)
    /// when no font is available for `format`'s role,
    /// [`TextError::Geometry`](crate::TextError::Geometry) for invalid geometry (a
    /// non-finite or negative width or a zero font size),
    /// [`TextError::Font`](crate::TextError::Font) for an unreadable font, or
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) for a result beyond a
    /// [`TextLimit`](crate::TextLimit); [`RuntimeError::TextEdit`] with
    /// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge) for text longer than
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES); and
    /// [`RuntimeError::BorrowConflict`] when text is prepared reentrantly.
    pub fn text(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        self.runtime.prepare_text(
            self.node,
            text,
            crate::text::TextRequest::new(format, self.metric(format.metric()), self.font_reads)
                .width(width),
        )
    }
    /// Shapes one LF-free paragraph, tracking font and metric dependencies.
    /// Give a wrapping width in logical pixels or `None` for one line.
    /// Coverage is generated only for the region requested during painting.
    ///
    /// # Errors
    /// Returns [`RuntimeError::TextEdit`] for invalid control characters or text
    /// longer than [`crate::TextEditError::MAX_TEXT_BYTES`]; [`RuntimeError::Text`]
    /// with [`TextError::NoFont`](crate::TextError::NoFont) when no font is
    /// available for `format`'s role,
    /// [`TextError::Geometry`](crate::TextError::Geometry) for invalid geometry (a
    /// non-finite or negative width or a zero font size),
    /// [`TextError::Font`](crate::TextError::Font) for an unreadable font, or
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) for a result beyond a
    /// [`TextLimit`](crate::TextLimit); and [`RuntimeError::BorrowConflict`] on
    /// reentrant preparation.
    pub fn paragraph(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
        direction: crate::ParagraphDirection,
    ) -> Result<crate::ParagraphLayout, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        self.runtime.prepare_paragraph(
            self.node,
            text,
            crate::text::TextRequest::new(format, self.metric(format.metric()), self.font_reads)
                .width(width),
            direction,
        )
    }
    /// Prepares plain text to fit `width` logical pixels as `overflow` asks:
    /// wrapped at the width, or kept on one line with an ellipsis replacing the
    /// grapheme clusters that do not fit. This is how `Label::overflow`
    /// truncates, and custom widgets use the same path.
    ///
    /// Typography, scale, tracking and caching are those of [`Self::text`].
    /// A truncated result is searched by shaping candidates without
    /// rasterizing them; the cut is remembered per text, font, size, scale and
    /// width, so later layout passes at the same width prepare only the shown
    /// text. When even the ellipsis alone does not fit, the result shows the
    /// ellipsis and is wider than `width`; the caller clips it. With an
    /// ellipsis mode, a first line longer than
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES) is
    /// cut first, as [`TextOverflow`](crate::TextOverflow) describes, so its
    /// length is not an error and the result is always truncated.
    ///
    /// # Errors
    /// The errors of [`Self::text`], except that with an ellipsis mode the
    /// byte limit is never one; a shown truncation wider than the raster
    /// limit (in a very wide `width`) is still
    /// [`TextLimit::RasterSide`](crate::TextLimit::RasterSide). A non-finite
    /// or negative `width` is [`RuntimeError::Text`] with
    /// [`TextError::Geometry`](crate::TextError::Geometry).
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Constraints, Element, FontData, FontSource, MeasureContext, Runtime,
    ///     RuntimeError, Size, TextOverflow, TextStyle, UpdateContext, Viewport,
    /// };
    /// use std::{cell::Cell, rc::Rc, time::Duration};
    ///
    /// struct Name(Rc<Cell<bool>>);
    /// impl Component for Name {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         let fitted = cx.fitted_text(
    ///             "A rather long track name",
    ///             60.0,
    ///             TextStyle::Body,
    ///             TextOverflow::Ellipsis,
    ///         )?;
    ///         self.0.set(fitted.is_truncated());
    ///         Ok(fitted.layout().size())
    ///     }
    /// }
    ///
    /// let fonts = FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?;
    /// let mut ui = Runtime::with_fonts(fonts);
    /// ui.set_viewport(Viewport::new(320.0, 80.0, 1.0)?)?;
    /// let truncated = Rc::new(Cell::new(false));
    /// ui.mount_tree(Element::new("name", Name(truncated.clone())))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert!(truncated.get());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fitted_text(
        &self,
        text: &str,
        width: f32,
        format: impl Into<crate::TextFormat>,
        overflow: crate::TextOverflow,
    ) -> Result<crate::FittedText, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        self.runtime.prepare_fitted_text(
            self.node,
            text,
            crate::text::TextRequest::new(format, self.metric(format.metric()), self.font_reads),
            width,
            overflow,
        )
    }
    /// Prepares one rich Unicode paragraph with shared baseline and wrapping.
    /// Tracks font/icon roles and theme sizes for this layout callback. Exact fonts
    /// are immutable; role overrides invalidate only their readers. Span colors are
    /// resolved by `TextLayout::paint`, without reshaping on palette changes.
    /// Width is optional logical wrapping space, as for [`Self::text`].
    /// Uses the same limits/cache as `text`, plus at most
    /// [`RichText::MAX_SEGMENTS`](crate::RichText::MAX_SEGMENTS) inline segments.
    ///
    /// # Errors
    /// The errors of [`Self::text`] (note that icon-only rich text and spans
    /// carrying an explicit [`FontId`](crate::FontId) or
    /// [`FontFamilyId`](crate::FontFamilyId) do not require default text
    /// roles, whereas empty rich text still checks `format`'s role), plus
    /// [`RuntimeError::Font`] with [`FontError::ForeignFont`](crate::FontError::ForeignFont)
    /// for an exact font, family or custom icon glyph of another runtime, and
    /// [`RuntimeError::Text`] with [`TextLimit::Segments`](crate::TextLimit::Segments)
    /// for more than [`RichText::MAX_SEGMENTS`](crate::RichText::MAX_SEGMENTS) inline segments.
    pub fn rich_text(
        &self,
        text: &crate::RichText,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        let size = self.metric(format.metric());
        let (icon_size, gap, sizes) = text.metrics(|role| self.metric(role));
        self.runtime.prepare_rich_text(
            self.node,
            text,
            crate::text::TextRequest::new(format, size, self.font_reads)
                .width(width)
                .inline(icon_size, gap)
                .span_sizes(&sizes),
        )
    }
    /// Stable sibling key at a visible child index; hidden children are absent.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children.
    pub fn key(&self, index: usize) -> Result<&str, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_key(serial))
    }
    /// Reads the child's preferred parent-local origin for free positioning.
    /// Flow containers may ignore this preference.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children.
    pub fn position(&self, index: usize) -> Result<crate::Point, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_position(serial))
    }
    /// Reads whether a visible child opts into the row's resolved content height.
    ///
    /// Custom horizontal containers may honor [`Component::fills_row_height`](crate::Component::fills_row_height)
    /// with the same natural-then-stretched measurement policy as `Row`.
    /// The read-only query does not measure the child or schedule work.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn fills_row_height(&self, index: usize) -> Result<bool, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_fills_row_height(serial))
    }
    /// Whether a visible child has anything to show: its
    /// [`Component::presence`](crate::Component::presence), asked with that of
    /// its own visible descendants. A custom container reads it to leave out the
    /// gap or divider beside a child whose content is hidden or missing. It must
    /// still place the child. A hidden one has no limits, measures nothing and is
    /// placed with an empty size and clip, whatever rectangle it is given.
    ///
    /// The query does not measure the child.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{MeasureContext, Presence, RuntimeError};
    ///
    /// /// The gaps a stack needs: one between each pair of children that show.
    /// fn gaps(cx: &MeasureContext<'_>, gap: f32) -> Result<f32, RuntimeError> {
    ///     let mut shown = 0_u16;
    ///     for index in 0..cx.len() {
    ///         shown += u16::from(cx.presence(index)? == Presence::Shown);
    ///     }
    ///     Ok(gap * f32::from(shown.saturating_sub(1)))
    /// }
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn presence(&self, index: usize) -> Result<crate::Presence, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_presence(serial))
    }
    /// A child's growth weight from [`Element::with_grow`](crate::Element::with_grow): its share of spare
    /// main-axis space in a container that distributes it, `0` for none. A
    /// custom container that grows children reads it here.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn grow(&self, index: usize) -> Result<u16, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_grow(serial))
    }
    /// A child's column span from [`Element::with_column_span`](crate::Element::with_column_span), one by
    /// default. A custom container that places children in shared columns
    /// reads it here; the value is the child's own metadata, so a span
    /// wider than the container's columns is the container's to handle.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn column_span(&self, index: usize) -> Result<std::num::NonZeroU16, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_column_span(serial))
    }
    /// Reads a child's hard size limits.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children, and forwards the errors of the child's
    /// [`Component::measure_limits`](crate::Component::measure_limits).
    pub fn limits(&self, index: usize) -> Result<SizeLimits, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        self.runtime.child_limits(serial)
    }
    /// Number of visible children, in presentation order.
    #[must_use]
    pub fn len(&self) -> usize {
        self.children.len()
    }
    /// Whether there are no visible children.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }
    /// Measures a child under available space, reusing one of the child's
    /// four most recent measurements at equal constraints, as
    /// [`Component::measure`](crate::Component::measure) describes.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children, and forwards the errors of the child's
    /// [`Component::measure_limits`](crate::Component::measure_limits) and [`Component::measure`](crate::Component::measure).
    pub fn measure(&self, index: usize, available: Constraints) -> Result<Size, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        self.runtime.measure_node(serial, available)
    }
}

/// Assigns custom-container children rectangles relative to its content origin.
///
/// Every visible child must be placed exactly once. Rectangles may overflow;
/// runtime clips to ancestor allocations. State writes are forbidden. A returned
/// error leaves layout pending for retry; no partial layout is presented.
pub struct ArrangeContext<'a> {
    pub(crate) measure: MeasureContext<'a>,
    pub(crate) placements: Vec<Option<Rect>>,
    pub(crate) clips: Vec<Option<Rect>>,
    /// The fixed slot a child was placed into with
    /// [`ArrangeContext::place_fixed_slot`]: its fixed axis and that axis's
    /// extent, in this component's local pixels.
    pub(crate) slots: Vec<Option<(crate::Orientation, f32)>>,
}

/// Shows the number of visible children and the rectangles placed so far.
impl std::fmt::Debug for ArrangeContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArrangeContext")
            .field("children", &self.measure.children.len())
            .field("placements", &self.placements)
            .finish_non_exhaustive()
    }
}
impl ArrangeContext<'_> {
    /// Borrows child measurement access, for algorithms shared with `measure`.
    #[must_use]
    pub fn measurement(&self) -> &MeasureContext<'_> {
        &self.measure
    }
    /// Number of visible children.
    #[must_use]
    pub fn len(&self) -> usize {
        self.measure.len()
    }
    /// Whether there are no visible children.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.measure.is_empty()
    }
    /// Measures a child, reusing one of the child's four most recent
    /// measurements at equal constraints, as [`Component::measure`](crate::Component::measure) describes.
    ///
    /// # Errors
    /// As [`MeasureContext::measure`].
    pub fn measure(&self, index: usize, available: Constraints) -> Result<Size, RuntimeError> {
        self.measure.measure(index, available)
    }
    /// Measures child `index` again under the space this component's own
    /// [`Component::measure`](crate::Component::measure) was last given, so the child's latest
    /// measurement is the one this component's measurement was computed from.
    /// That space is the constraints this component was last measured under,
    /// within its resolved size limits
    /// ([`Component::measure_limits`](crate::Component::measure_limits)), exactly
    /// as the runtime passes them to `measure`: a component with a maximum
    /// width refreshes its child at that width, not at the wider space its
    /// parent offered.
    ///
    /// It is for a component that forwards a child's measurement, whose
    /// [`Component::measure`](crate::Component::measure) returns what `cx.measure(index, space)` gives
    /// for the child under the space it was offered, and that reports
    /// [`ValidationHints::fixed_height`](crate::ValidationHints::fixed_height).
    /// Development validation checks the child against the height it was last
    /// measured at. When the runtime answers this component's own measurement
    /// from its retained results, its `measure` is not called, so the child's
    /// latest measurement can be from other constraints, such as a column's
    /// previous width: a report of content too tall for the fixed height
    /// would then stay after the content fits, or be missed. Call it in
    /// [`Component::arrange`](crate::Component::arrange), before placing the child. A fixed-height
    /// component that measures its child in `arrange` with the constraints it
    /// gives, as a table cell does, needs no call; neither does a component
    /// that does not report `fixed_height`.
    ///
    /// The measurement reuses the child's retained result for those
    /// constraints when it has one. Before this component's first measurement
    /// it measures nothing. Development builds only: release builds keep no
    /// such record, and the call checks `index` and measures nothing.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    ///
    /// /// Gives its one child exactly its own measurement and size, and asks
    /// /// that the child fit the height it is given.
    /// struct Band(Option<Element>);
    /// impl Component for Band {
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         self.0.take().into_iter().collect()
    ///     }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
    ///         cx.measure(0, space)
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         cx.refresh_forwarded(0)?;
    ///         cx.place(0, Rect::from_size(size))
    ///     }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         let mut details = ComponentDetails::default();
    ///         details.validation.fixed_height = true;
    ///         details
    ///     }
    /// }
    ///
    /// struct Fits;
    /// impl Component for Fits {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(40.0, 16.0)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("band", Band(Some(Element::new("text", Fits)))))?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for
    /// an index outside the visible children, and in development builds
    /// forwards the errors of this component's [`Component::measure_limits`](crate::Component::measure_limits)
    /// and of [`MeasureContext::measure`].
    pub fn refresh_forwarded(&self, index: usize) -> Result<(), RuntimeError> {
        if index >= self.len() {
            return Err(LayoutError::InvalidChild.into());
        }
        #[cfg(debug_assertions)]
        if let Some(constraints) = self
            .measure
            .runtime
            .forwarded_constraints(self.measure.node)?
        {
            self.measure.measure(index, constraints)?;
        }
        Ok(())
    }
    /// Places a child with an explicit parent-local clipping boundary for its entire
    /// subtree, including overflowing flow containers. Useful for independent grid
    /// cells; the boundary is intersected with inherited viewport clipping.
    ///
    /// # Errors
    /// As [`Self::place`].
    pub fn place_clipped(
        &mut self,
        index: usize,
        bounds: Rect,
        clip: Rect,
    ) -> Result<(), RuntimeError> {
        self.place(index, bounds)?;
        self.clips[index] = Some(clip);
        Ok(())
    }
    /// Places a child into a slot that is fixed along `axis`, as
    /// [`Self::place_clipped`] does, and declares that the child must fit
    /// it, as a row of a fixed-extent list must.
    ///
    /// With [`Orientation::Vertical`](crate::Orientation::Vertical) the slot's
    /// height is fixed, as in a vertical list: the child is first measured at
    /// the slot's width with an unbounded height. With
    /// [`Orientation::Horizontal`](crate::Orientation::Horizontal) its width is
    /// fixed, as in a horizontal list: the child is measured at the slot's
    /// height with an unbounded width. The measurement goes through
    /// [`Self::measure`]: one more measurement request per call, answered from
    /// the child's retained results while equal constraints remain among them
    /// (a miss can measure its descendants again). The child is still placed
    /// in `slot`, whatever it measured.
    ///
    /// Development validation then reports a child that measured more than
    /// the slot along `axis`, as
    /// [`ValidationCode::ExceedsFixedHeight`](crate::ValidationCode::ExceedsFixedHeight)
    /// or [`ValidationCode::ExceedsFixedWidth`](crate::ValidationCode::ExceedsFixedWidth).
    /// A later placement of the child with [`Self::place`] or
    /// [`Self::place_clipped`] clears the declaration; an arrangement the
    /// runtime reuses, as when the component only moves, keeps it. This
    /// operation makes its measurement request in every build, release
    /// included; only the report is development-only.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    ///
    /// /// Stacks its children in rows of 24 pixels, whatever they need.
    /// struct Rows(Vec<Element>);
    /// impl Component for Rows {
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         std::mem::take(&mut self.0)
    ///     }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         for index in 0..cx.len() {
    ///             let row = Rect::new(0.0, index as f32 * 24.0, size.width(), 24.0)?;
    ///             cx.place_fixed_slot(index, row, row, Orientation::Vertical)?;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    ///
    /// struct Fits;
    /// impl Component for Fits {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(40.0, 16.0)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("rows", Rows(vec![Fits.key("a")])))?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// As [`Self::measure`] and [`Self::place`]; the child is not placed when
    /// its measurement fails.
    pub fn place_fixed_slot(
        &mut self,
        index: usize,
        slot: Rect,
        clip: Rect,
        axis: crate::Orientation,
    ) -> Result<(), RuntimeError> {
        if index >= self.len() {
            return Err(LayoutError::InvalidChild.into());
        }
        let (constraints, extent) = match axis {
            crate::Orientation::Vertical => {
                (Constraints::new(Some(slot.width()), None)?, slot.height())
            }
            crate::Orientation::Horizontal => {
                (Constraints::new(None, Some(slot.height()))?, slot.width())
            }
        };
        self.measure(index, constraints)?;
        self.place_clipped(index, slot, clip)?;
        self.slots[index] = Some((axis, extent));
        Ok(())
    }
    /// Whether the runtime applied this component's latest child request, as
    /// [`UpdateContext::children_adopted`](crate::UpdateContext::children_adopted) reports it, so an arrangement can
    /// leave out children its latest request did not describe. Reading it
    /// neither subscribes nor schedules anything.
    pub fn children_adopted(&self) -> bool {
        self.measure.node.children_adopted()
    }
    /// Requests one more update of this component after the current layout pass.
    ///
    /// Use it for retained decisions that depend on the final allocation, such as
    /// collapsing toolbar groups into an overflow surface: record the layout-derived
    /// state in interior-mutable fields, request the update, and apply it in
    /// `Component::update` by changing `child_visible` results and requesting
    /// layout. The runtime runs another update wave and layout inside the same
    /// flush, so the presented frame already reflects the applied state. The
    /// component must converge: a flush is limited to `Runtime::MAX_FLUSH_WAVES`
    /// waves and then fails with `RuntimeError::UpdateLimit`. Nothing is scheduled
    /// once the state settles; this is not a timer.
    pub fn request_update(&self) {
        self.measure.node.invalidate(crate::Invalidation::Paint);
    }
    /// Anchors this component's tooltip help to a part of itself: `anchor`,
    /// in the component's local pixels, takes the place of the component's
    /// whole bounds when the runtime chooses the side of a child surface of
    /// [`SurfaceKind::Tooltip`](crate::SurfaceKind::Tooltip) and keeps the
    /// gap from it.
    ///
    /// It is for a component that paints several parts itself and shows help
    /// for one of them at a time, such as a row of icon buttons: without the
    /// call, help centers on the whole row. The anchor holds for this
    /// arrangement only, so a component that declares one calls this in every
    /// [`Component::arrange`](crate::Component::arrange), and invalidates layout when the part its help
    /// describes changes. It applies to every tooltip surface the component
    /// owns and to nothing else; the placement of the help child itself is
    /// still required and still ignored for position, as for any tooltip
    /// surface. The anchor is not clamped to the component: a part scrolled
    /// out of it anchors help where the part would be.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    /// use std::time::Duration;
    ///
    /// /// Two painted halves; its help, always shown here, names the right one.
    /// struct Halves(Option<Element>);
    /// impl Component for Halves {
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         self.0.take().into_iter().collect()
    ///     }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
    ///         Some(SurfaceKind::Tooltip)
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(200.0, 20.0)?)
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         let half = size.width() / 2.0;
    ///         cx.set_help_anchor(Rect::new(half, 0.0, half, size.height())?);
    ///         // Only the help's size counts; the runtime moves it to its side.
    ///         let help = cx.measure(0, Constraints::new(None, None)?)?;
    ///         cx.place(0, Rect::new(0.0, 0.0, help.width(), help.height())?)
    ///     }
    /// }
    ///
    /// struct Tip;
    /// impl Component for Tip {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(40.0, 16.0)?)
    ///     }
    /// }
    /// struct Offset;
    /// impl Component for Offset {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
    ///         cx.place(0, Rect::new(0.0, 60.0, 200.0, 20.0)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    /// let help = Element::new("help", Tip);
    /// let owner = Element::new("halves", Halves(Some(help)));
    /// let page = ui.mount_tree(Element::new("page", Offset).children([owner]))?;
    /// ui.flush(Duration::ZERO)?;
    /// let owner = ui.children(&page)?[0].clone();
    /// let help = ui.bounds(&ui.children(&owner)?[0])?.unwrap();
    /// let owner = ui.bounds(&owner)?.unwrap();
    /// // Centered above the right half, not above the whole component.
    /// let center = help.x() + help.width() / 2.0;
    /// assert_eq!(center, owner.x() + 150.0);
    /// assert!(help.y() + help.height() <= owner.y());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_help_anchor(&mut self, anchor: Rect) {
        self.measure.node.help_anchor.set(Some(anchor));
    }
    /// Places a child once.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children or a child placed before.
    pub fn place(&mut self, index: usize, rect: Rect) -> Result<(), RuntimeError> {
        let slot = self
            .placements
            .get_mut(index)
            .ok_or(LayoutError::InvalidChild)?;
        if slot.is_some() {
            return Err(LayoutError::InvalidChild.into());
        }
        *slot = Some(rect);
        Ok(())
    }
}
