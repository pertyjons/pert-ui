//! Nested content region layouts without native-window or modal ownership.
use super::split::Side;
use crate::shared::{adopt::adopt, axis::Axis, handler_slot::HandlerSlot};
use crate::*;
use std::rc::Rc;

type RegionHandler =
    dyn FnMut(&mut EventContext, RegionEdge, SplitSizing, ChangeOrigin) -> Result<(), RuntimeError>;

/// Optional top/bottom/left/right/center regions with automatic overflow access.
///
/// Top/bottom span the full width; left/right occupy the middle band. Edges size to
/// content unless a fixed extent is supplied. Center fills the remainder. Every
/// region scrolls overflow independently by default; `Self::fixed` instead pins
/// the frame and region allocations and clips overflow. Themed dividers (8 logical pixels at Standard) separate present
/// edges; they are locked unless an edge's resize permission is supplied (`top_resizable` and
/// the other edges), and [`Self::resizable`] restricts all of them at once. Standard viewport
/// minima are 24 pixels for top/bottom heights, 64 for left/right widths and 64×64
/// for center. By default the whole region layout scrolls when these minima cannot fit;
/// fixed region layouts clip at those limits and may leave controls unreachable. Empty slots consume
/// no extent or gap, and neither does an edge whose content is hidden
/// ([`View::visible_signal`], [`Show`]): its divider goes with it, and its extent,
/// described or dragged, returns when the content shows. An edge sized to its
/// content also takes no space while that is empty, such as a [`Column`] without
/// children; one with an extent of its own keeps it. Opposite edges without center share one divider: top/left
/// resize permission and sizing take precedence when supplied, otherwise a supplied
/// bottom/right resize permission controls its own extent. With neither permission,
/// top/left sizing controls the locked divider. Region layouts may nest at any depth; they create no focus/modal scope,
/// window or event loop. All extents use logical pixels.
///
/// The layout is not a [`Workspace`](crate::Workspace) participant itself, but
/// what it builds is captured: each region's content is addressed under its
/// slot name (`top`, `bottom`, `left`, `right`, `center`), each divider's
/// sizing preference as the `<edge>-divider` part, and each region's and the
/// frame's scroll offsets as `viewport` and `shell` parts. These names are part
/// of the workspace document; docs/contracts.md describes it.
///
/// Describing a mounted layout again (through `Runtime::reconcile_children`)
/// applies new extents, resize permissions and [`Self::fixed`] to the retained
/// regions and dividers, which follow the [`SplitPane`] re-description rules:
/// a divider the user moved keeps its position unless that edge's described
/// extent changed. Adding or removing a region changes the divider structure
/// and remounts the dividers and regions around it. [`Self::on_resize`]
/// reports committed divider preferences to the application.
#[must_use]
#[derive(Default)]
pub struct RegionLayout {
    edges: PerEdge<Option<Element>>,
    center: Option<Element>,
    fixed_viewport: bool,
    /// Whether the center and everything built around it lets the pointer and
    /// the drawing below through.
    center_pass_through: bool,
    fixed: PerEdge<Option<Length>>,
    /// Per-edge resize permission; `None` leaves the divider locked.
    resize: PerEdge<Option<Permission>>,
    /// Layout-wide restriction combined with every edge's permission.
    all: Permission,
    /// The application's report of committed divider preferences, shared
    /// with the dividers this description generates.
    on_resize: Rc<HandlerSlot<RegionHandler>>,
}
description_debug!(RegionLayout);

