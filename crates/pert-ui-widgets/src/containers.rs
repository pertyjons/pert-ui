//! Opinionated layout primitives, implemented through public component callbacks.
use crate::support::rect;
use crate::{
    ArrangeContext, Color, Component, Constraints, DrawError, Element, LayoutError, Length,
    MeasureContext, Painter, Rect, RuntimeError, Shape, Size, UpdateContext,
};

use crate::{MetricRole, Spacing};
use std::num::NonZeroU16;

/// A shadow's color as a builder holds it: fixed, or following a theme role.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShadowColor {
    Literal(Color),
    Role(crate::ColorRole),
}
impl ShadowColor {
    /// The color now, reading a role as a paint dependency.
    pub(crate) fn resolve(self, painter: &crate::Painter) -> Color {
        match self {
            Self::Literal(color) => color,
            Self::Role(role) => painter.color(role),
        }
    }
}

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
    background: Option<crate::Paint>,
    paint_role: Option<crate::PaintRole>,
    background_role: Option<crate::ColorRole>,
    background_binding: Option<crate::ReadSignal<crate::ColorRole>>,
    /// The role the binding held at the last update.
    bound_role: Option<crate::ColorRole>,
    border_role: Option<crate::ColorRole>,
    clip_shape: Option<Shape>,
    opacity: crate::Opacity,
    opacity_binding: Option<crate::ReadSignal<crate::Opacity>>,
    bound_opacity: crate::Opacity,
    shadow: Option<(crate::Shadow, ShadowColor)>,
    pending_background: std::cell::Cell<Option<crate::Paint>>,
    painted_background: std::cell::RefCell<Option<crate::Paint>>,
    painted_border: std::cell::Cell<Option<(f32, Color)>>,
    padding_x: Option<Spacing>,
    padding_y: Option<Spacing>,
    resolved_padding: std::cell::Cell<Option<(f32, f32)>>,
    preferred: Option<Size>,
    limits: crate::SizeLimits,
    cursor: Option<crate::CursorIcon>,
}
description_debug!(Container);
impl Container {
    pub(crate) fn paint_background(
        &self,
        painter: &mut Painter,
        rounded: bool,
        has_border: bool,
    ) -> Result<(), DrawError> {
        let bounds = Rect::from_size(painter.size());
        let shape = match self.clip_shape {
            Some(clip_shape) => clip_shape,
            None if rounded => panel_shape(painter)?,
            None => Shape::RECTANGLE,
        };
        if let Some((shadow, color)) = self.shadow {
            painter.shadow_shape(bounds, shape, shadow, color.resolve(painter));
        }
        let fill = if let Some(role) = self.paint_role {
            painter.resolve_paint(role, bounds)
        } else {
            self.background.clone().or_else(|| {
                self.background_role
                    .or(self.bound_role)
                    .map(|role| painter.color(role).into())
            })
        };
        if let Some(paint) = &fill {
            if shape != Shape::RECTANGLE {
                painter.fill_shape(bounds, shape, paint.clone())?;
            } else {
                painter.fill_rect(bounds, paint.clone());
            }
        }
        if shape != Shape::RECTANGLE {
            let mut clip = crate::LayerClip::new(bounds, shape);
            if has_border {
                let width = Length::new(painter.metric(MetricRole::BorderWidth))?;
                clip = clip.with_inset(width);
            }
            painter.clip_children_shape(clip);
        }
        self.pending_background.set(fill);
        Ok(())
    }
    /// Strokes the panel outline in `role`, or none, and records what was
    /// painted for inspection.
    pub(crate) fn paint_border(
        &self,
        painter: &mut Painter,
        role: Option<crate::ColorRole>,
    ) -> Result<(), DrawError> {
        let mut painted = None;
        if let Some(role) = role {
            let width = Length::new(painter.metric(MetricRole::BorderWidth))?;
            let color = painter.color(role);
            let bounds = Rect::from_size(painter.size());
            let shape = match self.clip_shape {
                Some(clip_shape) => clip_shape,
                None => panel_shape(painter)?,
            };
            painter.stroke_shape(bounds, shape, width, color)?;
            painted = (width.get() > 0.).then_some((width.get(), color));
        }
        self.painted_border.set(painted);
        *self.painted_background.borrow_mut() = self.pending_background.take();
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
        Self::new(child)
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
        self.background = Some(paint.into());
        self.paint_role = None;
        self.background_role = None;
        self.background_binding = None;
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
        self.background = None;
        self.background_binding = None;
        self.background_role = None;
        self.paint_role = Some(role);
        self
    }
    /// Fills with a theme role, replacing a literal background override.
    /// Changes to this role automatically repaint the container; default is transparent.
    /// Replaces an earlier background, role or role binding.
    pub fn background_role(mut self, role: crate::ColorRole) -> Self {
        self.paint_role = None;
        self.background_role = Some(role);
        self.background = None;
        self.background_binding = None;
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
        self.paint_role = None;
        self.background_binding = Some(role.into());
        self.background = None;
        self.background_role = None;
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
        self.opacity = opacity;
        self.opacity_binding = None;
        self.bound_opacity = opacity;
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
        self.opacity = crate::Opacity::OPAQUE;
        self.opacity_binding = Some(opacity.into());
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
        let layout = self.padding_x != next.padding_x
            || self.padding_y != next.padding_y
            || self.preferred != next.preferred
            || self.limits != next.limits;
        let rebound =
            !crate::support::same_optional(&self.background_binding, &next.background_binding);
        let opacity_rebound =
            !crate::support::same_optional(&self.opacity_binding, &next.opacity_binding);
        let paint = self.background != next.background
            || self.paint_role != next.paint_role
            || self.background_role != next.background_role
            || rebound
            || self.border_role != next.border_role
            || self.clip_shape != next.clip_shape
            || self.opacity != next.opacity
            || opacity_rebound
            || self.shadow != next.shadow
            || self.cursor != next.cursor;
        self.paint_role = next.paint_role;
        self.background = next.background;
        self.background_role = next.background_role;
        if rebound {
            self.background_binding = next.background_binding;
            self.bound_role = None;
        }
        self.border_role = next.border_role;
        self.clip_shape = next.clip_shape;
        self.opacity = next.opacity;
        if opacity_rebound {
            self.opacity_binding = next.opacity_binding;
            self.bound_opacity = next.opacity;
        } else if self.opacity_binding.is_none() {
            self.bound_opacity = next.opacity;
        }
        self.shadow = next.shadow;
        self.padding_x = next.padding_x;
        self.padding_y = next.padding_y;
        self.preferred = next.preferred;
        self.limits = next.limits;
        self.cursor = next.cursor;
        if layout {
            Some(crate::Invalidation::Layout)
        } else if paint {
            Some(crate::Invalidation::Paint)
        } else {
            None
        }
    }
    fn size_limits(&self) -> crate::SizeLimits {
        self.limits
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<crate::SizeLimits, RuntimeError> {
        let child = if cx.is_empty() {
            Size::ZERO
        } else {
            cx.limits(0)?.minimum()
        };
        let (x, y) = self.insets(cx);
        let own = self.limits.minimum();
        let maximum = self.limits.maximum();
        let axis = |child: f32, own: f32, maximum: Option<f32>, padding: f32| {
            (f64::from(child) + 2.0 * f64::from(padding))
                .max(f64::from(own))
                .min(maximum.map_or(f64::INFINITY, f64::from)) as f32
        };
        let minimum = Size::new(
            axis(child.width(), own.width(), maximum.width(), x),
            axis(child.height(), own.height(), maximum.height(), y),
        )?;
        Ok(crate::SizeLimits::new(minimum, maximum)?)
    }
    fn cursor(&self, _: crate::Point) -> Option<crate::CursorIcon> {
        self.cursor
    }
    fn keyboard_event(
        &mut self,
        _: &mut crate::EventContext,
        _: crate::KeyEvent,
        _: &crate::KeyboardState,
    ) -> Result<crate::InputOutcome, RuntimeError> {
        Ok(crate::InputOutcome::Ignored)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.bound_role = match &self.background_binding {
            Some(binding) => Some(cx.read_paint(binding)?),
            None => None,
        };
        self.bound_opacity = match &self.opacity_binding {
            Some(binding) => cx.read_paint(binding)?,
            None => self.opacity,
        };
        Ok(())
    }
    fn opacity(&self) -> crate::Opacity {
        if self.opacity_binding.is_some() {
            self.bound_opacity
        } else {
            self.opacity
        }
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
        )?;
        let child = if cx.is_empty() {
            Size::ZERO
        } else {
            cx.measure(0, available)?
        };
        let limits = self.measure_limits(cx)?;
        let preferred = if let Some(preferred) = self.preferred {
            preferred
        } else {
            let maximum = limits.maximum();
            let axis = |child: f32, maximum: Option<f32>, padding: f32| {
                (f64::from(child) + 2.0 * f64::from(padding))
                    .min(maximum.map_or(f64::INFINITY, f64::from)) as f32
            };
            Size::new(
                axis(child.width(), maximum.width(), x),
                axis(child.height(), maximum.height(), y),
            )?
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
        details.box_model.padding = self.resolved_padding.get().map(|(x, y)| [y, x, y, x]);
        details.box_model.background = self.painted_background.borrow().as_ref().map(Into::into);
        details.box_model.border =
            self.painted_border
                .get()
                .map(|(width, color)| crate::BorderInspection {
                    width,
                    paint: color.into(),
                });
        details
    }
}

/// The rounded panel outline shared by bordered containers.
fn panel_shape(painter: &Painter) -> Result<Shape, DrawError> {
    Ok(Shape::rounded(Length::new(
        painter.metric(MetricRole::CornerRadius),
    )?))
}

#[derive(Clone, Copy)]
enum Flow {
    Row,
    Column,
    Wrap,
}

/// Where a [`Row`] or [`Column`] puts its children along its main axis when
/// they leave space over: space that no child with an
/// [`Element::with_grow`] weight takes. Without space over, every choice
/// places like `Start`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Justify {
    /// Children start at the leading edge, left or top; the default.
    #[default]
    Start,
    /// Children are centered as a group.
    Center,
    /// Children end at the trailing edge, right or bottom.
    End,
    /// The first child starts at the leading edge, the last ends at the
    /// trailing edge, and the space over is shared between the gaps. A single
    /// child starts at the leading edge.
    SpaceBetween,
}

