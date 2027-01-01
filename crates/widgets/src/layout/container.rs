//! Opinionated layout primitives, implemented through public component callbacks.

use crate::{
    ArrangeContext, Color, Component, Constraints, DrawError, Element, LayoutError, Length,
    MeasureContext, MetricRole, PaintPart, Painter, Rect, RuntimeError, Shape, Size, Spacing,
    UpdateContext,
    shared::{
        adopt::{SameSource, adopt, adopt_source},
        chrome::{Painted, PanelShadow, ShadowColor, control_shape},
        support::{invalidation, only_child_limits, rect},
        value_source::ValueSource,
    },
};

/// A transparent single-child box with optional fill, border, padding and size limits.
///
/// Default has no child, decoration, padding or size override. Children are
/// clipped to the allocated rectangle. Child hard minimums plus padding contribute to the
/// outer minimum, even with a smaller preferred size. Explicit outer maximums
/// cap that contribution; conflicting child overflow is clipped. Hidden children
/// contribute no minimum, while padding and explicit limits remain.
/// A [`Self::border_role`] turns the box into a rounded panel: the fill and the
/// border both use the theme corner radius, and the border is painted above the
/// child at the theme border width, inside the allocation. Padding at least as
/// wide as the border keeps content clear of it.
///
/// Re-describing the container under the same key applies its background, color
/// roles, background binding, shadow, padding, preferred size, limits and
/// cursor; its child reconciles by key.
#[must_use]
#[derive(Default)]
pub struct Container {
    children: Vec<Element>,
    background: Background,
    border_role: Option<crate::ColorRole>,
    clip_shape: Option<Shape>,
    opacity: ValueSource<crate::Opacity>,
    shown_opacity: crate::Opacity,
    shadow: Option<PanelShadow>,
    /// The fill of the frame being painted, which counts as painted once its
    /// border is too.
    pending_background: std::cell::Cell<Option<crate::Paint>>,
    painted: std::cell::RefCell<Painted>,
    padding_x: Option<Spacing>,
    padding_y: Option<Spacing>,
    resolved_padding: std::cell::Cell<Option<(f32, f32)>>,
    preferred: Option<Size>,
    limits: crate::SizeLimits,
    cursor: Option<crate::CursorIcon>,
    /// Whether the container only frames its content, as a region does, and so
    /// takes no place while that shows nothing.
    frames_content: bool,
}
description_debug!(Container);

/// What fills a container. The latest builder decides.
#[derive(Default)]
enum Background {
    #[default]
    None,
    Paint(crate::Paint),
    PaintRole(crate::PaintRole),
    Role(crate::ColorRole),
    Bound {
        role: crate::ReadSignal<crate::ColorRole>,
        /// What the binding held at the last update.
        read: Option<crate::ColorRole>,
    },
}
impl Background {
    fn resolve(&self, painter: &Painter, bounds: Rect) -> Option<crate::Paint> {
        match self {
            Self::None => None,
            Self::Paint(paint) => Some(paint.clone()),
            Self::PaintRole(role) => painter.resolve_paint(*role, bounds),
            Self::Role(role) => Some(painter.color(*role).into()),
            Self::Bound { read, .. } => read.map(|role| painter.color(role).into()),
        }
    }
}
impl SameSource for Background {
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Paint(mine), Self::Paint(theirs)) => mine == theirs,
            (Self::PaintRole(mine), Self::PaintRole(theirs)) => mine == theirs,
            (Self::Role(mine), Self::Role(theirs)) => mine == theirs,
            (Self::Bound { role: mine, .. }, Self::Bound { role: theirs, .. }) => {
                mine.is_same(theirs)
            }
            _ => false,
        }
    }
}