/// One of the four edge regions of a [`RegionLayout`], as
/// [`RegionLayout::on_resize`] names the edge whose divider changed.
///
/// Its name is part of the workspace document format, so every property is an
/// exhaustive match rather than a position in a table: reordering the
/// variants cannot rename a persisted region or swap its sizing rules.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RegionEdge {
    /// The full-width upper region.
    Top,
    /// The full-width lower region.
    Bottom,
    /// The left region of the middle band.
    Left,
    /// The right region of the middle band.
    Right,
}
use RegionEdge as Edge;
impl Edge {
    /// The order in which edges wrap the body, innermost first: the middle
    /// band is built around the center, then the full-width edges around it.
    const WRAPPING: [Self; 4] = [Self::Right, Self::Left, Self::Bottom, Self::Top];
    /// The slot name, also used in the divider's part name.
    const fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
    /// The divider axis between this edge and the body it wraps.
    const fn axis(self) -> SplitAxis {
        match self {
            Self::Top | Self::Bottom => SplitAxis::TopBottom,
            Self::Left | Self::Right => SplitAxis::LeftRight,
        }
    }
    /// Whether the edge spans the full width, sizing by height.
    const fn is_full_width(self) -> bool {
        matches!(self.axis(), SplitAxis::TopBottom)
    }
    /// Whether the edge precedes the body on its axis (top or left).
    const fn is_leading(self) -> bool {
        match self {
            Self::Top | Self::Left => true,
            Self::Bottom | Self::Right => false,
        }
    }
    /// The side of the edge in the split it shares with what is beside it.
    const fn side(self) -> Side {
        if self.is_leading() {
            Side::First
        } else {
            Side::Second
        }
    }
    /// The standard viewport minimum of the region.
    fn minimum(self) -> Size {
        if self.is_full_width() {
            Size::from([0, 24])
        } else {
            Size::from([64, 0])
        }
    }
}