/// Cross-axis placement for flows and vertical placement within [`Grid`] rows.
///
/// A column aligns children within its width. A row aligns them within the
/// height of its tallest child, except that `Stretch` fills the height the row
/// is given: in a column that grows the row, or under a bounded allocation,
/// every child reaches it. `Stretch` gives each child that whole extent, up to
/// the child's own maximum size and never below its minimum.
///
/// A row's own measured height stays that of its tallest child, so stretching
/// fills space a parent allocates without asking for more; a row whose parent
/// gives it only its natural height, as a column that does not grow it does,
/// stretches its children to the tallest of them. Scroll content is given at
/// least the visible height, so a row in a [`ScrollArea`](crate::ScrollArea) fills that.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Align {
    /// At the leading edge: left in a column, top in a row. A column's default.
    Start,
    /// Centered within the row, the default for rows and grids.
    Center,
    /// At the trailing edge: right in a column, bottom in a row.
    End,
    /// Across the whole extent: a column's width, or the height a row is
    /// allocated.
    Stretch,
}

/// The main-axis and cross-axis choices of a row or column.
#[derive(Clone, Copy, PartialEq)]
struct FlowStyle {
    gap: f32,
    justify: Justify,
    align: Align,
}
fn flow_limits(
    cx: &MeasureContext<'_>,
    flow: Flow,
    gap: f32,
) -> Result<crate::SizeLimits, RuntimeError> {
    let mut width = 0.0f32;
    let mut height = 0.0f32;
    for index in 0..cx.len() {
        let min = cx.limits(index)?.minimum();
        width = if matches!(flow, Flow::Row) {
            width + min.width()
        } else {
            width.max(min.width())
        };
        height = if matches!(flow, Flow::Column) {
            height + min.height()
        } else {
            height.max(min.height())
        };
    }
    let gaps = gap * cx.len().saturating_sub(1) as f32;
    if matches!(flow, Flow::Row) {
        width += gaps;
    }
    if matches!(flow, Flow::Column) {
        height += gaps;
    }
    Ok(crate::SizeLimits::at_least(Size::new(width, height)?))
}
fn flow_rects(
    cx: &MeasureContext<'_>,
    available: Constraints,
    flow: Flow,
    style: FlowStyle,
) -> Result<(Size, Vec<Rect>), RuntimeError> {
    let gap = style.gap;
    // A row's children: each one's final allocated width and height, and the
    // shortfall it took from its grown children, if one applied.
    let mut row_sizes = Vec::new();
    let mut row_shortfall = None;
    if matches!(flow, Flow::Row) {
        (row_sizes, row_shortfall) = row_sizes_of(cx, available, gap)?;
    }
    let mut out = Vec::with_capacity(cx.len());
    let mut row_start = 0;
    let (mut x, mut y, mut row_height, mut width, mut height) = (0.0, 0.0, 0.0f32, 0.0f32, 0.0f32);
    for index in 0..cx.len() {
        let child_available = match flow {
            Flow::Row => Constraints::new(None, available.height())?,
            Flow::Column => Constraints::new(available.width(), None)?,
            Flow::Wrap => available,
        };
        let size = if let Some(size) = row_sizes.get(index) {
            *size
        } else {
            cx.measure(index, child_available)?
        };
        if matches!(flow, Flow::Wrap)
            && x > 0.0
            && available
                .width()
                .is_some_and(|limit| x + size.width() > limit)
        {
            center_line(&mut out[row_start..], row_height)?;
            row_start = out.len();
            y += row_height + gap;
            x = 0.0;
            row_height = 0.0;
        }
        let minimum = cx.limits(index)?.minimum();
        let allocation_width = if matches!(flow, Flow::Column) {
            available.width().map_or(size.width(), |width| {
                size.width().min(width).max(minimum.width())
            })
        } else {
            size.width()
        };
        out.push(rect(x, y, allocation_width, size.height())?);
        width = width.max(x + size.width());
        height = height.max(y + size.height());
        row_height = row_height.max(size.height());
        match flow {
            Flow::Column => y += size.height() + gap,
            _ => x += size.width() + gap,
        }
    }
    if matches!(flow, Flow::Wrap) {
        center_line(&mut out[row_start..], row_height)?;
    }
    let natural = Size::new(width, height)?;
    if matches!(flow, Flow::Wrap) {
        return Ok((natural, out));
    }
    let shortfall = match flow {
        Flow::Column => match available.height() {
            Some(limit) => {
                let heights: Vec<f32> = out.iter().map(|bounds| bounds.height()).collect();
                take_shortfall(cx, &heights, gap, limit, Axis::Vertical)?
            }
            None => None,
        },
        _ => row_shortfall,
    };
    let size = flex(cx, available, flow, style, natural, shortfall, &mut out)?;
    Ok((size, out))
}

/// The axis a shortfall is taken along: a row's width or a column's height.
#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

/// One grown child that can give up main-axis length to a shortfall.
struct Shrinkable {
    index: usize,
    length: f64,
    weight: f64,
    minimum: f64,
}

/// What a bounded row or column whose natural lengths overflow took from its
/// grown children.
struct Shortfall {
    /// Each child's final main-axis length where it gave some up.
    lengths: Vec<Option<f32>>,
    /// Whether the whole deficit was taken, so the container is exactly its
    /// limit. A row clears it when a fill child's width changed at its fill
    /// height, since its final allocations then no longer sum to the limit.
    absorbed: bool,
}

