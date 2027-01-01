//! The command recorder a component draws with.

use crate::{Color, DisplayList, Rect, Viewport};

/// Command recorder passed to [`crate::Component::paint`].
///
/// Record from retained component data. Binding reads belong in `update`, where
/// dependency tracking happens. Paint must not mutate state or perform I/O.
/// Commands remain cached until this component updates, a read theme role changes,
/// or the viewport changes.
pub struct Painter {
    pub(crate) reads: crate::runtime::PaintReads,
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
    pub(crate) look: crate::runtime::Look,
    pub(crate) size: crate::Size,
    pub(crate) clip: Option<Rect>,
    pub(crate) child_clip: Option<crate::LayerClip>,
    pub(crate) in_foreground: bool,
    /// What the commands are, recorded only for an attributed scene.
    pub(crate) origins: Option<Box<super::origins::RecordedOrigins>>,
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
    pub(super) fn time(
        &self,
        operation: crate::ProfileOperation,
    ) -> Option<crate::tooling::profiling::Span> {
        self.profiler.span(operation, None, "")
    }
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
        self.reads.paints.add(role.mask());
        self.look.paints.resolved(role).place(rect)
    }

    /// Whether this component or a descendant has focus. Reading subscribes paint
    /// to focus transfers, loss, hiding and removal; it does not make this component
    /// focusable. Useful for a panel outline containing focused controls.
    #[must_use]
    pub fn focus_within(&self) -> bool {
        self.reads.focus.set(true);
        self.focus_within
    }

    /// Resolves a logical theme measurement and tracks a paint-only dependency.
    /// Use `MeasureContext::metric` instead when a value affects layout or hit regions.
    #[must_use]
    pub fn metric(&self, role: crate::MetricRole) -> f32 {
        self.reads.metrics.add(role.mask());
        self.look.metrics.metric(role)
    }

    /// Resolves a semantic color and tracks a paint dependency for this component.
    ///
    /// Reads in both paint callbacks are collected together on successful recording.
    /// Changing a read role refreshes this component without invalidating geometry;
    /// roles no longer read are unsubscribed. Literal `Color` values remain fixed.
    /// This is the same public path used by standard controls.
    #[must_use]
    pub fn color(&self, role: crate::ColorRole) -> Color {
        self.reads.colors.add(role.mask());
        self.look.palette.color(role)
    }

    pub(crate) fn intern_paint(&mut self, paint: crate::Paint) -> crate::RecordedPaint {
        paint.record(&mut self.list)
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
        self.reads.viewport.set(true);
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
}

#[cfg(test)]
mod tests;
