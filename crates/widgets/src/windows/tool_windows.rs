//! Tool windows docked at the edges of a center, opened from stripes of
//! buttons along those edges, as in IDEs.
mod controller;
mod divider;
mod layout;
mod model;
mod options;
mod panel;
mod stripe;
mod workspace;

use crate::{shared::axis::Axis, *};
pub use controller::ToolWindowController;
pub use layout::ToolWindowLayout;
use model::{Capability, Window};

/// An edge of a [`ToolWindowLayout`]. Left and right panels span the inner
/// height; top and bottom panels sit between them.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub enum ToolEdge {
    /// The left edge; its stripe and panels run top to bottom.
    Left,
    /// The right edge; its stripe and panels run top to bottom.
    Right,
    /// The top edge; its stripe and panels run left to right.
    Top,
    /// The bottom edge; its stripe and panels run left to right.
    Bottom,
}
impl ToolEdge {
    /// Every edge, in the order panels take their space.
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];
    /// The edge's name in child keys and inspection.
    const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
    /// Whether the edge's stripe and panels run vertically.
    const fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    /// The direction across the edge, which its panels are resized in. Its
    /// stripe and its two groups run along the other one.
    const fn axis(self) -> Axis {
        if self.vertical() {
            Axis::Horizontal
        } else {
            Axis::Vertical
        }
    }
    /// Whether the edge is where its [axis](Self::axis) starts.
    const fn leads(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
    /// The edge named `name` in a workspace document.
    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|edge| edge.name() == name)
    }
    /// The options menu item that moves a tool window to this edge.
    const fn move_role(self) -> StringRole {
        match self {
            Self::Left => StringRole::ToolWindowMoveLeft,
            Self::Right => StringRole::ToolWindowMoveRight,
            Self::Top => StringRole::ToolWindowMoveTop,
            Self::Bottom => StringRole::ToolWindowMoveBottom,
        }
    }
    /// The accessibility name of this edge's stripe.
    const fn stripe_role(self) -> StringRole {
        match self {
            Self::Left => StringRole::ToolWindowStripeLeft,
            Self::Right => StringRole::ToolWindowStripeRight,
            Self::Top => StringRole::ToolWindowStripeTop,
            Self::Bottom => StringRole::ToolWindowStripeBottom,
        }
    }
    /// The accessibility name of this edge's divider.
    const fn resize_role(self) -> StringRole {
        match self {
            Self::Left => StringRole::ToolWindowResizeLeft,
            Self::Right => StringRole::ToolWindowResizeRight,
            Self::Top => StringRole::ToolWindowResizeTop,
            Self::Bottom => StringRole::ToolWindowResizeBottom,
        }
    }
    /// The accessibility name of the divider between this edge's two groups.
    const fn split_role(self) -> StringRole {
        match self {
            Self::Left => StringRole::ToolWindowSplitLeft,
            Self::Right => StringRole::ToolWindowSplitRight,
            Self::Top => StringRole::ToolWindowSplitTop,
            Self::Bottom => StringRole::ToolWindowSplitBottom,
        }
    }
}

/// Where a tool window's button sits in its edge's stripe: from the start
/// (top or left) or from the end (bottom or right). Each group shows at most
/// one expanded tool window; when both groups of an edge are expanded they
/// share the edge.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub enum StripeGroup {
    /// From the start of the stripe. The default.
    #[default]
    Start,
    /// From the end of the stripe.
    End,
}
impl StripeGroup {
    /// The group's name in a workspace document.
    const fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
        }
    }
    /// The group named `name` in a workspace document.
    fn from_name(name: &str) -> Option<Self> {
        [Self::Start, Self::End]
            .into_iter()
            .find(|group| group.name() == name)
    }
}

/// What an edge of a [`ToolWindowLayout`] holds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum EdgeMode {
    /// Nothing: no stripe and no panels. What an edge holds while no tool
    /// window is described on it and [`ToolWindowLayout::edge`] did not set
    /// it; set there, a tool window described on the edge is a description
    /// error.
    #[default]
    None,
    /// Panels without a stripe: the edge's tool windows open only through
    /// [`ToolWindowController`], a reveal or their initial state.
    Panels,
    /// A stripe of buttons along the edge that expand and collapse its tool
    /// windows, and their panels.
    Stripe,
}