/// Takes `deficit` from the grown children by weight, none below its
/// minimum, sharing what a minimum stops again among the others. The
/// arithmetic is in f64 and yields final lengths: a natural length of hundreds
/// of millions of pixels less nearly as much would otherwise lose the few
/// hundred that remain to f32 cancellation.
fn shortfall(mut deficit: f64, count: usize, mut shrinking: Vec<Shrinkable>) -> Shortfall {
    let mut taken = vec![0.0f64; count];
    let mut lengths = vec![0.0f64; count];
    for child in &shrinking {
        lengths[child.index] = child.length;
    }
    let mut absorbed = false;
    while !shrinking.is_empty() {
        let total: f64 = shrinking.iter().map(|child| child.weight).sum();
        // How much each may still give before its minimum.
        let rooms: Vec<f64> = shrinking
            .iter()
            .map(|child| (child.length - taken[child.index] - child.minimum).max(0.0))
            .collect();
        let share = |weight: f64| deficit * (weight / total);
        let capped: Vec<usize> = (0..shrinking.len())
            .filter(|&position| share(shrinking[position].weight) >= rooms[position])
            .collect();
        if capped.is_empty() {
            for child in &shrinking {
                taken[child.index] += share(child.weight);
            }
            absorbed = true;
            break;
        }
        for position in capped.into_iter().rev() {
            let child = shrinking.remove(position);
            taken[child.index] += rooms[position];
            deficit -= rooms[position];
        }
        if deficit <= 0.0 {
            absorbed = true;
            break;
        }
    }
    Shortfall {
        lengths: taken
            .into_iter()
            .zip(lengths)
            .map(|(taken, length)| (taken > 0.0).then_some((length - taken) as f32))
            .collect(),
        absorbed,
    }
}

/// The shortfall of a bounded row or column whose children's natural
/// main-axis `lengths` and gaps exceed `limit`, taken from its grown children;
/// `None` when they fit or no child grows.
fn take_shortfall(
    cx: &MeasureContext<'_>,
    lengths: &[f32],
    gap: f32,
    limit: f32,
    axis: Axis,
) -> Result<Option<Shortfall>, RuntimeError> {
    let count = lengths.len();
    let mut shrinking = Vec::new();
    for (index, length) in lengths.iter().enumerate() {
        let weight = cx.grow(index)?;
        if weight > 0 {
            let minimum = cx.limits(index)?.minimum();
            let minimum = match axis {
                Axis::Horizontal => minimum.width(),
                Axis::Vertical => minimum.height(),
            };
            shrinking.push(Shrinkable {
                index,
                length: f64::from(*length),
                weight: f64::from(weight),
                minimum: f64::from(minimum),
            });
        }
    }
    if shrinking.is_empty() {
        return Ok(None);
    }
    let used = lengths.iter().map(|length| f64::from(*length)).sum::<f64>()
        + f64::from(gap) * count.saturating_sub(1) as f64;
    let deficit = used - f64::from(limit);
    Ok((deficit > 0.0).then(|| shortfall(deficit, count, shrinking)))
}

/// Measures a row's children and returns each one's final allocated width and
/// height, with the shortfall the row took when its natural widths overflow
/// a bounded width.
///
/// Ordinary children are measured at the offered height and fill children
/// without one; whether the row shrinks, and by how much, is decided once from
/// those natural widths. Each ordinary child that gave up width is measured
/// again at its final width, which gives its height. Fill children are then
/// measured at the tallest resolved height, capped by the offered height: at
/// their final width when they gave some up, and otherwise unbounded, keeping
/// the width they report there.
fn row_sizes_of(
    cx: &MeasureContext<'_>,
    available: Constraints,
    gap: f32,
) -> Result<(Vec<Size>, Option<Shortfall>), RuntimeError> {
    let mut sizes = Vec::with_capacity(cx.len());
    let mut fills = Vec::with_capacity(cx.len());
    for index in 0..cx.len() {
        let fill = cx.fills_row_height(index)?;
        let offered = Constraints::new(None, if fill { None } else { available.height() })?;
        sizes.push(cx.measure(index, offered)?);
        fills.push(fill);
    }
    let mut shortfall = match available.width() {
        Some(limit) => {
            let widths: Vec<f32> = sizes.iter().map(|size| size.width()).collect();
            take_shortfall(cx, &widths, gap, limit, Axis::Horizontal)?
        }
        None => None,
    };
    // A child shrank only when its final width, as the row allocates it, is
    // smaller than its natural width: a share that rounds away leaves it
    // unshrunk, so it is neither measured again nor held at that width.
    if let Some(shortfall) = shortfall.as_mut() {
        for (length, size) in shortfall.lengths.iter_mut().zip(&sizes) {
            if length.is_some_and(|width| width >= size.width()) {
                *length = None;
            }
        }
    }
    let finals = |index: usize| {
        shortfall
            .as_ref()
            .and_then(|shortfall| shortfall.lengths[index])
    };
    for (index, size) in sizes.iter_mut().enumerate() {
        if !fills[index]
            && let Some(width) = finals(index)
        {
            let measured = cx.measure(index, Constraints::new(Some(width), available.height())?)?;
            *size = Size::new(width, measured.height())?;
        }
    }
    // The fill offer: the tallest provisional height, capped by the offer.
    let tallest = sizes
        .iter()
        .fold(0.0f32, |tallest, size| tallest.max(size.height()));
    let height = available
        .height()
        .map_or(tallest, |limit| tallest.min(limit));
    let mut kept = true;
    for (index, size) in sizes.iter_mut().enumerate() {
        if fills[index] {
            let width = finals(index);
            let measured = cx.measure(index, Constraints::new(width, Some(height))?)?;
            *size = match width {
                Some(width) => Size::new(width, measured.height())?,
                None => {
                    kept &= measured.width() == size.width();
                    measured
                }
            };
        }
    }
    if let Some(shortfall) = shortfall.as_mut() {
        shortfall.absorbed &= kept;
    }
    Ok((sizes, shortfall))
}