/// A value per edge, addressed by [`Edge`] rather than by position.
#[derive(Default)]
struct PerEdge<T> {
    top: T,
    bottom: T,
    left: T,
    right: T,
}
impl<T> PerEdge<T> {
    fn get(&self, edge: Edge) -> &T {
        match edge {
            Edge::Top => &self.top,
            Edge::Bottom => &self.bottom,
            Edge::Left => &self.left,
            Edge::Right => &self.right,
        }
    }
    fn get_mut(&mut self, edge: Edge) -> &mut T {
        match edge {
            Edge::Top => &mut self.top,
            Edge::Bottom => &mut self.bottom,
            Edge::Left => &mut self.left,
            Edge::Right => &mut self.right,
        }
    }
}
impl RegionLayout {
    /// Creates an empty region layout. Add only the regions that have content.
    pub fn new() -> Self {
        Self::default()
    }
    /// Keeps the frame and region viewports fixed at their allocation origins.
    /// Overflow is clipped instead of scrolling the frame/regions. Put scrolling
    /// content in `ScrollArea` or `Tabs`, whose nested viewports scroll independently.
    /// Use this for application chrome: top menus and tab strips stay in place.
    pub fn fixed(mut self) -> Self {
        self.fixed_viewport = true;
        self
    }
    /// Sets the full-width upper region, replacing previous unmounted content.
    pub fn top(mut self, content: Element) -> Self {
        self.edges.top = Some(content);
        self
    }
    /// Sets the full-width lower region.
    pub fn bottom(mut self, content: Element) -> Self {
        self.edges.bottom = Some(content);
        self
    }
    /// Sets the left region of the middle band.
    pub fn left(mut self, content: Element) -> Self {
        self.edges.left = Some(content);
        self
    }
    /// Sets the right region of the middle band.
    pub fn right(mut self, content: Element) -> Self {
        self.edges.right = Some(content);
        self
    }
    /// Sets the filling center; this may itself be another region layout.
    pub fn center(mut self, content: Element) -> Self {
        self.center = Some(content);
        self
    }
    /// Lets the pointer and whatever is drawn below the layout through its
    /// center. The default is `false`: the center paints the Surface role and
    /// claims the pointer.
    ///
    /// With `true` the center has no background, and neither it nor the layout
    /// around it claims a point. The edges keep their background and claim, and
    /// so do the dividers, locked ones too. The layout's own element needs no
    /// [`Element::with_pass_through`]. Without a center, this applies to the
    /// space no edge covers.
    ///
    /// The center's content decides for itself: mark the parts of it that let
    /// the pointer through. An unmarked child claims its own bounds, and so does
    /// a scroll bar. For a center that shows what is below but claims the
    /// pointer, place an unmarked `Container` in it. An owner around the layout,
    /// such as [`ToastHost`], needs its own mark.
    ///
    /// Use [`Self::fixed`] as well for a scene behind the interface. Otherwise a
    /// window too small for the regions scrolls the edges over the scene.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{
    ///     Button, Element, FontData, FontSource, Label, Point, RegionLayout, Runtime, Viewport,
    ///     host::HostIntegration,
    /// };
    /// use std::time::Duration;
    /// let layout = RegionLayout::new()
    ///     .fixed()
    ///     .top(Element::new("tools", Button::new("Select", |_| Ok(()))))
    ///     .left(Element::new("sidebar", Label::new("Layers")))
    ///     .left_resizable(true)
    ///     .center(Element::spacer("scene").with_pass_through(true))
    ///     .center_pass_through(true);
    /// let mut ui = Runtime::with_fonts(FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?);
    /// ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("shell", layout))?;
    /// ui.flush(Duration::ZERO)?;
    /// // The host keeps what the interface does not claim, such as a click in
    /// // the scene drawn below it.
    /// assert!(!ui.pointer_hits_ui(Point::new(500.0, 400.0)?));
    /// assert!(ui.pointer_hits_ui(Point::new(5.0, 5.0)?));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn center_pass_through(mut self, pass_through: bool) -> Self {
        self.center_pass_through = pass_through;
        self
    }
    /// Supplies the top edge's resize permission. An edge without one keeps a
    /// locked divider. Repeated calls combine and the stricter wins
    /// ([`Permission::and`]), as does [`Self::resizable`] for the whole layout.
    /// A bound permission is read by the divider at each update; revoking it
    /// during a held resize cancels that resize, as [`SplitPane::resizable`]
    /// describes.
    pub fn top_resizable(self, permission: impl Into<Permission>) -> Self {
        self.edge_resizable(Edge::Top, permission.into())
    }
    /// Supplies the bottom edge's resize permission; see [`Self::top_resizable`].
    pub fn bottom_resizable(self, permission: impl Into<Permission>) -> Self {
        self.edge_resizable(Edge::Bottom, permission.into())
    }
    /// Supplies the left edge's resize permission; see [`Self::top_resizable`].
    pub fn left_resizable(self, permission: impl Into<Permission>) -> Self {
        self.edge_resizable(Edge::Left, permission.into())
    }
    /// Supplies the right edge's resize permission; see [`Self::top_resizable`].
    pub fn right_resizable(self, permission: impl Into<Permission>) -> Self {
        self.edge_resizable(Edge::Right, permission.into())
    }
    /// A layout-wide restriction on resizing, combined with each edge's own
    /// permission: a divider may be dragged only while both its edge's
    /// permission (`top_resizable` and the others) and this one allow it. So
    /// `resizable(false)` locks the whole layout, a bound signal locks and
    /// unlocks it at run time, and the restriction never grants resizing to an
    /// edge that was given no permission of its own, because the default for an
    /// edge is a locked divider. Repeated calls combine and the stricter wins
    /// ([`Permission::and`]). The default restricts nothing.
    pub fn resizable(mut self, permission: impl Into<Permission>) -> Self {
        self.all = self.all.and(permission);
        self
    }
    fn edge_resizable(mut self, edge: Edge, permission: Permission) -> Self {
        let slot = self.resize.get_mut(edge);
        *slot = Some(match slot.take() {
            Some(previous) => previous.and(permission),
            None => permission,
        });
        self
    }
    /// Fixes the preferred height of the top region; excess content remains scrollable.
    pub fn top_height(mut self, extent: Length) -> Self {
        self.fixed.top = Some(extent);
        self
    }
    /// Fixes the preferred height of the bottom region.
    pub fn bottom_height(mut self, extent: Length) -> Self {
        self.fixed.bottom = Some(extent);
        self
    }
    /// Fixes the preferred width of the left region.
    pub fn left_width(mut self, extent: Length) -> Self {
        self.fixed.left = Some(extent);
        self
    }
    /// Fixes the preferred width of the right region.
    pub fn right_width(mut self, extent: Length) -> Self {
        self.fixed.right = Some(extent);
        self
    }
    /// Reports a divider's committed preference after it changed, with the
    /// edge whose extent it sets and what changed it, as
    /// [`SplitPane::on_resize`] describes for one split: read the extent with
    /// [`SplitSizing::rule`] ([`SplitRule::First`] for a top or left edge,
    /// [`SplitRule::Second`] for a bottom or right one, a content rule while
    /// the edge follows its content). Opposite edges that share one divider
    /// report the edge whose permission or sizing controls it.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    ///
    /// Origins are [`ChangeOrigin::User`] when a drag or held keys end,
    /// [`ChangeOrigin::Restore`] for [`Runtime::restore_workspace`] and
    /// [`ChangeOrigin::Redescription`] when a described extent replaced the
    /// preference; a resize in progress and a cancelled one report nothing.
    /// Each divider reports at most once per flush, from an event phase after
    /// layout settles. Describing the layout again replaces the callback,
    /// including removing it, which also drops changes not yet delivered.
    pub fn on_resize(
        self,
        on_resize: impl FnMut(
            &mut EventContext,
            RegionEdge,
            SplitSizing,
            ChangeOrigin,
        ) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.on_resize.set(Some(Box::new(on_resize)));
        self
    }
    /// The axes along which the frame and its regions scroll.
    fn scroll_axes(&self) -> ScrollAxes {
        if self.fixed_viewport {
            ScrollAxes::None
        } else {
            ScrollAxes::Both
        }
    }
    /// The center around `content`. It fills what the edges leave, also when it
    /// is empty; an open one leaves out the background and lets the pointer
    /// through.
    fn center_region(&self, content: Element) -> Element {
        let open = self.center_pass_through;
        let region = region(content, Size::from([64, 64]), self.scroll_axes(), open);
        let region = if open {
            region
        } else {
            region.background_role(ColorRole::Surface)
        };
        Element::new("center", region)
            .slot("center")
            .with_pass_through(open)
    }
    /// The region at `edge` around `content`.
    fn edge_region(&self, edge: Edge, content: Element) -> Element {
        let region = region(content, edge.minimum(), self.scroll_axes(), false)
            .framing_content()
            .background_role(ColorRole::Surface);
        Element::new(edge.name(), region).slot(edge.name())
    }
    /// Keeps the extent of the only region on its axis, at `edge`.
    fn lone_region(&self, edge: Edge, region: Element) -> Element {
        let lone = LoneRegion {
            child: Some(region),
            edge,
            extent: *self.fixed.get(edge),
        };
        Element::new("lone-region", lone)
            .structural()
            .with_pass_through(self.center_pass_through)
    }
    /// The split between the `region` at `edge` and what is `beside` it, whose
    /// divider takes its sizing and permission from `controller`, the edge on
    /// one of its sides.
    fn split(
        &mut self,
        edge: Edge,
        region: Element,
        beside: Element,
        controller: Edge,
    ) -> SplitPane {
        let sizing = match (controller.is_leading(), *self.fixed.get(controller)) {
            (true, Some(extent)) => SplitSizing::first(extent),
            (false, Some(extent)) => SplitSizing::second(extent),
            (true, None) => SplitSizing::CONTENT_FIRST,
            (false, None) => SplitSizing::CONTENT_SECOND,
        };
        let split = if edge.is_leading() {
            SplitPane::new(edge.axis(), region, beside)
        } else {
            SplitPane::new(edge.axis(), beside, region)
        }
        .sizing(sizing);
        let split = match self.resize.get_mut(controller).take() {
            Some(permission) => split.resizable(permission.and(self.all.clone())),
            None => split.locked(),
        };
        // A divider forwards only while the layout has a callback, so a
        // description without one removes the divider's too, which drops the
        // changes it recorded.
        if !self.on_resize.is_installed() {
            return split;
        }
        let slot = self.on_resize.clone();
        split.on_resize(move |cx, sizing, origin| {
            slot.call(|handler| handler(cx, controller, sizing, origin))
        })
    }
}