/// Where an expanded tool window of a [`ToolWindowLayout`] is presented.
///
/// Overlay ([`ToolWindow::overlay`]) is a variant of docking: an overlay
/// panel stays at its edge but slides over the center.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::testing::HostIntegration;
/// use pert_ui::prelude::*;
/// use pert_ui::windowing::*;
/// use pert_ui::{PresentationAction, Viewport};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
/// let controller = ToolWindowController::new();
/// // The left edge holds a stripe because a tool window is described on it.
/// let layout = ToolWindowLayout::new(Element::new("editor", Label::new("Main content")))
///     .window(
///         ToolWindow::new("files", "Files", Element::new("tree", Label::new("Files")))
///             .mode(ToolWindowMode::Floating),
///     )
///     .controller(&controller);
/// ui.mount_tree(Element::new("frame", layout))?;
/// ui.flush(Duration::ZERO)?;
/// controller.expand("files")?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(controller.mode("files")?, ToolWindowMode::Floating);
///
/// // Opening it in its own window queues a native detach for the host.
/// controller.set_mode("files", ToolWindowMode::Window)?;
/// ui.flush(Duration::ZERO)?;
/// assert!(ui
///     .take_presentation_requests()?
///     .iter()
///     .any(|request| matches!(request.action(), PresentationAction::Detach { .. })));
/// # Ok::<(), RuntimeError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum ToolWindowMode {
    /// At its edge, beside or over the center. The default.
    #[default]
    Docked,
    /// In a frame over the layout that the user moves by its header and
    /// resizes by its corner grip. The frame belongs to the layout, so the
    /// content keeps its state; see [`ToolWindowLayout`].
    Floating,
    /// In its own native window, through the runtime's native detachment
    /// ([`EventContext::detach_view`]). Closing that window returns the tool
    /// window to its stripe; see [`ToolWindowLayout`].
    Window,
}
impl ToolWindowMode {
    /// The mode's name in a workspace document and inspection.
    const fn name(self) -> &'static str {
        match self {
            Self::Docked => "docked",
            Self::Floating => "floating",
            Self::Window => "window",
        }
    }
    /// The mode named `name` in a workspace document.
    fn from_name(name: &str) -> Option<Self> {
        [Self::Docked, Self::Floating, Self::Window]
            .into_iter()
            .find(|mode| mode.name() == name)
    }
}

/// What a [`ToolWindowChange`] changed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum ToolWindowChangeKind {
    /// The tool window expanded or collapsed; see
    /// [`ToolWindowChange::expanded`]. The default.
    #[default]
    Expansion,
    /// The tool window moved to another edge or group, or to another
    /// position in its group's stripe; see [`ToolWindowChange::edge`] and
    /// [`ToolWindowChange::group`].
    Placement,
    /// The tool window switched between docked and overlay, or between
    /// docked, floating and its own window; see [`ToolWindowChange::overlay`]
    /// and [`ToolWindowChange::mode`].
    Mode,
    /// The tool window's committed geometry changed: a resize of its docked
    /// or overlay panel, a move of its edge's split or a move or resize of
    /// its floating frame ended, or the application or a restore set them;
    /// see
    /// [`ToolWindowChange::extent`], [`ToolWindowChange::group_split`] and
    /// [`ToolWindowChange::floating`]. Never reported while a gesture is in
    /// progress, nor for one that was cancelled. Changes of one tool window's
    /// geometry within one flush are delivered once, with the last value and
    /// origin.
    Geometry,
    /// The tool window was maximized over its layout or returned from there;
    /// see [`ToolWindowChange::maximized`]. What ends a maximization by itself,
    /// such as collapsing the tool window or expanding another one, is
    /// reported as its own change after this one.
    Maximization,
}