/// Grows, justifies and aligns the naturally placed children of a row or
/// column, returning the container's size. `shortfall` is what the container
/// took from its grown children when their natural lengths overflow its
/// bounded main axis; a row's `out` already holds its final widths.
fn flex(
    cx: &MeasureContext<'_>,
    available: Constraints,
    flow: Flow,
    style: FlowStyle,
    natural: Size,
    shortfall: Option<Shortfall>,
    out: &mut [Rect],
) -> Result<Size, RuntimeError> {
    let column = matches!(flow, Flow::Column);
    let count = out.len();
    let main = |bounds: &Rect| {
        if column {
            bounds.height()
        } else {
            bounds.width()
        }
    };
    let lengths: Vec<f32> = out.iter().map(main).collect();
    let gaps = style.gap * count.saturating_sub(1) as f32;
    let used = lengths.iter().sum::<f32>() + gaps;
    let limit = if column {
        available.height()
    } else {
        available.width()
    };
    let mut spare = limit.map_or(0.0, |limit| (limit - used).max(0.0));
    // A row that shrank grows no child back. Its spare space, which
    // `Justify` places, is what its final widths leave: none when the whole
    // deficit was taken, and otherwise only what a fill child gave up at its
    // fill height. Both that space and the row's reported width come from
    // the total of its final allocations in f64, as a column's final lengths
    // do, so f32 cancellation on huge widths cannot move them.
    let row_shrank = !column && shortfall.is_some();
    let row_total = row_shrank.then(|| {
        lengths.iter().map(|length| f64::from(*length)).sum::<f64>()
            + f64::from(style.gap) * count.saturating_sub(1) as f64
    });
    if let Some(total) = row_total {
        spare = if shortfall
            .as_ref()
            .is_some_and(|shortfall| shortfall.absorbed)
        {
            0.0
        } else {
            limit.map_or(0.0, |limit| (f64::from(limit) - total).max(0.0) as f32)
        };
    }
    let mut extra = vec![0.0f32; count];
    let mut growing = Vec::new();
    for index in 0..count {
        let weight = cx.grow(index)?;
        if weight > 0 {
            let maximum = cx.limits(index)?.maximum();
            let maximum = if column {
                maximum.height()
            } else {
                maximum.width()
            };
            growing.push((index, f32::from(weight), maximum));
        }
    }
    let grows = !growing.is_empty();
    if row_shrank {
        growing.clear();
    }
    // Share the spare space by weight; a child that reaches its maximum takes
    // only its room, and the rest is shared again among the others.
    while spare > 0.0 && !growing.is_empty() {
        let total: f32 = growing.iter().map(|(_, weight, _)| weight).sum();
        // How much more each growing child may take before its maximum.
        let rooms: Vec<f32> = growing
            .iter()
            .map(|(index, _, maximum)| {
                maximum.map_or(f32::INFINITY, |maximum| {
                    (maximum - lengths[*index] - extra[*index]).max(0.0)
                })
            })
            .collect();
        // The weight's fraction first, so a large spare space cannot overflow.
        let share = |weight: f32| spare * (weight / total);
        let capped: Vec<usize> = (0..growing.len())
            .filter(|&position| share(growing[position].1) >= rooms[position])
            .collect();
        if capped.is_empty() {
            for (index, weight, _) in &growing {
                extra[*index] += share(*weight);
            }
            spare = 0.0;
            break;
        }
        for position in capped.into_iter().rev() {
            let (index, _, _) = growing.remove(position);
            extra[index] += rooms[position];
            spare -= rooms[position];
        }
        spare = spare.max(0.0);
    }
    // A bounded row or column whose natural lengths overflow took the deficit
    // from its grown children by weight, none below its minimum, so a grown
    // child fills the rest instead of keeping its whole natural length (which
    // for a collection is its whole content). A row measured each child it
    // shrank again at its final width, so a child that wraps has the height
    // of its new lines; a column's shrunk children keep the widths they were
    // measured at.
    let (shrunk, absorbed) = match shortfall {
        Some(shortfall) => (shortfall.lengths, shortfall.absorbed),
        None => (vec![None; count], false),
    };
    let (start, spacing) = match style.justify {
        Justify::Start => (0.0, style.gap),
        Justify::Center => (spare / 2.0, style.gap),
        Justify::End => (spare, style.gap),
        Justify::SpaceBetween if count > 1 => (0.0, style.gap + spare / (count - 1) as f32),
        Justify::SpaceBetween => (0.0, style.gap),
    };
    // A column aligns within its width. A row aligns within its tallest child,
    // except that stretching fills the height the row is given: its
    // allocation when arranged, or a bounded offer while it is measured,
    // which only places children and never changes the row's own size.
    let cross_extent = match (column, style.align) {
        (true, _) => available.width().unwrap_or(natural.width()),
        (false, Align::Stretch) => available.height().unwrap_or(natural.height()),
        (false, _) => natural.height(),
    };
    let mut position = start;
    for (index, bounds) in out.iter_mut().enumerate() {
        let length = shrunk[index].unwrap_or(lengths[index] + extra[index]);
        let [_, _, width, height] = bounds.values();
        let cross = if column { width } else { height };
        let maximum = cx.limits(index)?.maximum();
        let maximum = if column {
            maximum.width()
        } else {
            maximum.height()
        };
        let (offset, cross) = match style.align {
            Align::Start => (0.0, cross),
            Align::Center => ((cross_extent - cross) / 2.0, cross),
            Align::End => (cross_extent - cross, cross),
            Align::Stretch => {
                let minimum = cx.limits(index)?.minimum();
                let minimum = if column {
                    minimum.width()
                } else {
                    minimum.height()
                };
                (
                    0.0,
                    maximum
                        .map_or(cross_extent, |maximum| cross_extent.min(maximum))
                        .max(minimum),
                )
            }
        };
        *bounds = if column {
            rect(offset, position, cross, length)?
        } else {
            rect(position, offset, length, cross)?
        };
        position += length + spacing;
    }
    // A container that grows or places children by its spare space fills its
    // bounded main axis; otherwise it keeps its natural size.
    let fills = grows || style.justify != Justify::Start;
    // A container that shrank is its limit when the deficit was absorbed (a
    // row's only while every fill child kept its natural width), and
    // otherwise the sum of its final lengths: its floor (ungrown natural
    // lengths, grown minimums, a row's fill widths and the gaps) exceeds the
    // limit, or a row's fill child narrowed at its fill height.
    let placed = if absorbed {
        limit.unwrap_or(used)
    } else if let Some(total) = row_total {
        total as f32
    } else if shrunk.iter().any(Option::is_some) {
        (shrunk
            .iter()
            .zip(&lengths)
            .map(|(shrunk, length)| f64::from(shrunk.unwrap_or(*length)))
            .sum::<f64>()
            + f64::from(style.gap) * count.saturating_sub(1) as f64) as f32
    } else {
        used
    };
    let main = match limit {
        Some(limit) if fills => limit.max(placed),
        _ => {
            if column {
                natural.height()
            } else {
                natural.width()
            }
        }
    };
    Ok(if column {
        Size::new(natural.width(), main)?
    } else {
        Size::new(main, natural.height())?
    })
}

fn center_line(placements: &mut [Rect], height: f32) -> Result<(), RuntimeError> {
    for bounds in placements {
        let [x, y, width, child_height] = bounds.values();
        *bounds = rect(x, y + (height - child_height) / 2.0, width, child_height)?;
    }
    Ok(())
}

macro_rules! flow_component {
    ($name:ident, $flow:ident, $doc:literal) => {
        #[doc = $doc]
        #[must_use]
        #[derive(Default)]
        pub struct $name {
            children: Vec<Element>,
            gap: Option<Spacing>,
            justify: Justify,
            align: Option<Align>,
        }
        description_debug!($name);
        impl $name {
            /// Collects ordered children; sibling keys must be unique at mounting.
            pub fn new(children: impl IntoIterator<Item = Element>) -> Self {
                Self {
                    children: children.into_iter().collect(),
                    gap: None,
                    justify: Justify::Start,
                    align: None,
                }
            }
            /// Overrides the inter-child gap with a fixed length or a live theme role.
            /// Default is `MetricRole::ItemGap`. Wrap uses it for both items and rows.
            pub fn gap(mut self, gap: impl Into<Spacing>) -> Self {
                self.gap = Some(gap.into());
                self
            }
            fn resolved_gap(&self, cx: &MeasureContext<'_>) -> f32 {
                self.gap
                    .unwrap_or(Spacing::Theme(MetricRole::ItemGap))
                    .resolve(cx)
            }
            fn style(&self, cx: &MeasureContext<'_>) -> FlowStyle {
                FlowStyle {
                    gap: self.resolved_gap(cx),
                    justify: self.justify,
                    align: self.align.unwrap_or(match Flow::$flow {
                        Flow::Row => Align::Center,
                        _ => Align::Start,
                    }),
                }
            }
        }
        impl Component for $name {
            fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
                let changed = self.gap != next.gap
                    || self.justify != next.justify
                    || self.align != next.align;
                self.gap = next.gap;
                self.justify = next.justify;
                self.align = next.align;
                changed.then_some(crate::Invalidation::Layout)
            }
            fn measure_limits(
                &self,
                cx: &MeasureContext<'_>,
            ) -> Result<crate::SizeLimits, RuntimeError> {
                flow_limits(cx, Flow::$flow, self.resolved_gap(cx))
            }
            fn clips_children(&self) -> bool {
                false
            }
            fn keyboard_event(
                &mut self,
                _: &mut crate::EventContext,
                _: crate::KeyEvent,
                _: &crate::KeyboardState,
            ) -> Result<crate::InputOutcome, RuntimeError> {
                Ok(crate::InputOutcome::Ignored)
            }
            fn take_children(&mut self) -> Vec<Element> {
                std::mem::take(&mut self.children)
            }
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn measure(
                &self,
                cx: &MeasureContext<'_>,
                available: Constraints,
            ) -> Result<Size, RuntimeError> {
                Ok(flow_rects(cx, available, Flow::$flow, self.style(cx))?.0)
            }
            fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
                let (_, placements) = flow_rects(
                    cx.measurement(),
                    Constraints::bounded(size),
                    Flow::$flow,
                    self.style(cx.measurement()),
                )?;
                for (index, bounds) in placements.into_iter().enumerate() {
                    cx.place(index, bounds)?;
                }
                Ok(())
            }
        }
    };
}
flow_component!(
    Row,
    Row,
    "One horizontal row with the theme item gap (8 logical pixels at Standard). Children receive the offered height; children opting into Component::fills_row_height contribute their natural height first, then fill the resolved content height up to the offered height. Children are vertically centered against the tallest resolved child, aligning labels with taller controls; with Align::Stretch they instead fill the height the row is allocated. Otherwise unused height below the row remains empty; overflow never implicitly wraps. Children with an [`Element::with_grow`] weight share the spare width, and give up width, down to their minimums, when the natural widths overflow a bounded width; a child that gave up width is measured again at its final width."
);
flow_component!(
    Column,
    Column,
    "One vertical column with the theme item gap (8 logical pixels at Standard) and start alignment; allocated widths fit available space while hard minimums and reported overflow are preserved."
);
/// The main-axis and cross-axis builders of [`Row`] and [`Column`]; [`Wrap`]
/// keeps its own line placement.
macro_rules! flex_builders {
    ($name:ident, $main:literal, $cross_default:literal) => {
        impl $name {
            #[doc = concat!("Places the children along the ", $main, " when they leave space over; [`Justify::Start`] by default.")]
            ///
            /// Only spare space that no child with an [`Element::with_grow`]
            /// weight takes is placed; with spare space and any choice other
            /// than `Start`, the container fills its bounded main axis.
            pub fn justify(mut self, justify: Justify) -> Self {
                self.justify = justify;
                self
            }
            #[doc = concat!("Places each child across the main axis; ", $cross_default, " by default.")]
            pub fn align(mut self, align: Align) -> Self {
                self.align = Some(align);
                self
            }
        }
    };
}
flex_builders!(
    Row,
    "row's width",
    "[`Align::Center`] within the tallest child's height"
);
flex_builders!(
    Column,
    "column's height",
    "[`Align::Start`] within the column's width"
);