/// A region that scrolls `content` and is at least `minimum` large. `open` lets
/// the pointer through where the content is not.
fn region(content: Element, minimum: Size, axes: ScrollAxes, open: bool) -> Container {
    let viewport = Element::new("viewport", ScrollArea::new(content).axes(axes))
        .part("viewport")
        .with_pass_through(open);
    Container::new(viewport).size_limits(SizeLimits::at_least(minimum))
}

impl Component for RegionLayout {
    fn presence(&self, children: &[Presence]) -> Presence {
        Presence::combined(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            edges: _,
            center: _,
            fixed_viewport,
            center_pass_through,
            fixed,
            resize,
            all,
            // The generated dividers forward to the new description's
            // callback, which they adopted as they reconciled, or have none
            // when the description has none.
            on_resize: _,
        } = next;
        // Every property was already applied to the generated regions and
        // dividers, which reconcile and invalidate themselves; these copies
        // only keep this description current.
        self.fixed_viewport = fixed_viewport;
        self.center_pass_through = center_pass_through;
        self.fixed = fixed;
        self.resize = resize;
        self.all = all;
        None
    }
    fn take_children(&mut self) -> Vec<Element> {
        let open = self.center_pass_through;
        let center = self.center.take();
        let centered = center.is_some();
        let mut body = center.map(|content| self.center_region(content));
        // The edge of the only region so far, without a center.
        let mut lone_edge = None;
        for edge in Edge::WRAPPING {
            let Some(content) = self.edges.get_mut(edge).take() else {
                continue;
            };
            let region = self.edge_region(edge, content);
            let Some(previous) = body.take() else {
                body = Some(region);
                lone_edge = Some(edge);
                continue;
            };
            // Opposite edges share one divider when there is no center. Prefer
            // top/left permission when supplied, otherwise bottom/right's rule.
            let seed = lone_edge.take();
            let controller = seed
                .filter(|seed| {
                    seed.axis() == edge.axis()
                        && self.resize.get(edge).is_none()
                        && self.resize.get(*seed).is_some()
                })
                .unwrap_or(edge);
            // The sizing says whether the controlling edge keeps its space while
            // it is empty. The part beside it does when it is the center or has
            // an extent of its own.
            let yielding = if controller == edge {
                let sized = seed.is_some_and(|seed| self.fixed.get(seed).is_some());
                (!centered && !sized).then_some(edge.side().other())
            } else {
                let sized = self.fixed.get(edge).is_some();
                (!sized).then_some(edge.side())
            };
            let previous = match seed {
                Some(seed) if seed.axis() != edge.axis() => self.lone_region(seed, previous),
                _ => previous,
            };
            let split = self
                .split(edge, region, previous, controller)
                .yielding(yielding);
            body = Some(
                Element::new(format!("split-{}", edge.name()), split)
                    .part(format!("{}-divider", edge.name()))
                    .with_pass_through(open),
            );
        }
        if let Some(edge) = lone_edge {
            body = body.map(|region| self.lone_region(edge, region));
        }
        let body = body.unwrap_or_else(|| {
            Element::new("empty", Column::new([]))
                .structural()
                .with_pass_through(open)
        });
        let regions = Element::new("regions", View::new(body))
            .structural()
            .with_pass_through(open);
        vec![
            Element::new(
                "shell-viewport",
                ScrollArea::new(regions).axes(self.scroll_axes()),
            )
            .part("shell")
            .with_pass_through(open),
        ]
    }
    /// Its children cover it, so an open center is all that is left to hit.
    fn hit_test(&self, _: Point) -> bool {
        !self.center_pass_through
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
}

// Preserves a sole edge's content preference without inventing a divider.
struct LoneRegion {
    child: Option<Element>,
    edge: Edge,
    extent: Option<Length>,
}
impl LoneRegion {
    /// Whether the region takes no space: nothing is there, its content is
    /// hidden, or it follows content that is empty.
    fn collapsed(&self, cx: &MeasureContext<'_>) -> Result<bool, RuntimeError> {
        if cx.is_empty() {
            return Ok(true);
        }
        Ok(match cx.presence(0)? {
            Presence::Shown => false,
            Presence::Empty => self.extent.is_none(),
            Presence::Hidden => true,
        })
    }
}
impl Component for LoneRegion {
    fn presence(&self, children: &[Presence]) -> Presence {
        match children {
            [] => Presence::Hidden,
            [Presence::Empty] if self.extent.is_some() => Presence::Shown,
            _ => Presence::combined(children),
        }
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            child: _,
            edge,
            extent,
        } = next;
        let changed = adopt(&mut self.edge, edge) | adopt(&mut self.extent, extent);
        changed.then_some(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.child.take().into_iter().collect()
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        if self.collapsed(cx)? {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if self.collapsed(cx)? {
            return Ok(Size::ZERO);
        }
        let natural = cx.measure(0, available)?;
        let axis = Axis::from(self.edge.axis());
        Ok(match self.extent {
            Some(extent) => axis.size(extent.get(), axis.across(natural))?,
            None => natural,
        })
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if cx.is_empty() {
            return Ok(());
        }
        if self.collapsed(cx.measurement())? {
            // Clipped away, whatever minimum the content insists on.
            let nothing = Rect::from_size(Size::ZERO);
            return cx.place_clipped(0, nothing, nothing);
        }
        let preferred = self.measure(cx.measurement(), Constraints::bounded(size))?;
        let minimum = cx.measurement().limits(0)?.minimum();
        let axis = Axis::from(self.edge.axis());
        let available = axis.along(size);
        let extent = axis
            .along(preferred)
            .max(axis.along(minimum))
            .min(available);
        let start = if self.edge.is_leading() {
            0.0
        } else {
            available - extent
        };
        cx.place(0, axis.rect((start, 0.0), (extent, axis.across(size)))?)
    }
}