/// Whether a tool window is expanded or collapsed, as
/// [`ToolWindowChange::new`] takes it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Expansion {
    /// Collapsed: its content is not shown.
    Collapsed,
    /// Expanded: its content is shown where its mode presents it.
    Expanded,
}

/// A change of a tool window, reported after it took effect, with the tool
/// window's state after it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToolWindowChange {
    /// The tool window's key.
    pub key: String,
    /// What changed.
    pub kind: ToolWindowChangeKind,
    /// Whether it is expanded now.
    pub expanded: bool,
    /// The edge it is on now.
    pub edge: ToolEdge,
    /// The stripe group it is in now.
    pub group: StripeGroup,
    /// Whether it is in overlay mode now.
    pub overlay: bool,
    /// Where it is presented now.
    pub mode: ToolWindowMode,
    /// Whether it fills the layout now. [`Self::mode`] and the geometry are
    /// those it returns to.
    pub maximized: bool,
    /// The extent of its docked panel across its edge, in logical pixels,
    /// that a resize, the application or a restore chose; `None` while the
    /// described or default extent applies.
    pub extent: Option<f32>,
    /// Its floating frame in the layout's logical coordinates, as the
    /// user, the application or a restore chose it; `None` while the
    /// default frame applies.
    pub floating: Option<Rect>,
    /// The share of its edge the start group's panel takes while both
    /// groups are expanded there, as the user, the application or a restore
    /// chose it; `None` while the edge's described or equal default applies.
    /// It is the edge's, so both of its tool windows report the same value,
    /// and a tool window reports it whether or not the other group is expanded.
    pub group_split: Option<NormalizedValue>,
    /// What caused the change.
    pub origin: ChangeOrigin,
}
impl ToolWindowChange {
    /// Describes an expansion change of `key` to `expansion`, on the left
    /// edge's start group, docked; the `with_*` methods set the rest.
    #[must_use]
    pub fn new(key: String, expansion: Expansion, origin: ChangeOrigin) -> Self {
        Self {
            key,
            kind: ToolWindowChangeKind::Expansion,
            expanded: expansion == Expansion::Expanded,
            edge: ToolEdge::Left,
            group: StripeGroup::Start,
            overlay: false,
            mode: ToolWindowMode::Docked,
            maximized: false,
            extent: None,
            floating: None,
            group_split: None,
            origin,
        }
    }
    /// Sets what changed.
    #[must_use]
    pub fn with_kind(mut self, kind: ToolWindowChangeKind) -> Self {
        self.kind = kind;
        self
    }
    /// Sets the edge and group the tool window is in.
    #[must_use]
    pub fn with_placement(mut self, edge: ToolEdge, group: StripeGroup) -> Self {
        self.edge = edge;
        self.group = group;
        self
    }
    /// Sets whether the tool window is in overlay mode.
    #[must_use]
    pub fn with_overlay(mut self, overlay: bool) -> Self {
        self.overlay = overlay;
        self
    }
    /// Sets where the tool window is presented.
    #[must_use]
    pub fn with_mode(mut self, mode: ToolWindowMode) -> Self {
        self.mode = mode;
        self
    }
    /// Sets whether the tool window fills the layout.
    #[must_use]
    pub fn with_maximized(mut self, maximized: bool) -> Self {
        self.maximized = maximized;
        self
    }
    /// Sets the docked panel extent across its edge, in logical pixels, and the
    /// floating frame, as the fields [`Self::extent`] and [`Self::floating`]
    /// describe them.
    #[must_use]
    pub fn with_geometry(mut self, extent: Option<f32>, floating: Option<Rect>) -> Self {
        self.extent = extent;
        self.floating = floating;
        self
    }
    /// Sets the start group's share of the tool window's edge, as the field
    /// [`Self::group_split`] describes it.
    #[must_use]
    pub fn with_group_split(mut self, share: Option<NormalizedValue>) -> Self {
        self.group_split = share;
        self
    }
}