flow_component!(
    Wrap,
    Wrap,
    "Horizontal wrapping flow with theme item/row gaps (8 logical pixels at Standard) and horizontal start alignment. Each line vertically centers its children against that line's tallest child. Exact fits stay on the row; oversized children occupy their own row. Hidden children consume no space."
);

/// One grid-column sizing rule. Values are validated at construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track(TrackKind);
#[derive(Clone, Copy, Debug, PartialEq)]
enum TrackKind {
    Content,
    Fixed(Length),
    Weight(f32),
}
impl Track {
    /// Sizes to the largest intrinsic child width in the column: the width a
    /// child measures to without a width constraint. The column keeps that
    /// width even when the grid is given less, so it counts toward the grid's
    /// hard minimum width like a fixed extent.
    pub const CONTENT: Self = Self(TrackKind::Content);
    /// Gives the column a logical extent it keeps even when the grid is given
    /// less width; a larger hard child minimum widens it. The extent counts
    /// toward the grid's hard minimum width.
    #[must_use]
    pub const fn fixed(length: Length) -> Self {
        Self(TrackKind::Fixed(length))
    }
    /// Distributes remaining width by a finite strictly positive weight.
    ///
    /// # Errors
    /// [`LayoutError::InvalidWeight`] for any other weight.
    pub fn weighted(weight: f32) -> Result<Self, LayoutError> {
        if !weight.is_finite() || weight <= 0.0 {
            return Err(LayoutError::InvalidWeight);
        }
        Ok(Self(TrackKind::Weight(weight)))
    }
}

/// The narrowest width every column of a [`Grid::equal`] keeps, visible
/// children or not: a fixed length, a live theme measurement, or a theme
/// measurement plus a fixed length.
///
/// A theme role is resolved at every layout, so a density or metric change
/// reaches the grid without describing it again. The fixed part is a
/// logical length like [`Spacing::Fixed`]: it follows DPI and UI zoom but not
/// density, text size or content. A floor that follows text belongs in a
/// component that measures that text, such as a cell's
/// [`Component::measure_limits`]; the grid widens its columns for it.
///
/// `Grid::equal` takes `impl Into<ColumnMinimum>`, so it accepts a
/// [`Length`], a whole number of logical pixels as a `u16`, or a
/// [`MetricRole`] as well as the constructors below.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     ColumnMinimum, Density, Grid, IntoElement, Label, Length, MetricRole, Row, Runtime,
///     Viewport,
/// };
/// use std::num::NonZeroU16;
/// use std::time::Duration;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(800.0, 200.0, 1.0)?)?;
/// let four = NonZeroU16::new(4).ok_or("nonzero")?;
/// let two = NonZeroU16::new(2).ok_or("nonzero")?;
/// // A control width from the theme plus room for its readout.
/// let control_cell = ColumnMinimum::metric_plus(MetricRole::ControlWidth, Length::from(46));
/// // A row gives the grid its natural width. It holds two-column menus and
/// // no buttons, yet keeps four button-wide columns.
/// let root = ui.mount_tree(
///     Row::new([Grid::equal(four, control_cell, [
///         Label::new("Shape").key("shape").with_column_span(two),
///         Label::new("Mode").key("mode").with_column_span(two),
///     ])?
///     .gap(Length::from(0))
///     .key("menus")])
///     .key("card"),
/// )?;
/// ui.flush(Duration::ZERO)?;
/// let width = |ui: &Runtime| -> Result<f32, Box<dyn std::error::Error>> {
///     let id = ui.find_descendant(&root, "menus")?.ok_or("mounted")?;
///     Ok(ui.bounds(&id)?.ok_or("laid out")?.width())
/// };
/// let control_width = |ui: &Runtime| -> Result<f32, Box<dyn std::error::Error>> {
///     let theme = ui.theme();
///     Ok(theme.metrics(theme.density()?)?.metric(MetricRole::ControlWidth))
/// };
/// assert_eq!(width(&ui)?, 4.0 * (control_width(&ui)? + 46.0));
/// // A density change reaches the grid without describing it again.
/// ui.theme().set_density(Density::Compact)?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(width(&ui)?, 4.0 * (control_width(&ui)? + 46.0));
/// assert_eq!(ColumnMinimum::from(48), ColumnMinimum::fixed(Length::from(48)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnMinimum {
    role: Option<MetricRole>,
    offset: Length,
}
impl ColumnMinimum {
    /// A fixed logical width.
    #[must_use]
    pub const fn fixed(width: Length) -> Self {
        Self {
            role: None,
            offset: width,
        }
    }
    /// The theme's current value of `role`, resolved at every layout.
    #[must_use]
    pub const fn metric(role: MetricRole) -> Self {
        Self::metric_plus(role, Length::ZERO)
    }
    /// The theme's current value of `role`, resolved at every layout, plus
    /// a fixed logical `offset`.
    #[must_use]
    pub const fn metric_plus(role: MetricRole, offset: Length) -> Self {
        Self {
            role: Some(role),
            offset,
        }
    }
    /// The width in logical pixels for this layout. Reading the role
    /// subscribes the grid to it.
    fn resolve(self, cx: &MeasureContext<'_>) -> Result<f32, crate::GeometryError> {
        let metric = self.role.map_or(0.0, |role| cx.metric(role));
        Ok(Length::new(metric + self.offset.get())?.get())
    }
}
impl From<Length> for ColumnMinimum {
    fn from(width: Length) -> Self {
        Self::fixed(width)
    }
}
/// A whole number of logical pixels, as [`ColumnMinimum::fixed`].
impl From<u16> for ColumnMinimum {
    fn from(width: u16) -> Self {
        Self::fixed(Length::from(width))
    }
}
impl From<MetricRole> for ColumnMinimum {
    fn from(role: MetricRole) -> Self {
        Self::metric(role)
    }
}