impl Container {
    /// The silhouette of the fill, the shadow and the border.
    fn shape(&self, painter: &Painter, rounded: bool) -> Result<Shape, DrawError> {
        match self.clip_shape {
            Some(shape) => Ok(shape),
            None if rounded => control_shape(painter),
            None => Ok(Shape::RECTANGLE),
        }
    }
    /// Paints the shadow and the fill.
    pub(crate) fn paint_surface(
        &self,
        painter: &mut Painter,
        rounded: bool,
    ) -> Result<(), DrawError> {
        painter.with_part(PaintPart::Frame, |p| self.paint_frame(p, rounded))
    }
    fn paint_frame(&self, painter: &mut Painter, rounded: bool) -> Result<(), DrawError> {
        let bounds = Rect::from_size(painter.size());
        let shape = self.shape(painter, rounded)?;
        if let Some((shadow, color)) = self.shadow {
            painter.shadow_shape(bounds, shape, shadow, color.resolve(painter));
        }
        let fill = self.background.resolve(painter, bounds);
        if let Some(paint) = &fill {
            if shape != Shape::RECTANGLE {
                painter.fill_shape(bounds, shape, paint.clone())?;
            } else {
                painter.fill_rect(bounds, paint.clone());
            }
        }
        self.pending_background.set(fill);
        Ok(())
    }
    /// Paints the surface and clips the children to its silhouette.
    pub(crate) fn paint_background(
        &self,
        painter: &mut Painter,
        rounded: bool,
        has_border: bool,
    ) -> Result<(), DrawError> {
        self.paint_surface(painter, rounded)?;
        let shape = self.shape(painter, rounded)?;
        if shape != Shape::RECTANGLE {
            let mut clip = crate::LayerClip::new(Rect::from_size(painter.size()), shape);
            if has_border {
                let width = Length::new(painter.metric(MetricRole::BorderWidth))?;
                clip = clip.with_inset(width);
            }
            painter.clip_children_shape(clip);
        }
        Ok(())
    }
    /// Strokes the panel outline in `role`, or none, and records what was
    /// painted for inspection.
    pub(crate) fn paint_border(
        &self,
        painter: &mut Painter,
        role: Option<crate::ColorRole>,
    ) -> Result<(), DrawError> {
        let mut border = None;
        if let Some(role) = role {
            let width = Length::new(painter.metric(MetricRole::BorderWidth))?;
            let color = painter.color(role);
            let bounds = Rect::from_size(painter.size());
            let shape = self.shape(painter, true)?;
            painter.with_part(PaintPart::Frame, |p| {
                p.stroke_shape(bounds, shape, width, color)
            })?;
            border = (width.get() > 0.).then_some((width.get(), color));
        }
        *self.painted.borrow_mut() = Painted {
            background: self.pending_background.take(),
            foreground: None,
            border,
        };
        Ok(())
    }
    /// Wraps a child without changing its appearance or intrinsic size.
    pub fn new(child: Element) -> Self {
        Self {
            children: vec![child],
            ..Self::default()
        }
    }
    /// Wraps custom content with the theme's control padding on both axes.
    ///
    /// Uses [`MetricRole::ControlPaddingX`] on the left and right and
    /// [`MetricRole::ControlPaddingY`] above and below. Both follow live theme
    /// changes. This transparent box adds no interaction or minimum control
    /// height. Built-in buttons and fields already supply their own padding.
    /// Use [`Self::padding_x`] or [`Self::padding_y`] to override one axis.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Container, IntoElement, Label};
    /// let row = Container::control(Label::new("Recent notes").key("title"));
    /// let compact = row.padding_y(0).key("recent");
    /// ```
    pub fn control(child: Element) -> Self {
        Self::new(child)
            .padding_x(MetricRole::ControlPaddingX)
            .padding_y(MetricRole::ControlPaddingY)
    }
    /// Gives a page one live [`MetricRole::ContentMargin`] on each side.
    ///
    /// Use at the root of a form or tab body. Inside a scroll area the
    /// margin scrolls with the content. [`Self::padding`] replaces it.
    /// Use [`Self::new`] for a flush surface such as an editor or table.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Container, IntoElement, Label, Runtime, Tab, Tabs};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    ///     pert_ui::FontData::from_static(pert_ui_noto::SANS),
    ///     pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?);
    /// let page = Container::page(Label::new("Recent notes").key("title"));
    /// ui.mount_tree(Tabs::new([Tab::new("notes", "Notes", page.key("page"))]).key("tabs"))?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    pub fn page(child: Element) -> Self {
        Self::new(child).padding(MetricRole::ContentMargin)
    }
    /// Wraps `child` in the shared transient surface frame used by built-in
    /// menus, popovers and dropdowns:
    /// [`PaintRole::PopupBackground`](crate::PaintRole::PopupBackground), a
    /// [`ColorRole::PanelBorder`](crate::ColorRole::PanelBorder) outline at
    /// [`MetricRole::BorderWidth`], [`Shadow::POPUP`](crate::Shadow::POPUP)
    /// in [`ColorRole::Shadow`](crate::ColorRole::Shadow), and
    /// [`CursorIcon::Default`](crate::CursorIcon::Default) so the surface does
    /// not inherit an underlying editor's cursor. Modal dialogs use the larger
    /// [`Shadow::DIALOG`](crate::Shadow::DIALOG) shadow.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Container, Element, Label, MetricRole};
    /// let popup = Container::transient_panel(Element::new("body", Label::new("Options")))
    ///     .padding(MetricRole::ControlPaddingX);
    /// ```
    pub fn transient_panel(child: Element) -> Self {
        Self {
            children: vec![child],
            ..Self::transient_frame()
        }
    }
    /// The frame of [`Self::transient_panel`] for a component that paints it
    /// around children of its own.
    pub(crate) fn transient_frame() -> Self {
        Self::default()
            .background_paint_role(crate::PaintRole::PopupBackground)
            .border_role(crate::ColorRole::PanelBorder)
            .shadow_role(crate::Shadow::POPUP, crate::ColorRole::Shadow)
            .cursor(crate::CursorIcon::Default)
    }
    /// Wraps `child` in the shared tooltip/help frame used by built-in help
    /// surfaces:
    /// [`PaintRole::TooltipBackground`](crate::PaintRole::TooltipBackground), a
    /// [`ColorRole::TooltipBorder`](crate::ColorRole::TooltipBorder) outline,
    /// [`MetricRole::TooltipPadding`] inside and
    /// [`CursorIcon::Default`](crate::CursorIcon::Default).
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Container, Element, Label};
    /// let tip = Container::help_panel(Element::new("tip", Label::new("Shortcut: Ctrl+S")));
    /// ```
    pub fn help_panel(child: Element) -> Self {
        Self::new(child)
            .background_paint_role(crate::PaintRole::TooltipBackground)
            .border_role(crate::ColorRole::TooltipBorder)
            .padding(MetricRole::TooltipPadding)
            .cursor(crate::CursorIcon::Default)
    }
    /// Reports `icon` for pointer positions inside this container.
    ///
    /// Cursor resolution asks the deepest component under the pointer first and
    /// falls back to its presentation ancestors, so a container that covers another
    /// component's area keeps that ancestor's cursor unless it answers itself. Set
    /// this on a panel that floats above unrelated content, such as a menu over a
    /// text field, so the pointer does not keep the editor's caret shape. Built-in
    /// transient surfaces use `CursorIcon::Default` for exactly that reason.
    pub fn cursor(mut self, icon: crate::CursorIcon) -> Self {
        self.cursor = Some(icon);
        self
    }
    /// Fills the allocated rectangle with a validated linear color, replacing
    /// an earlier background, role or binding.
    pub fn background(self, color: Color) -> Self {
        self.background_paint(color)
    }
    /// Fills the allocated rectangle with a solid color or a local-coordinate gradient.
    /// Gradient geometry uses logical pixels relative to the allocation's origin.
    /// For a gradient that resizes with the box, use [`Self::background_paint_role`].
    ///
    /// Replaces an earlier background, role or role binding.
    pub fn background_paint(mut self, paint: impl Into<crate::Paint>) -> Self {
        self.background = Background::Paint(paint.into());
        self
    }
    /// Fills the allocation with the active mode's resolved surface treatment.
    /// The recipe is placed relative to this box and follows role and group changes.
    /// Uses the palette fallback for an unassigned role. Like the other background
    /// builders, replaces any previous fill or binding. Containers start transparent.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Container, Element, Label, PaintRole};
    /// let panel = Container::new(Element::new("name", Label::new("Details")))
    ///     .background_paint_role(PaintRole::PanelBackground);
    /// ```
    pub fn background_paint_role(mut self, role: crate::PaintRole) -> Self {
        self.background = Background::PaintRole(role);
        self
    }
    /// Fills with a theme role, replacing a literal background override.
    /// Changes to this role automatically repaint the container; default is transparent.
    /// Replaces an earlier background, role or role binding.
    pub fn background_role(mut self, role: crate::ColorRole) -> Self {
        self.background = Background::Role(role);
        self
    }
    /// Fills with the theme role `role` holds, following it: a new role, or a
    /// theme change to the current one, repaints the container without layout
    /// or a new description, so a list can mark its selected item by binding
    /// each item's role to the selection. Replaces an earlier background, role
    /// or role binding, as they replace this one.
    ///
    /// The binding is read when the container updates and released when it is
    /// replaced or the container unmounts. A binding from another runtime fails
    /// that update with [`RuntimeError::ForeignRuntime`].
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{ColorRole, Container, Element, Label, Runtime, Viewport};
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    /// let selected = ui.signal(false);
    /// let role = selected.map(|on| if *on { ColorRole::PrimaryContainer } else { ColorRole::Surface })?;
    /// ui.mount_tree(Element::new("strip", Container::new(Element::new("name", Label::new("Strip")))
    ///     .background_role_signal(role)))?;
    /// ui.flush(Duration::ZERO)?;
    /// selected.set(true)?; // repaints the strip; no redescription
    /// ui.flush(Duration::ZERO)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn background_role_signal(
        mut self,
        role: impl Into<crate::ReadSignal<crate::ColorRole>>,
    ) -> Self {
        self.background = Background::Bound {
            role: role.into(),
            read: None,
        };
        self
    }
    /// Outlines the allocation with a theme color at `MetricRole::BorderWidth`,
    /// rounded by `MetricRole::CornerRadius`; the background fill takes the same
    /// rounded shape. Changes to either role repaint the container. Default is
    /// no border and a square fill. `ColorRole::PanelBorder` is the resting
    /// panel outline the built-in transient surfaces use. After the first paint,
    /// inspection reports the stroke through `BoxModelInspection::border`.
    pub fn border_role(mut self, role: crate::ColorRole) -> Self {
        self.border_role = Some(role);
        self
    }
    /// Sets an explicit silhouette in logical pixels for child clipping,
    /// replacing any earlier clip shape.
    ///
    /// The container's own background, shadow, and border (when
    /// [`Self::border_role`] is set) follow `shape` so all edges share one
    /// silhouette. Bordered containers already clip children to the theme's
    /// rounded panel corners by default (inset by the border width); passing
    /// [`Shape::RECTANGLE`] explicitly opts out to rectangular clipping.
    /// Affects painting only; layout and hit bounds remain rectangular.
    ///
    /// ```
    /// use pert_ui_widgets::{ColorRole, Container, Element, Label, Length, Shape};
    ///
    /// let card = Container::new(Element::new("title", Label::new("Clipped")))
    ///     .background_role(ColorRole::SurfaceContainer)
    ///     .border_role(ColorRole::PanelBorder)
    ///     .clip_shape(Shape::rounded(Length::from(10)));
    /// # let _ = card;
    /// ```
    pub fn clip_shape(mut self, shape: Shape) -> Self {
        self.clip_shape = Some(shape);
        self
    }
    /// Sets isolated group opacity for this container (shadow, background,
    /// non-surface child, and border together), replacing any earlier
    /// [`Self::opacity`] or [`Self::opacity_signal`].
    ///
    /// Affects painting only; layout and hit bounds are unchanged.
    ///
    /// ```
    /// use pert_ui_widgets::{Container, Element, Label, Opacity};
    ///
    /// let faded = Container::new(Element::new("title", Label::new("Faded")))
    ///     .opacity(Opacity::new(0.6)?);
    /// # let _ = faded;
    /// # Ok::<(), pert_ui_runtime::OpacityError>(())
    /// ```
    pub fn opacity(mut self, opacity: crate::Opacity) -> Self {
        self.opacity = ValueSource::Fixed(opacity);
        self.shown_opacity = opacity;
        self
    }
    /// Follows a reactive [`Opacity`](crate::Opacity) signal for this
    /// container's isolated group opacity, replacing any earlier
    /// [`Self::opacity`] or [`Self::opacity_signal`].
    ///
    /// Signal writes invalidate painting and composition only, never layout or
    /// child painting.
    ///
    /// ```
    /// use pert_ui_widgets::{Container, Element, Label, Opacity, Runtime};
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui_runtime::FontSource::none());
    /// let alpha = ui.signal(Opacity::new(0.75)?);
    /// ui.mount_tree(Element::new(
    ///     "card",
    ///     Container::new(Element::new("title", Label::new("Reactive")))
    ///         .opacity_signal(alpha.read_only()),
    /// ))?;
    /// alpha.set(Opacity::new(0.4)?)?;
    /// # Ok::<(), pert_ui_runtime::RuntimeError>(())
    /// ```
    pub fn opacity_signal(mut self, opacity: impl Into<crate::ReadSignal<crate::Opacity>>) -> Self {
        self.opacity = ValueSource::Bound(opacity.into());
        self
    }
    /// Casts `shadow` instead of the one it has, if there is one.
    pub(crate) fn with_shadow(mut self, shadow: Option<PanelShadow>) -> Self {
        self.shadow = shadow.or(self.shadow);
        self
    }
    /// Draws an outer drop shadow behind this container in a literal linear
    /// `color`, replacing any earlier shadow or shadow role.
    ///
    /// Matches the container's silhouette: rounded by `MetricRole::CornerRadius`
    /// when [`Self::border_role`] is set, square otherwise. The shadow extends
    /// outside this container's bounds up to its ancestor clip, so an enclosing
    /// [`Container`] or clipping parent cuts it at its own bounds; leave room
    /// around the card or float it as a surface root when the shadow should not
    /// be clipped. There is no interior cutout: the shadow is drawn behind the
    /// box and shows through a transparent or translucent background. See
    /// [`Painter::shadow_shape`](crate::Painter::shadow_shape).
    ///
    /// ```
    /// use pert_ui_widgets::{Shadow, Color, ColorRole, Container, Element, Label, Length, Point};
    ///
    /// let shadow = Shadow::new(Length::new(12.0)?).with_offset(Point::new(0.0, 4.0)?);
    /// let card = Container::new(Element::new("body", Label::new("Elevated")))
    ///     .background_role(ColorRole::Surface)
    ///     .border_role(ColorRole::PanelBorder)
    ///     .shadow(shadow, Color::from_linear(0.0, 0.0, 0.0, 0.4)?);
    /// # let _ = card;
    /// # Ok::<(), pert_ui_runtime::DrawError>(())
    /// ```
    pub fn shadow(mut self, shadow: crate::Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, ShadowColor::Literal(color)));
        self
    }
    /// Draws an outer drop shadow behind this container using a theme
    /// [`ColorRole`](crate::ColorRole) (typically [`ColorRole::Shadow`](crate::ColorRole::Shadow)),
    /// replacing any earlier shadow or shadow role.
    ///
    /// Changes to the role or theme mode repaint the container automatically
    /// without layout or redescription. Matches the container's silhouette:
    /// rounded by `MetricRole::CornerRadius` when [`Self::border_role`] is set,
    /// square otherwise. As with [`Self::shadow`], the shadow extends up to the
    /// container's ancestor clip (so an enclosing `Container` clips it) and has
    /// no interior cutout, showing through a transparent or translucent
    /// background.
    pub fn shadow_role(mut self, shadow: crate::Shadow, role: crate::ColorRole) -> Self {
        self.shadow = Some((shadow, ShadowColor::Role(role)));
        self
    }
    /// Uses equal padding on all four sides: a fixed [`Length`] in logical
    /// pixels, written as a `u16` such as `.padding(24)` or a validated
    /// [`Length`], or a [`MetricRole`] resolved from the theme at each layout,
    /// as [`Spacing`] describes. The default is none; no margin is implicit, and
    /// `MetricRole::ContentMargin` suits an outer content boundary. Each call
    /// replaces earlier padding on both axes.
    pub fn padding(self, padding: impl Into<Spacing>) -> Self {
        let padding = padding.into();
        self.padding_x(padding).padding_y(padding)
    }
    /// Sets left and right padding, keeping the current top and bottom padding.
    /// Accepts a theme role or a fixed logical length, including zero, like
    /// [`Self::padding`]. The last setting for each axis wins.
    pub fn padding_x(mut self, padding: impl Into<Spacing>) -> Self {
        self.padding_x = Some(padding.into());
        self
    }
    /// Sets top and bottom padding, keeping the current left and right padding.
    /// Accepts a theme role or a fixed logical length, including zero, like
    /// [`Self::padding`]. The last setting for each axis wins.
    pub fn padding_y(mut self, padding: impl Into<Spacing>) -> Self {
        self.padding_y = Some(padding.into());
        self
    }
    fn insets(&self, cx: &MeasureContext<'_>) -> (f32, f32) {
        let x = self.padding_x.map_or(0.0, |padding| padding.resolve(cx));
        let y = self.padding_y.map_or(0.0, |padding| padding.resolve(cx));
        self.resolved_padding.set(Some((x, y)));
        (x, y)
    }
    /// Sets a preferred outer size. Parent allocation can differ from this preference.
    pub fn preferred_size(mut self, size: Size) -> Self {
        self.preferred = Some(size);
        self
    }
    /// Leaves the container out of its parent's layout while its content has
    /// nothing to show.
    pub(crate) fn framing_content(mut self) -> Self {
        self.frames_content = true;
        self
    }
    /// Applies already validated hard limits without a second fallible conversion.
    /// Explicit maximums cap propagated child minimums and padding; overflowing
    /// child content is clipped to this container.
    pub fn size_limits(mut self, limits: crate::SizeLimits) -> Self {
        self.limits = limits;
        self
    }
    /// Sets validated outer size limits; `None` means no upper limit.
    /// Child minimums plus padding can raise the outer minimum, up to these
    /// explicit maximums. A conflicting child minimum is clipped.
    ///
    /// # Errors
    /// [`GeometryError::InvertedBounds`](crate::GeometryError::InvertedBounds) if
    /// a minimum exceeds its corresponding maximum.
    pub fn limits(
        mut self,
        minimum: Size,
        maximum: Option<Size>,
    ) -> Result<Self, crate::GeometryError> {
        self.limits = crate::SizeLimits::new(
            minimum,
            maximum.map_or(Constraints::default(), Constraints::bounded),
        )?;
        Ok(self)
    }
}
impl Component for Container {
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        let layout = adopt(&mut self.padding_x, next.padding_x)
            | adopt(&mut self.padding_y, next.padding_y)
            | adopt(&mut self.preferred, next.preferred)
            | adopt(&mut self.limits, next.limits);
        let paint = adopt_source(&mut self.background, next.background)
            | self.opacity.adopt(next.opacity, &mut self.shown_opacity)
            | adopt(&mut self.border_role, next.border_role)
            | adopt(&mut self.clip_shape, next.clip_shape)
            | adopt(&mut self.shadow, next.shadow)
            | adopt(&mut self.cursor, next.cursor);
        invalidation(layout, paint)
    }
    fn size_limits(&self) -> crate::SizeLimits {
        self.limits
    }
    fn presence(&self, children: &[crate::Presence]) -> crate::Presence {
        if self.frames_content {
            crate::Presence::combined(children)
        } else {
            crate::Presence::Shown
        }
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<crate::SizeLimits, RuntimeError> {
        let child = only_child_limits(cx)?.minimum();
        let maximum = self.limits.maximum();
        let minimum = padded(child, self.insets(cx), self.limits.minimum(), maximum)?;
        Ok(crate::SizeLimits::new(minimum, maximum)?)
    }
    fn cursor(&self, _: crate::Point) -> Option<crate::CursorIcon> {
        self.cursor
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Background::Bound { role, read } = &mut self.background {
            *read = Some(cx.read_paint(role)?);
        }
        self.shown_opacity = self.opacity.read_paint(cx)?;
        Ok(())
    }
    fn opacity(&self) -> crate::Opacity {
        self.shown_opacity
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let (x, y) = self.insets(cx);
        let available = Constraints::new(
            available
                .width()
                .map(|v| (f64::from(v) - 2.0 * f64::from(x)).max(0.0) as f32),
            available
                .height()
                .map(|v| (f64::from(v) - 2.0 * f64::from(y)).max(0.0) as f32),
        )?
        .with_stretched_width(available.stretched_width().is_some());
        let child = if cx.is_empty() {
            Size::ZERO
        } else {
            cx.measure(0, available)?
        };
        let limits = self.measure_limits(cx)?;
        let preferred = match self.preferred {
            Some(preferred) => preferred,
            None => padded(child, (x, y), Size::ZERO, limits.maximum())?,
        };
        Ok(limits.constrain(preferred))
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if cx.len() > 1 {
            return Err(LayoutError::InvalidChild.into());
        }
        if !cx.is_empty() {
            let (x, y) = self.insets(cx.measurement());
            let px = x.min(size.width() / 2.0);
            let py = y.min(size.height() / 2.0);
            let available = Size::new(
                (size.width() - 2.0 * px).max(0.0),
                (size.height() - 2.0 * py).max(0.0),
            )?;
            cx.place(0, rect(px, py, available.width(), available.height())?)?;
        }
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let bordered = self.border_role.is_some();
        self.paint_background(painter, bordered, bordered)
    }
    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        self.paint_border(painter, self.border_role)
    }
    fn inspect(&self) -> crate::ComponentDetails {
        let mut details = crate::ComponentDetails::default();
        Painted::report(Some(&self.painted.borrow()), &mut details.box_model);
        details.box_model.padding = self.resolved_padding.get().map(|(x, y)| [y, x, y, x]);
        details
    }
}

/// A child's size with `padding` on both sides of each axis, at least `minimum`
/// and at most `maximum`.
fn padded(
    child: Size,
    padding: (f32, f32),
    minimum: Size,
    maximum: Constraints,
) -> Result<Size, crate::GeometryError> {
    let axis = |child: f32, padding: f32, minimum: f32, maximum: Option<f32>| {
        (f64::from(child) + 2.0 * f64::from(padding))
            .max(f64::from(minimum))
            .min(maximum.map_or(f64::INFINITY, f64::from)) as f32
    };
    Size::new(
        axis(child.width(), padding.0, minimum.width(), maximum.width()),
        axis(
            child.height(),
            padding.1,
            minimum.height(),
            maximum.height(),
        ),
    )
}