/// Optional leading icons for the built-in rows of a [`ToolWindowLayout`]'s
/// panel options menu and stripe context menu.
///
/// Every slot is unset by default and the built-in menus show text only.
/// Setting any slot applies the same glyph to both menus while preserving
/// check and radio marks, accessible labels and keyboard actions. Within each
/// menu level, rows without an icon align their captions with rows that have
/// one, following [`MenuItem::leading_icon`]. Supplying a custom
/// [`IconGlyph`] registered on another runtime reports
/// [`FontError::ForeignFont`] during layout when the menu opens.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     Element, Icon, Label, ToolEdge, ToolWindow, ToolWindowLayout, ToolWindowOptionIcons,
/// };
///
/// let icons = ToolWindowOptionIcons::new()
///     .with_dock(Icon::Download)
///     .with_window(Icon::OpenInNew)
///     .with_edge(ToolEdge::Left, Icon::ChevronLeft)
///     .with_edge(ToolEdge::Right, Icon::ChevronRight);
/// let layout = ToolWindowLayout::new(Element::new("center", Label::new("Editor")))
///     .option_icons(icons)
///     .window(ToolWindow::new("files", "Files", Element::new("list", Label::new("Files"))));
/// # let _ = layout;
/// ```
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[must_use]
pub struct ToolWindowOptionIcons {
    move_submenu: Option<IconSource>,
    edges: model::PerEdge<Option<IconSource>>,
    overlay: Option<IconSource>,
    dock: Option<IconSource>,
    float: Option<IconSource>,
    window: Option<IconSource>,
}
impl ToolWindowOptionIcons {
    /// Creates an empty icon set with no built-in option icons.
    pub fn new() -> Self {
        Self::default()
    }
    /// Sets the leading icon for the "Move" submenu row.
    pub fn with_move_submenu(mut self, icon: impl Into<IconSource>) -> Self {
        self.move_submenu = Some(icon.into());
        self
    }
    /// Sets the leading icon for moving a tool window to `edge`.
    pub fn with_edge(mut self, edge: ToolEdge, icon: impl Into<IconSource>) -> Self {
        *self.edges.get_mut(edge) = Some(icon.into());
        self
    }
    /// Sets the leading icon for the "Overlay" toggle row.
    pub fn with_overlay(mut self, icon: impl Into<IconSource>) -> Self {
        self.overlay = Some(icon.into());
        self
    }
    /// Sets the leading icon for the "Dock" mode row.
    pub fn with_dock(mut self, icon: impl Into<IconSource>) -> Self {
        self.dock = Some(icon.into());
        self
    }
    /// Sets the leading icon for the "Float" mode row.
    pub fn with_float(mut self, icon: impl Into<IconSource>) -> Self {
        self.float = Some(icon.into());
        self
    }
    /// Sets the leading icon for the "Open in window" (detach) mode row.
    pub fn with_window(mut self, icon: impl Into<IconSource>) -> Self {
        self.window = Some(icon.into());
        self
    }
    pub(super) fn edge(&self, edge: ToolEdge) -> Option<&IconSource> {
        self.edges.get(edge).as_ref()
    }
    pub(super) fn mode(&self, mode: ToolWindowMode) -> Option<&IconSource> {
        match mode {
            ToolWindowMode::Docked => self.dock.as_ref(),
            ToolWindowMode::Floating => self.float.as_ref(),
            ToolWindowMode::Window => self.window.as_ref(),
        }
    }
}