/// A row-major grid with explicit column tracks and theme item gaps (8 logical pixels at Standard).
///
/// Rows use their tallest child and center shorter cells vertically by default.
/// [`Self::align`] changes placement without changing row heights. Columns
/// preserve declared hard minimum widths; fixed/weighted tracks constrain wrapping.
/// The grid reports the sum of its fixed extents, the intrinsic widths of its
/// content columns, hard child minimums and gaps as its own hard minimum, so a
/// parent such as a `ScrollArea` allocates the width its columns occupy instead
/// of letting them overflow the grid.
/// Weighted columns share spare finite width. With unbounded width, their
/// intrinsic widths determine the total budget, which is distributed by weight
/// before measuring wrapped row heights. Fixed tracks use their declared extent
/// or larger hard child minimum in both measurement and arrangement.
///
/// Column assignment follows the visible children in their logical order.
/// Hidden children occupy no cells, so hiding a single cell shifts later cells
/// between columns. Hide every cell in a complete row before flushing when
/// later label/value pairs must stay in their original columns; hidden cells
/// keep their retained identities and return to their logical positions when shown.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Grid, Label, Length, Runtime, Track, Viewport};
/// use std::time::Duration;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(320.0, 160.0, 1.0)?)?;
/// let grid = ui.mount_tree(Element::new("fields", Grid::new(
///     [Track::fixed(Length::from(120)), Track::fixed(Length::from(120))],
///     [
///         Element::new("first-label", Label::new("First")),
///         Element::new("first-value", Label::new("A")),
///         Element::new("second-label", Label::new("Second")),
///         Element::new("second-value", Label::new("B")),
///     ],
/// )?))?;
/// ui.flush(Duration::ZERO)?;
/// let first_label = ui.find_descendant(&grid, "first-label")?.unwrap();
/// let first_value = ui.find_descendant(&grid, "first-value")?.unwrap();
/// let second_label = ui.find_descendant(&grid, "second-label")?.unwrap();
/// let second_value = ui.find_descendant(&grid, "second-value")?.unwrap();
/// let label_x = ui.bounds(&second_label)?.unwrap().x();
/// let value_x = ui.bounds(&second_value)?.unwrap().x();
/// ui.set_visible(&first_label, false)?;
/// ui.set_visible(&first_value, false)?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(ui.bounds(&second_label)?.unwrap().x(), label_x);
/// assert_eq!(ui.bounds(&second_value)?.unwrap().x(), value_x);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// [`Grid::equal`] instead gives every column one width, so separate grids
/// line up, and lets a child span several columns with
/// [`Element::with_column_span`].
///
/// Re-describing the grid under the same key applies its alignment, gaps and columns;
/// its children reconcile by key.
#[must_use]
pub struct Grid {
    align: Align,
    row_gap: Option<Spacing>,
    column_gap: Option<Spacing>,
    columns: Columns,
    children: Vec<Element>,
}
/// How a grid sizes its columns.
#[derive(Clone, Debug, PartialEq)]
enum Columns {
    /// One sizing rule per column.
    Tracks(Vec<Track>),
    /// A shared width of at least `minimum` for `count` columns.
    Equal {
        count: NonZeroU16,
        minimum: ColumnMinimum,
    },
}
description_debug!(Grid);
impl Grid {
    /// Creates a grid with one sizing rule per column.
    ///
    /// # Errors
    /// Returns [`LayoutError::NoTracks`] for an empty track list, and
    /// [`LayoutError::SpanTooWide`] for a child with an
    /// [`Element::with_column_span`] above one: tracks of different widths
    /// have no shared span, so spans need [`Self::equal`].
    pub fn new(
        tracks: impl IntoIterator<Item = Track>,
        children: impl IntoIterator<Item = Element>,
    ) -> Result<Self, LayoutError> {
        let tracks: Vec<_> = tracks.into_iter().collect();
        if tracks.is_empty() {
            return Err(LayoutError::NoTracks);
        }
        let children: Vec<Element> = children.into_iter().collect();
        check_spans(&children, NonZeroU16::MIN)?;
        Ok(Self {
            align: Align::Center,
            row_gap: None,
            column_gap: None,
            columns: Columns::Tracks(tracks),
            children,
        })
    }
    /// Creates a grid of `columns` columns that share one width of at least
    /// `cell_minimum`.
    ///
    /// The columns divide a bounded width equally. Each is at least
    /// `cell_minimum`, a fixed length, a `u16` of logical pixels or a live
    /// theme measurement as [`ColumnMinimum`] describes, and wider where a
    /// child's hard minimum width needs it across the columns it spans;
    /// unbounded, the widest child's intrinsic width spread over its span
    /// sets the width. The grid's hard minimum width is `columns` times the
    /// minimum column width plus the gaps between them, so a parent
    /// allocates it rather than letting the cells overlap. Separate grids
    /// with the same column count, cell minimum and column gap that are
    /// given the same width place their columns on the same lines, which
    /// keeps the sections of a card aligned. The cell minimum holds without
    /// visible children, so a grid of two-column controls, or one whose cells
    /// are all hidden, is at least as wide as a grid of single cells. A grid
    /// that is itself hidden, such as the content of a closed `Collapsible`,
    /// takes no width at all.
    ///
    /// Children fill the rows in order and take the columns of their
    /// [`Element::with_column_span`], one by default. A child whose span does
    /// not fit what is left of the row starts the next row; the cells it
    /// skipped stay empty. Hidden children take no cells; without a visible
    /// child the grid keeps its minimum width and has no height. Row heights
    /// are the tallest child in the row, measured at its spanned width.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Grid, IntoElement, Label, Length, Runtime, Viewport};
    /// use std::num::NonZeroU16;
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let three = NonZeroU16::new(3).ok_or("nonzero")?;
    /// let two = NonZeroU16::new(2).ok_or("nonzero")?;
    /// let root = ui.mount_tree(
    ///     Grid::equal(three, Length::from(40), [
    ///         Label::new("Rate").key("rate"),
    ///         Label::new("Depth").key("depth"),
    ///         // Two columns do not fit after two cells, so this starts a row.
    ///         Label::new("Waveform").key("waveform").with_column_span(two),
    ///     ])?
    ///     .gap(Length::from(0))
    ///     .key("lfo"),
    /// )?;
    /// ui.flush(Duration::ZERO)?;
    /// let bounds = |key: &str| -> Result<_, Box<dyn std::error::Error>> {
    ///     let id = ui.find_descendant(&root, key)?.ok_or("mounted")?;
    ///     Ok(ui.bounds(&id)?.ok_or("laid out")?)
    /// };
    /// // Three columns share the 300-pixel width.
    /// assert_eq!(bounds("depth")?.x(), 100.0);
    /// let waveform = bounds("waveform")?;
    /// assert_eq!((waveform.x(), waveform.width()), (0.0, 200.0));
    /// assert!(waveform.y() > bounds("rate")?.y());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`LayoutError::SpanTooWide`] for a child that spans more than
    /// `columns` columns. Layout fails with
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) when the
    /// resolved cell minimum, or the grid's width from it, overflows.
    pub fn equal(
        columns: NonZeroU16,
        cell_minimum: impl Into<ColumnMinimum>,
        children: impl IntoIterator<Item = Element>,
    ) -> Result<Self, LayoutError> {
        let children: Vec<Element> = children.into_iter().collect();
        check_spans(&children, columns)?;
        Ok(Self {
            align: Align::Center,
            row_gap: None,
            column_gap: None,
            columns: Columns::Equal {
                count: columns,
                minimum: cell_minimum.into(),
            },
            children,
        })
    }
    /// Places children vertically within each row. Replaces any earlier choice.
    ///
    /// The default [`Align::Center`] keeps shorter controls at their measured
    /// height. Use [`Align::Start`] for top-aligned descriptions, [`Align::End`]
    /// for bottom alignment or [`Align::Stretch`] for full-height surfaces.
    /// A child with zero measured height fills the row in every alignment.
    /// Widths, column spans and the height of the row stay unchanged.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Align, Grid, IntoElement, Label, Track};
    /// let grid = Grid::new([Track::fixed(100.into()), Track::fixed(100.into())], [
    ///     Label::new("Name").key("name"), Label::new("Notes").key("value"),
    /// ])?.align(Align::Start);
    /// # Ok::<(), pert_ui::LayoutError>(())
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
    /// Sets both the row and the column gap to a fixed length or live theme
    /// role, replacing either set before. Default is `MetricRole::ItemGap`.
    pub fn gap(self, gap: impl Into<Spacing>) -> Self {
        let gap = gap.into();
        self.row_gap(gap).column_gap(gap)
    }
    /// Sets the space between rows to a fixed length or live theme role,
    /// replacing an earlier [`Self::gap`] for rows only. Default is
    /// `MetricRole::ItemGap`.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Grid, IntoElement, Label, Length, Runtime, Viewport};
    /// use std::num::NonZeroU16;
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let two = NonZeroU16::new(2).ok_or("nonzero")?;
    /// // Columns that touch, with rows 4 pixels apart.
    /// let root = ui.mount_tree(
    ///     Grid::equal(two, Length::from(40), [
    ///         Label::new("Rate").key("rate"),
    ///         Label::new("Depth").key("depth"),
    ///         Label::new("Phase").key("phase"),
    ///     ])?
    ///     .gap(Length::from(0))
    ///     .row_gap(Length::from(4))
    ///     .key("lfo"),
    /// )?;
    /// ui.flush(Duration::ZERO)?;
    /// let bounds = |key: &str| -> Result<_, Box<dyn std::error::Error>> {
    ///     let id = ui.find_descendant(&root, key)?.ok_or("mounted")?;
    ///     Ok(ui.bounds(&id)?.ok_or("laid out")?)
    /// };
    /// let (rate, depth, phase) = (bounds("rate")?, bounds("depth")?, bounds("phase")?);
    /// assert_eq!(depth.x(), rate.x() + rate.width());
    /// assert_eq!(phase.y(), rate.y() + rate.height() + 4.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn row_gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.row_gap = Some(gap.into());
        self
    }
    /// Sets the space between columns to a fixed length or live theme role,
    /// replacing an earlier [`Self::gap`] for columns only. Default is
    /// `MetricRole::ItemGap`. It is also the gap inside a child's span and
    /// part of the grid's hard minimum width.
    pub fn column_gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.column_gap = Some(gap.into());
        self
    }
    fn resolved_gaps(&self, cx: &MeasureContext<'_>) -> Gaps {
        let resolve = |gap: Option<Spacing>| {
            gap.unwrap_or(Spacing::Theme(MetricRole::ItemGap))
                .resolve(cx)
        };
        Gaps {
            row: resolve(self.row_gap),
            column: resolve(self.column_gap),
        }
    }
    fn placements(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<(Size, Vec<Rect>), RuntimeError> {
        if cx.is_empty() {
            return Ok((self.empty(cx)?, Vec::new()));
        }
        match &self.columns {
            Columns::Tracks(tracks) => {
                Self::track_placements(tracks, self.resolved_gaps(cx), cx, available, self.align)
            }
            Columns::Equal { count, minimum } => {
                let cells = EqualCells::new(*count, *minimum, self.resolved_gaps(cx), cx)?;
                cells.placements(cx, available, self.align)
            }
        }
    }
    /// The size without visible children: nothing for tracks, and the
    /// minimum columns with no height for equal columns, which keep their
    /// width while their last child is hidden.
    fn empty(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        match &self.columns {
            Columns::Tracks(_) => Ok(Size::ZERO),
            Columns::Equal { count, minimum } => {
                let count = f32::from(count.get());
                let width =
                    minimum.resolve(cx)? * count + self.resolved_gaps(cx).column * (count - 1.0);
                Ok(Size::new(width, 0.0)?)
            }
        }
    }
    fn track_placements(
        tracks: &[Track],
        gaps: Gaps,
        cx: &MeasureContext<'_>,
        available: Constraints,
        align: Align,
    ) -> Result<(Size, Vec<Rect>), RuntimeError> {
        let columns = tracks.len();
        let mut widths = vec![0.0f32; columns];
        let mut intrinsic_weights = vec![0.0f32; columns];
        let mut sizes = Vec::with_capacity(cx.len());
        for index in 0..cx.len() {
            let column = index % columns;
            let minimum = cx.limits(index)?.minimum();
            let size = if matches!(tracks[column].0, TrackKind::Content) {
                cx.measure(index, Constraints::default())?
            } else {
                if available.width().is_none() && matches!(tracks[column].0, TrackKind::Weight(_)) {
                    intrinsic_weights[column] = intrinsic_weights[column]
                        .max(cx.measure(index, Constraints::default())?.width());
                }
                minimum
            };
            widths[column] = widths[column].max(size.width());
            sizes.push(size);
        }
        for (width, track) in widths.iter_mut().zip(tracks) {
            if let TrackKind::Fixed(extent) = track.0 {
                *width = width.max(extent.get());
            }
        }
        let between = gaps.column * columns.saturating_sub(1) as f32;
        let base = widths.iter().map(|v| f64::from(*v)).sum::<f64>() + f64::from(between);
        // An unbounded measurement chooses a finite intrinsic budget for
        // weighted columns, then distributes it by the same rule as arrange.
        let intrinsic_extra = widths
            .iter()
            .zip(&intrinsic_weights)
            .map(|(minimum, intrinsic)| f64::from((*intrinsic - *minimum).max(0.0)))
            .sum::<f64>();
        let extra = available
            .width()
            .map_or(intrinsic_extra, |w| (f64::from(w) - base).max(0.0));
        let weights: f64 = tracks
            .iter()
            .map(|t| match t.0 {
                TrackKind::Weight(w) => f64::from(w),
                _ => 0.0,
            })
            .sum();
        if weights > 0.0 {
            for (width, track) in widths.iter_mut().zip(tracks) {
                if let TrackKind::Weight(weight) = track.0 {
                    *width += (extra * f64::from(weight) / weights) as f32;
                }
            }
        }
        // Track width determines wrapping; preferred overflow does not expand
        // fixed/weighted columns. Explicit hard minimums were honored above.
        let mut rows = vec![0.0f32; cx.len().div_ceil(columns)];
        for (index, size) in sizes.iter_mut().enumerate() {
            *size = cx.measure(
                index,
                Constraints::new(Some(widths[index % columns]), None)?,
            )?;
            rows[index / columns] = rows[index / columns].max(size.height());
        }
        let mut out = Vec::with_capacity(cx.len());
        let mut y = 0.0;
        for (row, height) in rows.iter().enumerate() {
            let mut x = 0.0;
            for (column, width) in widths.iter().enumerate() {
                if row * columns + column < cx.len() {
                    out.push(grid_cell(
                        x,
                        y,
                        *width,
                        *height,
                        sizes[row * columns + column].height(),
                        align,
                    )?);
                }
                x += width + gaps.column;
            }
            y += height + gaps.row;
        }
        Ok((
            Size::new(
                widths.iter().sum::<f32>() + between,
                (y - gaps.row).max(0.0),
            )?,
            out,
        ))
    }
    /// The size no arrangement goes below: each column keeps its fixed extent,
    /// or for a content column its children's intrinsic widths, and its
    /// children's hard minimum widths, and each row its children's hard minimum
    /// heights, with gaps between them.
    fn minimum(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        if cx.is_empty() {
            return self.empty(cx);
        }
        match &self.columns {
            Columns::Tracks(tracks) => Self::track_minimum(tracks, self.resolved_gaps(cx), cx),
            Columns::Equal { count, minimum } => {
                EqualCells::new(*count, *minimum, self.resolved_gaps(cx), cx)?.minimum(cx)
            }
        }
    }
    fn track_minimum(
        tracks: &[Track],
        gaps: Gaps,
        cx: &MeasureContext<'_>,
    ) -> Result<Size, RuntimeError> {
        let columns = tracks.len();
        let mut widths: Vec<f32> = tracks
            .iter()
            .map(|track| match track.0 {
                TrackKind::Fixed(extent) => extent.get(),
                TrackKind::Content | TrackKind::Weight(_) => 0.0,
            })
            .collect();
        let mut rows = vec![0.0f32; cx.len().div_ceil(columns)];
        for index in 0..cx.len() {
            let minimum = cx.limits(index)?.minimum();
            let column = index % columns;
            // A content column is laid out at its children's intrinsic widths
            // whatever width the grid is given, as `placements` measures them.
            let width = if matches!(tracks[column].0, TrackKind::Content) {
                cx.measure(index, Constraints::default())?.width()
            } else {
                minimum.width()
            };
            widths[column] = widths[column].max(width);
            rows[index / columns] = rows[index / columns].max(minimum.height());
        }
        // Summed as `placements` sums them, so an arrangement at this minimum
        // fits its own columns exactly.
        let width = widths.iter().sum::<f32>() + gaps.column * columns.saturating_sub(1) as f32;
        let height = rows.iter().sum::<f32>() + gaps.row * rows.len().saturating_sub(1) as f32;
        Ok(Size::new(width, height)?)
    }
}
/// Refuses a child whose column span is wider than `widest`.
fn check_spans(children: &[Element], widest: NonZeroU16) -> Result<(), LayoutError> {
    match children.iter().find(|child| child.column_span() > widest) {
        Some(child) => Err(LayoutError::SpanTooWide {
            key: child.key().to_owned(),
            span: child.column_span().get(),
            columns: widest.get(),
        }),
        None => Ok(()),
    }
}