/// One tool window of a [`ToolWindowLayout`]: a key, a title, an optional
/// icon, the edge and group it belongs to, and its content.
///
/// The key identifies the tool window for expansion, workspace persistence,
/// reveals and the [`ToolWindowController`]; the title and icon are
/// presentation. The content's own element key must not be `actions`, `options`,
/// `maximize` or `hide`, which the panel uses for its header.
#[must_use]
pub struct ToolWindow {
    window: Window,
    content: Element,
    actions: Option<Element>,
}
description_debug!(ToolWindow, key = |tool| tool.window.key.as_str());
impl ToolWindow {
    /// Creates a collapsed tool window on the left edge's start group.
    ///
    /// The title is a [`TextSource`]: fixed text, or a binding the stripe
    /// button, panel header, hide and options names, drag preview and
    /// inspection follow without describing the layout again; only its plain
    /// text is used. A tool window opening in its own native window takes the
    /// title's text at that moment, and the layout asks for the window to be
    /// retitled when the title changes later
    /// ([`EventContext::set_window_title`]).
    pub fn new(key: impl Into<String>, title: impl Into<TextSource>, content: Element) -> Self {
        let title_source = title.into();
        Self {
            window: Window {
                key: key.into(),
                title: title_source
                    .fixed()
                    .map(RichText::plain_text)
                    .unwrap_or_default(),
                title_source,
                icon: None,
                edge: ToolEdge::Left,
                group: StripeGroup::Start,
                expanded: false,
                incarnation: 0,
                extent: None,
                preview_extent: None,
                restored: None,
                described_extent: None,
                permissions: model::Permissions::of_window(),
                overlay: false,
                mode: ToolWindowMode::Docked,
                floating: None,
                preview_floating: None,
                restored_floating: None,
                cascade: None,
                placed: false,
                mode_chosen: false,
                focus_entered: false,
                described: model::Arrangement {
                    edge: ToolEdge::Left,
                    group: StripeGroup::Start,
                    overlay: false,
                    mode: ToolWindowMode::Docked,
                },
                described_index: 0,
            },
            content,
            actions: None,
        }
    }
    /// Whether the tool window starts in overlay mode: its expanded panel
    /// slides over the center instead of taking space from it, and hides
    /// when focus leaves it. Applies until the user, the application or a
    /// restore chooses a mode. The default is docked.
    pub fn overlay(mut self, overlay: bool) -> Self {
        self.window.overlay = overlay;
        self
    }
    /// Where the tool window starts to be presented when it expands: docked
    /// (the default), floating or in its own native window. Applies until
    /// the user, the application or a restore chooses a mode.
    pub fn mode(mut self, mode: ToolWindowMode) -> Self {
        self.window.mode = mode;
        self
    }
    /// Restricts whether the user may switch this tool window between docked
    /// and floating, and move or resize its floating frame. It combines with
    /// [`ToolWindowLayout::floatable`] and the stricter wins. The default
    /// allows.
    pub fn floatable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Float, permission);
        self
    }
    /// Restricts whether the user may open this tool window in its own native
    /// window and return it from there. It combines with
    /// [`ToolWindowLayout::detachable`] and the stricter wins. The default
    /// allows. It does not restrict the application: a description in window
    /// mode, or the controller, still opens the window.
    pub fn detachable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Detach, permission);
        self
    }
    /// Gives the panel's header a button, between its options menu and its hide
    /// button, that lets the tool window fill the layout for a while and then
    /// returns it to where it was; see **Maximizing** in [`ToolWindowLayout`].
    /// Off by default: without this call, or with `false`, there is no button.
    ///
    /// A bound permission disables the button while it reads false. It does not
    /// end a maximization, and the button then still restores the tool window.
    /// The last call applies, and [`ToolWindowLayout::locked`] denies it. The
    /// application's own calls to [`ToolWindowController::set_maximized`] are
    /// not restricted.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::windowing::*;
    /// use pert_ui::Viewport;
    /// use std::time::Duration;
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    /// let controller = ToolWindowController::new();
    /// let layout = ToolWindowLayout::new(Element::new("editor", Label::new("Main content")))
    ///     .window(
    ///         ToolWindow::new("log", "Log", Element::new("lines", Label::new("Started")))
    ///             .edge(ToolEdge::Bottom)
    ///             .expanded(true)
    ///             .maximizable(true),
    ///     )
    ///     .controller(&controller);
    /// let frame = ui.mount_tree(Element::new("frame", layout))?;
    /// ui.flush(Duration::ZERO)?;
    /// let log = ui.find_descendant(&frame, "log")?.ok_or(RuntimeError::Unmounted)?;
    /// let docked = ui.bounds(&log)?;
    ///
    /// // What the button does, from a command of the application.
    /// controller.set_maximized("log", true)?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(ui.bounds(&log)?, ui.bounds(&frame)?);
    /// controller.set_maximized("log", false)?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(ui.bounds(&log)?, docked);
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn maximizable(mut self, permission: impl Into<Permission>) -> Self {
        self.window.permissions.offer_maximize(permission);
        self
    }
    /// Restricts whether the user may move this tool window to another edge
    /// or stripe group, through its panel's options menu or by dragging its
    /// stripe button. It combines with [`ToolWindowLayout::movable`] and the
    /// stricter wins. The default allows.
    pub fn movable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Move, permission);
        self
    }
    /// Restricts whether the user may move this tool window to another
    /// position within its stripe group. It combines with
    /// [`ToolWindowLayout::reorderable`] and the stricter wins. The default
    /// allows.
    pub fn reorderable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Reorder, permission);
        self
    }
    /// Restricts whether the user may drag this tool window's stripe button.
    /// A drag also needs [`Self::movable`] to drop on another edge or group
    /// and [`Self::reorderable`] to drop elsewhere in its own group. It
    /// combines with [`ToolWindowLayout::draggable`] and the stricter wins.
    /// The default allows.
    pub fn draggable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Drag, permission);
        self
    }
    /// Restricts whether the user may switch this tool window between docked
    /// and overlay. It combines with [`ToolWindowLayout::overlayable`] and
    /// the stricter wins. The default allows.
    pub fn overlayable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Overlay, permission);
        self
    }
    /// Sets the icon its stripe button and panel header show. Without one,
    /// the stripe button shows the title.
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.window.icon = Some(icon.into());
        self
    }
    /// Places the tool window on an edge. The default is [`ToolEdge::Left`].
    pub fn edge(mut self, edge: ToolEdge) -> Self {
        self.window.edge = edge;
        self
    }
    /// Places the tool window's button in a stripe group. The default is
    /// [`StripeGroup::Start`].
    pub fn group(mut self, group: StripeGroup) -> Self {
        self.window.group = group;
        self
    }
    /// Whether the tool window starts expanded. Applies only when the tool
    /// window first mounts; when two tool windows of one edge group start
    /// expanded, the first in description order wins.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.window.expanded = expanded;
        self
    }
    /// The extent across its edge, in logical pixels, until the user resizes
    /// it. Without one, a panel takes a quarter of the layout's inner extent
    /// along that axis.
    pub fn extent(mut self, extent: Length) -> Self {
        self.window.described_extent = Some(extent.get());
        self
    }
    /// Content for the panel header, placed before the hide button, such as
    /// an application [`Menu`] or icon buttons. Its element key is the
    /// application's. The header uses [`Element::workspace_collision_slot`]
    /// to keep unique revision-2 addresses. If the body and header would
    /// both address `files/filter`, the body keeps it and the header uses
    /// `files/actions/filter`. This applies per address, including nested
    /// controls. Explicit slots and unique descendants keep their paths.
    /// Mount competing controls together. If the application changes which
    /// addresses overlap, migrate those preferences before restoring.
    pub fn actions(mut self, actions: Element) -> Self {
        self.actions = Some(actions);
        self
    }
    /// Restricts whether the user may resize this tool window's panel. It
    /// combines with the layout's [`ToolWindowLayout::resizable`] and the
    /// stricter wins; calls combine the same way. The default allows.
    pub fn resizable(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Resize, permission);
        self
    }
    /// Restricts whether the user may expand and collapse this tool window,
    /// through its stripe button and its panel's hide button. It combines
    /// with the layout's [`ToolWindowLayout::toggles`] and the stricter wins.
    /// The application's own changes, through [`ToolWindowController`], a
    /// reveal or a workspace restore, are not restricted. The default allows.
    pub fn toggles(mut self, permission: impl Into<Permission>) -> Self {
        self.window
            .permissions
            .restrict(Capability::Toggle, permission);
        self
    }
}