/// A grid's gaps resolved for one measurement pass.
#[derive(Clone, Copy)]
struct Gaps {
    row: f32,
    column: f32,
}

/// The resolved geometry of an equal-column grid for one measurement pass.
struct EqualCells {
    count: u16,
    gaps: Gaps,
    /// The narrowest column width: the cell minimum, widened for children's
    /// hard minimum widths across their spans.
    floor: f32,
    /// Each visible child's span, capped at the column count.
    spans: Vec<u16>,
    /// Each visible child's (row, first column).
    cells: Vec<(usize, u16)>,
    rows: usize,
}
impl EqualCells {
    fn new(
        count: NonZeroU16,
        minimum: ColumnMinimum,
        gaps: Gaps,
        cx: &MeasureContext<'_>,
    ) -> Result<Self, RuntimeError> {
        let count = count.get();
        let mut spans = Vec::with_capacity(cx.len());
        let mut cells = Vec::with_capacity(cx.len());
        let mut floor = minimum.resolve(cx)?;
        let (mut row, mut column) = (0usize, 0u16);
        for index in 0..cx.len() {
            // A child another parent describes is not checked by the grid; an
            // oversized span takes the whole row.
            let span = cx.column_span(index)?.get().min(count);
            if u32::from(column) + u32::from(span) > u32::from(count) {
                row += 1;
                column = 0;
            }
            cells.push((row, column));
            spans.push(span);
            column += span;
            floor = floor.max(Self::per_column(
                cx.limits(index)?.minimum().width(),
                span,
                gaps.column,
            ));
        }
        Ok(Self {
            count,
            gaps,
            floor,
            spans,
            cells,
            rows: row + 1,
        })
    }
    /// The column width at which `span` columns and their inner gaps hold
    /// `width`.
    fn per_column(width: f32, span: u16, gap: f32) -> f32 {
        (width - gap * f32::from(span - 1)) / f32::from(span)
    }
    fn extent(&self, column: f32, span: u16) -> f32 {
        column * f32::from(span) + self.gaps.column * f32::from(span - 1)
    }
    fn minimum(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        let mut rows = vec![0.0f32; self.rows];
        for (index, (row, _)) in self.cells.iter().enumerate() {
            rows[*row] = rows[*row].max(cx.limits(index)?.minimum().height());
        }
        let height = rows.iter().sum::<f32>() + self.gaps.row * self.rows.saturating_sub(1) as f32;
        Ok(Size::new(self.extent(self.floor, self.count), height)?)
    }
    fn placements(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
        align: Align,
    ) -> Result<(Size, Vec<Rect>), RuntimeError> {
        let column = match available.width() {
            Some(width) => Self::per_column(width, self.count, self.gaps.column),
            None => {
                let mut widest = 0.0f32;
                for (index, span) in self.spans.iter().enumerate() {
                    let intrinsic = cx.measure(index, Constraints::default())?.width();
                    widest = widest.max(Self::per_column(intrinsic, *span, self.gaps.column));
                }
                widest
            }
        }
        .max(self.floor);
        let mut heights = vec![0.0f32; self.rows];
        let mut sizes = Vec::with_capacity(cx.len());
        for (index, span) in self.spans.iter().enumerate() {
            let width = self.extent(column, *span);
            let size = cx.measure(index, Constraints::new(Some(width), None)?)?;
            let row = self.cells[index].0;
            heights[row] = heights[row].max(size.height());
            sizes.push((width, size.height()));
        }
        // Gaps only between rows, and the bottom of the last row as the
        // height, so a large gap cannot round a row's height away.
        let mut tops = Vec::with_capacity(self.rows);
        let mut y = 0.0;
        for (row, height) in heights.iter().enumerate() {
            if row > 0 {
                y += self.gaps.row;
            }
            tops.push(y);
            y += height;
        }
        let mut out = Vec::with_capacity(cx.len());
        for (index, (row, first)) in self.cells.iter().enumerate() {
            let first = f32::from(*first);
            // Multiplied separately, so the first column is at 0 even when a
            // column and a gap together overflow.
            let x = first * column + first * self.gaps.column;
            let (width, height) = sizes[index];
            out.push(grid_cell(
                x,
                tops[*row],
                width,
                heights[*row],
                height,
                align,
            )?);
        }
        Ok((Size::new(self.extent(column, self.count), y)?, out))
    }
}

fn grid_cell(
    x: f32,
    top: f32,
    width: f32,
    row: f32,
    height: f32,
    align: Align,
) -> Result<Rect, RuntimeError> {
    // A surface without an intrinsic height relies on the cell allocation.
    if height == 0. || align == Align::Stretch {
        return rect(x, top, width, row);
    }
    let extra = row - height;
    let offset = match align {
        Align::Start | Align::Stretch => 0.,
        Align::Center => extra / 2.,
        Align::End => extra,
    };
    rect(x, top + offset, width, height)
}

impl Component for Grid {
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        let Self {
            align,
            row_gap,
            column_gap,
            columns,
            children: _,
        } = next;
        let changed = self.align != align
            || self.row_gap != row_gap
            || self.column_gap != column_gap
            || self.columns != columns;
        self.align = align;
        self.row_gap = row_gap;
        self.column_gap = column_gap;
        self.columns = columns;
        changed.then_some(crate::Invalidation::Layout)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<crate::SizeLimits, RuntimeError> {
        Ok(crate::SizeLimits::at_least(self.minimum(cx)?))
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn keyboard_event(
        &mut self,
        _: &mut crate::EventContext,
        _: crate::KeyEvent,
        _: &crate::KeyboardState,
    ) -> Result<crate::InputOutcome, RuntimeError> {
        Ok(crate::InputOutcome::Ignored)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(self.placements(cx, available)?.0)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let (_, placements) = self.placements(cx.measurement(), Constraints::bounded(size))?;
        for (index, bounds) in placements.into_iter().enumerate() {
            cx.place_clipped(index, bounds, bounds)?;
        }
        Ok(())
    }
}
