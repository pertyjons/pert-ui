//! The state a tool window layout shares with its stripes, panels and
//! dividers: which tool windows exist, which are expanded, their sizes and
//! the changes not yet reported.
use super::{
    EdgeMode, StripeGroup, ToolEdge, ToolWindowChange, ToolWindowChangeKind, ToolWindowMode,
    ToolWindowOptionIcons,
};
use crate::{
    shared::{
        adopt::{adopt, adopt_source},
        change_queue::ChangeQueue,
    },
    *,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

/// A value per edge, addressed by [`ToolEdge`] rather than by position.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct PerEdge<T> {
    pub(super) left: T,
    pub(super) right: T,
    pub(super) top: T,
    pub(super) bottom: T,
}
impl<T> PerEdge<T> {
    pub(super) fn get(&self, edge: ToolEdge) -> &T {
        match edge {
            ToolEdge::Left => &self.left,
            ToolEdge::Right => &self.right,
            ToolEdge::Top => &self.top,
            ToolEdge::Bottom => &self.bottom,
        }
    }
    pub(super) fn get_mut(&mut self, edge: ToolEdge) -> &mut T {
        match edge {
            ToolEdge::Left => &mut self.left,
            ToolEdge::Right => &mut self.right,
            ToolEdge::Top => &mut self.top,
            ToolEdge::Bottom => &mut self.bottom,
        }
    }
}

/// Which of an edge's dividers: the one between its docked panels and the
/// center, the one along its overlay panels, or the one between the panels
/// of its two groups.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DividerKind {
    Docked,
    Overlay,
    Split,
}
impl DividerKind {
    pub(super) const ALL: [Self; 3] = [Self::Docked, Self::Overlay, Self::Split];
}

/// A value per divider of one edge, addressed by [`DividerKind`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PerDivider<T> {
    docked: T,
    overlay: T,
    split: T,
}
impl<T> PerDivider<T> {
    pub(super) fn get(&self, kind: DividerKind) -> &T {
        match kind {
            DividerKind::Docked => &self.docked,
            DividerKind::Overlay => &self.overlay,
            DividerKind::Split => &self.split,
        }
    }
    pub(super) fn get_mut(&mut self, kind: DividerKind) -> &mut T {
        match kind {
            DividerKind::Docked => &mut self.docked,
            DividerKind::Overlay => &mut self.overlay,
            DividerKind::Split => &mut self.split,
        }
    }
}

/// The share of an edge its start group's panel takes while both groups are
/// expanded there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GroupSplit {
    pub(super) share: NormalizedValue,
    /// The document number a restore applied, captured again unchanged while
    /// the share is the one it produced.
    pub(super) restored: Option<f64>,
}

/// Where a tool window is shown: its edge and stripe group, and how its
/// expanded panel is presented.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Arrangement {
    pub(super) edge: ToolEdge,
    pub(super) group: StripeGroup,
    pub(super) overlay: bool,
    pub(super) mode: ToolWindowMode,
}

/// A tool window a resize started on, and the layer its panel was in. A resize
/// ends, instead of changing target, when those on its edge are others.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ResizeTarget {
    key: String,
    incarnation: u64,
    overlay: bool,
}

/// Something the user may be allowed to do with a tool window. The layout
/// and each tool window hold a permission per capability, and the stricter
/// of the two wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Capability {
    /// Resize its panel by the edge's dividers.
    Resize,
    /// Expand and collapse it.
    Toggle,
    /// Move it to another edge or stripe group.
    Move,
    /// Move it within its stripe group.
    Reorder,
    /// Drag its stripe button.
    Drag,
    /// Switch it between docked and overlay.
    Overlay,
    /// Switch it between docked and floating, and move or resize its frame.
    Float,
    /// Open it in its own native window and return it from there.
    Detach,
    /// Maximize it over the layout. The only one a tool window must ask for.
    Maximize,
}
impl Capability {
    pub(super) const ALL: [Self; 9] = [
        Self::Resize,
        Self::Toggle,
        Self::Move,
        Self::Reorder,
        Self::Drag,
        Self::Overlay,
        Self::Float,
        Self::Detach,
        Self::Maximize,
    ];
    /// Those the options menu has rows for.
    pub(super) const OPTIONS: [Self; 5] = [
        Self::Move,
        Self::Reorder,
        Self::Overlay,
        Self::Float,
        Self::Detach,
    ];
}
impl ToolWindowMode {
    /// What the user must be allowed to do to enter or leave this mode.
    pub(super) const fn capability(self) -> Option<Capability> {
        match self {
            Self::Docked => None,
            Self::Floating => Some(Capability::Float),
            Self::Window => Some(Capability::Detach),
        }
    }
}

/// A permission per [`Capability`], addressed by the capability rather than
/// by a field name, so every capability has exactly one.
pub(super) struct Permissions {
    resize: Permission,
    toggle: Permission,
    moves: Permission,
    reorder: Permission,
    drag: Permission,
    overlay: Permission,
    float: Permission,
    detach: Permission,
    maximize: Permission,
}
impl Permissions {
    /// Every capability allowed.
    pub(super) fn allowed() -> Self {
        Self {
            resize: Permission::allowed(),
            toggle: Permission::allowed(),
            moves: Permission::allowed(),
            reorder: Permission::allowed(),
            drag: Permission::allowed(),
            overlay: Permission::allowed(),
            float: Permission::allowed(),
            detach: Permission::allowed(),
            maximize: Permission::allowed(),
        }
    }
    /// Those a tool window starts with: every capability but maximizing, which
    /// its description turns on with [`Self::offer_maximize`].
    pub(super) fn of_window() -> Self {
        Self {
            maximize: Permission::denied(),
            ..Self::allowed()
        }
    }
    /// Sets the permission to maximize, instead of combining with the denial a
    /// tool window starts with.
    pub(super) fn offer_maximize(&mut self, permission: impl Into<Permission>) {
        self.maximize = permission.into();
    }
    pub(super) fn get(&self, capability: Capability) -> &Permission {
        match capability {
            Capability::Resize => &self.resize,
            Capability::Toggle => &self.toggle,
            Capability::Move => &self.moves,
            Capability::Reorder => &self.reorder,
            Capability::Drag => &self.drag,
            Capability::Overlay => &self.overlay,
            Capability::Float => &self.float,
            Capability::Detach => &self.detach,
            Capability::Maximize => &self.maximize,
        }
    }
    /// Combines `permission` into the capability's, the stricter winning.
    pub(super) fn restrict(&mut self, capability: Capability, permission: impl Into<Permission>) {
        let slot = match capability {
            Capability::Resize => &mut self.resize,
            Capability::Toggle => &mut self.toggle,
            Capability::Move => &mut self.moves,
            Capability::Reorder => &mut self.reorder,
            Capability::Drag => &mut self.drag,
            Capability::Overlay => &mut self.overlay,
            Capability::Float => &mut self.float,
            Capability::Detach => &mut self.detach,
            Capability::Maximize => &mut self.maximize,
        };
        *slot = slot.clone().and(permission);
    }
}

/// One registered tool window as the layout keeps it.
pub(super) struct Window {
    pub(super) key: String,
    /// The described title.
    pub(super) title_source: TextSource,
    /// The title's current plain text: the fixed title, or the binding's text
    /// as the layout or a stripe last read it.
    pub(super) title: String,
    pub(super) icon: Option<IconSource>,
    pub(super) edge: ToolEdge,
    pub(super) group: StripeGroup,
    pub(super) expanded: bool,
    /// Unique incarnation within its layout, preserved across same-key
    /// reconciliation and fresh when removed and recreated.
    pub(super) incarnation: u64,
    /// The extent across the edge the user dragged or a restore applied; the
    /// described or default extent applies while it is `None`.
    pub(super) extent: Option<f32>,
    /// Live uncommitted extent preview while a divider gesture is active.
    pub(super) preview_extent: Option<f32>,
    /// The document number a restore applied, captured again unchanged while
    /// `extent` still holds the value it produced.
    pub(super) restored: Option<(f32, f64)>,
    /// The extent the description asked for, if any.
    pub(super) described_extent: Option<f32>,
    /// What the user may do, by capability.
    pub(super) permissions: Permissions,
    /// Whether the expanded panel slides over the center instead of taking
    /// space from it, and hides when focus leaves it. Applies while docked.
    pub(super) overlay: bool,
    /// Where the expanded tool window is presented: docked at its edge,
    /// floating over the layout, or in its own native window.
    pub(super) mode: ToolWindowMode,
    /// The floating frame's position and size in the layout's coordinates,
    /// once the user, the application or a restore set it; a default frame
    /// applies while it is `None`.
    pub(super) floating: Option<Rect>,
    /// Live uncommitted floating frame preview while a frame gesture is active.
    pub(super) preview_floating: Option<Rect>,
    /// The document numbers a restore applied, captured again unchanged
    /// while `floating` still holds the frame they produced.
    pub(super) restored_floating: Option<(Rect, [f64; 4])>,
    /// Which step of the cascade this tool window's default floating frame
    /// takes while it is shown floating without a frame of its own: the
    /// lowest step no other such frame held when it appeared. Kept while it
    /// floats, so the frame does not jump when another one goes away.
    pub(super) cascade: Option<u32>,
    /// Whether the user, the application or a restore moved the tool window
    /// to its edge and group; until then it follows its description.
    pub(super) placed: bool,
    /// Whether the user, the application or a restore chose its mode; until
    /// then it follows its description.
    pub(super) mode_chosen: bool,
    /// Whether focus entered its panel since it last expanded or changed mode:
    /// only then does an overlay panel hide when focus leaves.
    pub(super) focus_entered: bool,
    /// The arrangement and the position the description gave; a restore
    /// returns to them for what its document leaves out.
    pub(super) described: Arrangement,
    pub(super) described_index: usize,
}

impl Window {
    /// Whether its panel takes part in its edge: expanded, docked or as an
    /// overlay.
    pub(super) fn is_at_edge(&self) -> bool {
        self.expanded && self.mode == ToolWindowMode::Docked
    }
    pub(super) fn arrangement(&self) -> Arrangement {
        Arrangement {
            edge: self.edge,
            group: self.group,
            overlay: self.overlay,
            mode: self.mode,
        }
    }
    /// Takes over an arrangement. `focused` is whether focus is in its panel now.
    /// A new mode forgets earlier visits: an overlay hides only when focus leaves
    /// it, not because focus once was in the panel it was before.
    pub(super) fn arrange(&mut self, arrangement: Arrangement, focused: bool) {
        if (self.overlay, self.mode) != (arrangement.overlay, arrangement.mode) {
            self.focus_entered = focused;
        }
        self.edge = arrangement.edge;
        self.group = arrangement.group;
        self.overlay = arrangement.overlay;
        self.mode = arrangement.mode;
    }
    /// The extent its panel asks for, or `None` for the default share.
    pub(super) fn wanted_extent(&self) -> Option<f32> {
        self.preview_extent
            .or(self.extent)
            .or(self.described_extent)
    }
    /// The floating frame it asks for, or `None` for a default one.
    pub(super) fn wanted_frame(&self) -> Option<Rect> {
        self.preview_floating.or(self.floating)
    }
    /// Takes over a new description of the same tool window. What the user,
    /// the application or a restore chose stays, a place as long as its edge
    /// holds panels, and so do its size, frame and expansion.
    pub(super) fn describe(&mut self, next: Self, edges: &PerEdge<EdgeMode>, focused: bool) {
        // The same binding keeps the title it read.
        if adopt_source(&mut self.title_source, next.title_source) {
            self.title = next.title;
        }
        self.icon = next.icon;
        self.permissions = next.permissions;
        self.described_extent = next.described_extent;
        self.described = next.described;
        self.described_index = next.described_index;
        self.placed &= *edges.get(self.edge) != EdgeMode::None;
        let mut arrangement = next.described;
        if self.placed {
            (arrangement.edge, arrangement.group) = (self.edge, self.group);
        }
        if self.mode_chosen {
            (arrangement.overlay, arrangement.mode) = (self.overlay, self.mode);
        }
        self.arrange(arrangement, focused);
    }
}

/// The arranged extent of what one of an edge's dividers resizes: its panels
/// across the edge, or the start panel's length along it for the split.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ResizeGeometry {
    pub(super) extent: f32,
    /// The range the divider may move it in.
    pub(super) minimum: f32,
    pub(super) maximum: f32,
    /// The length the extent is a part of.
    pub(super) room: f32,
}

/// Everything the layout and its parts share. Only ever borrowed briefly and
/// never across a call into application code.
pub(super) struct Model {
    pub(super) windows: Vec<Window>,
    /// The tool window that fills the layout for now, and is all that shows of
    /// it. Expanded, and never one in window mode.
    pub(super) maximized: Option<String>,
    pub(super) edges: PerEdge<EdgeMode>,
    /// Optional configured minimum extents for the center along each axis.
    pub(super) center_min_width: Option<Length>,
    pub(super) center_min_height: Option<Length>,
    /// What the user may do, by capability.
    pub(super) permissions: Permissions,
    /// Optional host-supplied icons for built-in panel and stripe menu rows.
    pub(super) option_icons: ToolWindowOptionIcons,
    /// The native windows presenting detached panels, by tool window key, as
    /// the layout last saw its children.
    pub(super) detached: BTreeMap<String, NativeWindowId>,
    /// The window the layout last asked for a detach from: its own. A panel
    /// whose detach is not yet seen by the layout tells by it whether it has
    /// already left.
    pub(super) home: Option<NativeWindowId>,
    /// What each detached panel's window shows, so a changed tool window
    /// title retitles it.
    pub(super) window_titles: crate::windows::titles::WindowTitles,
    /// Monotonic counter assigning incarnations to newly added tool windows.
    pub(super) next_incarnation: u64,
    /// Detach requests not yet presented, by tool window key.
    pub(super) detaching: BTreeMap<String, PresentationReceipt>,
    /// Detached panels that asked their window to return, with the request's
    /// receipt; cleared when it has returned or failed.
    pub(super) redocking: BTreeMap<String, PresentationReceipt>,
    /// Each panel's notifier, so a detached panel hears that it must return.
    pub(super) panel_notifiers: BTreeMap<String, Notifier>,
    /// Coalesces idempotent detached-panel wakeups until delivery or removal.
    pub(super) panel_pending: BTreeSet<String>,
    /// Whether the order of tool windows was changed after the description,
    /// by the user, the application or a restore; until then the
    /// description's order applies.
    pub(super) reordered: bool,
    /// Whether one of this layout's stripes holds focus. An overlay panel
    /// stays open while focus moves from it to a stripe, whose button then
    /// decides; it hides when focus is in neither.
    pub(super) stripe_focus: bool,
    pub(super) names: bool,
    /// The application's binding for `names`, when it owns the setting.
    pub(super) names_binding: Option<Signal<bool>>,
    /// The edge whose overlay resize handle, or split divider between two
    /// overlays, holds focus: that edge's overlays stay open then, as all do
    /// for a stripe.
    pub(super) handle_focus: Option<ToolEdge>,
    /// What each divider resizes, as arranged; `None` while it has nothing to
    /// resize.
    pub(super) geometry: PerEdge<PerDivider<Option<ResizeGeometry>>>,
    /// The start group's share per edge that the user, the application or a
    /// restore chose; the described default (or equal split) applies while it
    /// is `None`.
    pub(super) split: PerEdge<Option<GroupSplit>>,
    /// The start group's default share per edge from the layout description.
    pub(super) described_split: PerEdge<Option<NormalizedValue>>,
    /// Live uncommitted split share preview while a split divider gesture is
    /// active.
    pub(super) preview_split: PerEdge<Option<NormalizedValue>>,
    /// Changes not yet delivered to `on_change`.
    pub(super) deliveries: ChangeQueue<ToolWindowChange>,
    /// Whether the layout and its parts must follow the model at the next
    /// delivery.
    pub(super) presentation_dirty: bool,
    /// The tool window whose panel holds focus, as its panel last heard.
    pub(super) focused_panel: Option<String>,
    /// Whether focus must return to the center at the next delivery, because
    /// the tool window that held it collapsed.
    pub(super) return_focus: bool,
    /// Whether each divider is being dragged or resized with held keys.
    pub(super) resizing: PerEdge<PerDivider<bool>>,
    pub(super) floating_interactions: BTreeSet<String>,
    /// Incremented at each delivery so the stripes and panels repaint.
    pub(super) revision: Option<Signal<u64>>,
    pub(super) center: Option<WidgetId>,
    pub(super) panels: BTreeMap<String, WidgetId>,
}
impl Model {
    pub(super) fn new() -> Self {
        Self {
            windows: Vec::new(),
            maximized: None,
            edges: PerEdge::default(),
            center_min_width: None,
            center_min_height: None,
            permissions: Permissions::allowed(),
            option_icons: ToolWindowOptionIcons::default(),
            detached: BTreeMap::new(),
            home: None,
            window_titles: crate::windows::titles::WindowTitles::default(),
            next_incarnation: 1,
            detaching: BTreeMap::new(),
            redocking: BTreeMap::new(),
            panel_notifiers: BTreeMap::new(),
            panel_pending: BTreeSet::new(),
            reordered: false,
            stripe_focus: false,
            names: false,
            names_binding: None,
            handle_focus: None,
            geometry: PerEdge::default(),
            split: PerEdge::default(),
            described_split: PerEdge::default(),
            preview_split: PerEdge::default(),
            deliveries: ChangeQueue::default(),
            presentation_dirty: false,
            focused_panel: None,
            return_focus: false,
            resizing: PerEdge::default(),
            floating_interactions: BTreeSet::new(),
            revision: None,
            center: None,
            panels: BTreeMap::new(),
        }
    }
    /// Takes over the new description `next` of the same layout: its settings,
    /// and its tool windows, of which those that stay keep what was chosen.
    pub(super) fn describe(&mut self, next: Self) {
        // The maximized tool window, when it has the button.
        let offered = self
            .maximized
            .clone()
            .filter(|key| self.offers_maximize(key));
        self.describe_windows(next.windows, &next.edges);
        self.edges = next.edges;
        self.center_min_width = next.center_min_width;
        self.center_min_height = next.center_min_height;
        self.described_split = next.described_split;
        self.permissions = next.permissions;
        self.option_icons = next.option_icons;
        // A maximized tool window that is gone or in window mode now, or
        // whose button the description took away, fills the layout no more.
        let withdrawn = offered.is_some_and(|key| !self.offers_maximize(&key));
        let unable = self
            .maximized
            .as_deref()
            .is_some_and(|key| !self.can_maximize(key));
        if withdrawn || unable {
            self.end_maximized(ChangeOrigin::Redescription);
        }
        // A removed tool window leaves nothing for one that later has its key.
        let keys: BTreeSet<&String> = self.windows.iter().map(|window| &window.key).collect();
        self.panels.retain(|key, _| keys.contains(key));
        self.detaching.retain(|key, _| keys.contains(key));
        self.redocking.retain(|key, _| keys.contains(key));
        for key in self.surplus_in_groups() {
            self.set_expanded(&key, false, ChangeOrigin::Redescription);
        }
    }
    /// Takes over the described tool windows `next`, on a layout whose edges
    /// hold `edges`. Those that stay keep their state and incarnation.
    fn describe_windows(&mut self, next: Vec<Window>, edges: &PerEdge<EdgeMode>) {
        let mut previous = std::mem::take(&mut self.windows);
        let order: Vec<String> = previous.iter().map(|old| old.key.clone()).collect();
        let mut windows = Vec::with_capacity(next.len());
        for mut window in next {
            match previous.iter().position(|old| old.key == window.key) {
                Some(old) => {
                    let mut old = previous.swap_remove(old);
                    let focused = self.has_focus(&old.key);
                    old.describe(window, edges, focused);
                    windows.push(old);
                }
                None => {
                    window.incarnation = self.alloc_incarnation();
                    windows.push(window);
                }
            }
        }
        self.windows = if self.reordered {
            in_chosen_order(windows, &order)
        } else {
            windows
        };
    }
    /// The docked tool windows that are expanded beside another one in their edge
    /// group, which shows only the first in the layout's order.
    fn surplus_in_groups(&self) -> Vec<String> {
        let mut shown = BTreeSet::new();
        self.windows
            .iter()
            .filter(|window| window.is_at_edge() && !shown.insert((window.edge, window.group)))
            .map(|window| window.key.clone())
            .collect()
    }
    /// Lets each edge group of a new description start with one expanded tool
    /// window, which is no change to report.
    pub(super) fn start_groups(&mut self) {
        for key in self.surplus_in_groups() {
            if let Some(window) = self.window_mut(&key) {
                window.expanded = false;
            }
        }
    }
    pub(super) fn window(&self, key: &str) -> Option<&Window> {
        self.windows.iter().find(|window| window.key == key)
    }
    /// Whether focus is in the panel of the tool window `key`.
    pub(super) fn has_focus(&self, key: &str) -> bool {
        self.focused_panel.as_deref() == Some(key)
    }
    pub(super) fn window_mut(&mut self, key: &str) -> Option<&mut Window> {
        self.windows.iter_mut().find(|window| window.key == key)
    }
    /// The tool window an earlier event was about, unless another one has taken
    /// its key since.
    pub(super) fn same_window(&self, key: &str, incarnation: u64) -> Option<&Window> {
        self.window(key)
            .filter(|window| window.incarnation == incarnation)
    }
    /// The tool window an application's call names.
    ///
    /// # Errors
    /// Returns [`LayoutError::UnknownKey`] for a key the layout does not have.
    pub(super) fn known(&self, key: &str) -> Result<&Window, RuntimeError> {
        self.window(key)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()).into())
    }
    pub(super) fn is_expanded(&self, key: &str) -> bool {
        self.window(key).is_some_and(|window| window.expanded)
    }
    pub(super) fn is_maximized(&self, key: &str) -> bool {
        self.maximized.as_deref() == Some(key)
    }
    /// Whether this tool window can fill the layout: it is one of the layout's
    /// and not in window mode.
    pub(super) fn can_maximize(&self, key: &str) -> bool {
        self.window(key)
            .is_some_and(|window| window.mode != ToolWindowMode::Window)
    }
    /// Whether this tool window is presented as a floating frame: one that is
    /// maximized is presented as a docked panel.
    pub(super) fn floats(&self, key: &str) -> bool {
        self.window(key)
            .is_some_and(|window| window.mode == ToolWindowMode::Floating)
            && !self.is_maximized(key)
    }
    /// Whether the user may be able to maximize this tool window: its header
    /// then has the button.
    pub(super) fn offers_maximize(&self, key: &str) -> bool {
        self.permission(key, Capability::Maximize).fixed() != Some(false)
    }
    /// The set of tool window keys currently expanded in this layout.
    pub(super) fn expanded_keys(&self) -> BTreeSet<String> {
        self.windows
            .iter()
            .filter(|window| window.expanded)
            .map(|window| window.key.clone())
            .collect()
    }
    /// The tool windows of `edge` that are `shown` there, start group first and
    /// each group in stripe order.
    pub(super) fn windows_on(
        &self,
        edge: ToolEdge,
        shown: impl Fn(&Window) -> bool,
    ) -> Vec<&Window> {
        let mut windows: Vec<_> = self
            .windows
            .iter()
            .filter(|window| window.edge == edge && shown(window))
            .collect();
        windows.sort_by_key(|window| window.group);
        windows
    }
    /// The tool windows expanded in one layer of an edge, start group first:
    /// the docked ones take space from the center, the overlays lie over it.
    pub(super) fn open_on(&self, edge: ToolEdge, overlay: bool) -> Vec<&Window> {
        self.windows_on(edge, |window| {
            window.is_at_edge() && window.overlay == overlay
        })
    }
    /// The position of `window` in its edge group, and how many share the group.
    pub(super) fn place_in_group(&self, window: &Window) -> (usize, usize) {
        let peers = self
            .windows
            .iter()
            .filter(|other| other.edge == window.edge && other.group == window.group);
        let before = peers.clone().take_while(|other| other.key != window.key);
        (before.count(), peers.count())
    }
    /// Whether the user may do this with a tool window: the layout's and its own
    /// permission, of which the stricter wins.
    pub(super) fn permission(&self, key: &str, capability: Capability) -> Permission {
        self.window(key).map_or_else(Permission::denied, |window| {
            self.permissions
                .get(capability)
                .clone()
                .and(window.permissions.get(capability).clone())
        })
    }
    /// Whether the user may switch this tool window to `mode` from its
    /// current mode: leaving or entering floating needs the float
    /// permission, leaving or entering a native window the detach permission.
    pub(super) fn mode_permission(&self, key: &str, mode: ToolWindowMode) -> Permission {
        let Some(window) = self.window(key) else {
            return Permission::denied();
        };
        [window.mode, mode]
            .into_iter()
            .filter_map(ToolWindowMode::capability)
            .fold(Permission::allowed(), |permission, capability| {
                permission.and(self.permission(key, capability))
            })
    }
    /// Whether this tool window has an options menu at all: not when the
    /// user may never move, reorder or switch it.
    pub(super) fn has_options(&self, key: &str) -> bool {
        Capability::OPTIONS
            .into_iter()
            .any(|capability| self.permission(key, capability).fixed() != Some(false))
    }
    /// The two panels a split divider lies between: the edge's docked pair,
    /// or its overlay pair. A docked panel beside an overlay is no pair.
    pub(super) fn pair_on(&self, edge: ToolEdge) -> Option<Vec<&Window>> {
        [false, true]
            .into_iter()
            .map(|overlay| self.open_on(edge, overlay))
            .find(|open| open.len() == 2)
    }
    /// The tool windows one of an edge's dividers resizes.
    pub(super) fn resized_by(&self, edge: ToolEdge, kind: DividerKind) -> Vec<&Window> {
        match kind {
            DividerKind::Docked => self.open_on(edge, false),
            DividerKind::Overlay => self.open_on(edge, true),
            DividerKind::Split => self.pair_on(edge).unwrap_or_default(),
        }
    }
    pub(super) fn resize_targets(&self, edge: ToolEdge, kind: DividerKind) -> Vec<ResizeTarget> {
        self.resized_by(edge, kind)
            .into_iter()
            .map(|window| ResizeTarget {
                key: window.key.clone(),
                incarnation: window.incarnation,
                overlay: window.overlay,
            })
            .collect()
    }
    /// Whether the user may move one of an edge's dividers: the layout and
    /// every tool window it resizes allow.
    pub(super) fn resize_permission(&self, edge: ToolEdge, kind: DividerKind) -> Permission {
        self.resized_by(edge, kind).into_iter().fold(
            self.permissions.get(Capability::Resize).clone(),
            |permission, window| permission.and(window.permissions.get(Capability::Resize).clone()),
        )
    }
    /// Whether any divider is being dragged or resized with held keys.
    pub(super) fn any_resizing(&self) -> bool {
        ToolEdge::ALL.into_iter().any(|edge| {
            let resizing = self.resizing.get(edge);
            DividerKind::ALL.into_iter().any(|kind| *resizing.get(kind))
        })
    }
    /// The share an edge's split reports: the chosen one, `None` for the
    /// equal default.
    pub(super) fn split_share(&self, edge: ToolEdge) -> Option<NormalizedValue> {
        self.split.get(edge).map(|split| split.share)
    }
    /// Records the changed split of `edge` on the tool windows expanded and
    /// docked or overlaid there; with none, nothing is reported.
    pub(super) fn record_split(&mut self, edge: ToolEdge, origin: ChangeOrigin) {
        let keys: Vec<String> = self
            .windows
            .iter()
            .filter(|window| window.edge == edge && window.is_at_edge())
            .map(|window| window.key.clone())
            .collect();
        for key in keys {
            self.record(&key, ToolWindowChangeKind::Geometry, origin);
        }
    }
    /// Collapses the other docked tool windows expanded in `group` of
    /// `edge`, which `key` is about to share: a group shows one.
    fn collapse_group_peers(
        &mut self,
        key: &str,
        edge: ToolEdge,
        group: StripeGroup,
        origin: ChangeOrigin,
    ) {
        let others: Vec<String> = self
            .windows
            .iter()
            .filter(|other| {
                other.key != key && other.edge == edge && other.group == group && other.is_at_edge()
            })
            .map(|other| other.key.clone())
            .collect();
        for other in others {
            self.apply(&other, false, origin);
        }
    }
    /// Expands or collapses a tool window. Expanding collapses the other tool
    /// window expanded in the same edge group. Records every change for
    /// `on_change` and asks for delivery; returns whether anything changed.
    pub(super) fn set_expanded(&mut self, key: &str, expanded: bool, origin: ChangeOrigin) -> bool {
        let Some(window) = self.window(key) else {
            return false;
        };
        if window.expanded == expanded {
            return false;
        }
        let (edge, group, docked) = (
            window.edge,
            window.group,
            window.mode == ToolWindowMode::Docked,
        );
        if expanded || self.is_maximized(key) {
            self.end_maximized(origin);
        }
        if expanded && docked {
            self.collapse_group_peers(key, edge, group, origin);
        }
        self.apply(key, expanded, origin);
        self.request();
        true
    }
    /// Lets a tool window fill the layout, expanding it when it is collapsed,
    /// or shows the layout as it was. One in window mode cannot. Returns
    /// whether anything changed.
    pub(super) fn set_maximized(
        &mut self,
        key: &str,
        maximized: bool,
        origin: ChangeOrigin,
    ) -> bool {
        if self.is_maximized(key) == maximized {
            return false;
        }
        if !maximized {
            return self.end_maximized(origin);
        }
        if !self.can_maximize(key) {
            return false;
        }
        self.end_maximized(origin);
        self.set_expanded(key, true, origin);
        self.maximized = Some(key.to_owned());
        self.record(key, ToolWindowChangeKind::Maximization, origin);
        self.request();
        true
    }
    /// Shows the layout as it was before a tool window was maximized. Returns
    /// whether one was.
    pub(super) fn end_maximized(&mut self, origin: ChangeOrigin) -> bool {
        let Some(key) = self.maximized.take() else {
            return false;
        };
        // The overlays show again as they were, wherever focus went meanwhile:
        // only focus that enters one from now on hides it when it leaves.
        for window in &mut self.windows {
            window.focus_entered = self.focused_panel.as_deref() == Some(window.key.as_str());
        }
        self.record(&key, ToolWindowChangeKind::Maximization, origin);
        self.request();
        true
    }
    /// Ends a maximization, which would hide where the tool window `key` is about
    /// to be shown, when that one is expanded. Called before it changes, so that
    /// the report has it where it was.
    fn uncover(&mut self, key: &str, origin: ChangeOrigin) {
        if self.is_expanded(key) {
            self.end_maximized(origin);
        }
    }
    fn apply(&mut self, key: &str, expanded: bool, origin: ChangeOrigin) {
        if let Some(window) = self.window_mut(key) {
            window.expanded = expanded;
            window.focus_entered = false;
        }
        if !expanded && self.has_focus(key) {
            self.return_focus = true;
        }
        self.record(key, ToolWindowChangeKind::Expansion, origin);
    }
    /// Records a change of `key` for `on_change`, with its current state.
    pub(super) fn record(&mut self, key: &str, kind: ToolWindowChangeKind, origin: ChangeOrigin) {
        let Some(window) = self.window(key) else {
            return;
        };
        let expansion = if window.expanded {
            super::Expansion::Expanded
        } else {
            super::Expansion::Collapsed
        };
        let change = ToolWindowChange::new(key.to_owned(), expansion, origin)
            .with_kind(kind)
            .with_placement(window.edge, window.group)
            .with_overlay(window.overlay)
            .with_mode(window.mode)
            .with_maximized(self.is_maximized(key))
            .with_geometry(window.extent, window.floating)
            .with_group_split(self.split_share(window.edge));
        self.presentation_dirty = true;
        if kind == ToolWindowChangeKind::Geometry {
            // One delivery per tool window's geometry: the last value and
            // origin replace a change not yet delivered.
            self.deliveries.record_over(change, |queued| {
                queued.key == key && queued.kind == ToolWindowChangeKind::Geometry
            });
        } else {
            self.deliveries.record(change);
        }
    }
    /// Moves a tool window to `edge` and `group` at `index` among that
    /// group's other tool windows (`None` or past the end appends). An
    /// expanded tool window stays expanded and collapses the one expanded in
    /// its new group. Returns whether anything changed; the caller has
    /// checked that `edge` holds panels.
    pub(super) fn move_window(
        &mut self,
        key: &str,
        edge: ToolEdge,
        group: StripeGroup,
        index: Option<usize>,
        origin: ChangeOrigin,
    ) -> bool {
        let Some(from) = self.windows.iter().position(|window| window.key == key) else {
            return false;
        };
        let window = &self.windows[from];
        let moved = (window.edge, window.group) != (edge, group);
        let at_edge = window.is_at_edge();
        let (position, count) = self.place_in_group(window);
        if !moved && position == index.unwrap_or(count).min(count - 1) {
            return false;
        }
        self.uncover(key, origin);
        let mut window = self.windows.remove(from);
        window.edge = edge;
        window.group = group;
        window.placed |= moved;
        // Before the `index`-th remaining member of the target group, or
        // after its last member; every other tool window keeps its order.
        let members: Vec<usize> = self
            .windows
            .iter()
            .enumerate()
            .filter(|(_, other)| other.edge == edge && other.group == group)
            .map(|(position, _)| position)
            .collect();
        let at = match index {
            Some(index) if index < members.len() => members[index],
            _ => members.last().map_or(self.windows.len(), |last| last + 1),
        };
        self.windows.insert(at, window);
        self.reordered = true;
        if moved && at_edge {
            self.collapse_group_peers(key, edge, group, origin);
        }
        self.record(key, ToolWindowChangeKind::Placement, origin);
        self.request();
        true
    }
    /// Hides every expanded overlay tool window that focus entered and that
    /// holds focus no longer, unless focus is on one of the layout's stripes.
    /// Called at each delivery.
    pub(super) fn hide_left_overlays(&mut self) {
        // While one is maximized no overlay is left: they all show again as
        // they were when it ends.
        if self.stripe_focus || self.maximized.is_some() {
            return;
        }
        // Focus on an edge's own overlay handle or overlay split, or a
        // resize of either in progress, is not focus leaving that edge's
        // overlays; the overlays of other edges hide as usual.
        let held = |edge: ToolEdge| {
            let resizing = self.resizing.get(edge);
            self.handle_focus == Some(edge)
                || *resizing.get(DividerKind::Overlay)
                || *resizing.get(DividerKind::Split)
        };
        let left: Vec<String> = self
            .windows
            .iter()
            .filter(|window| {
                window.overlay
                    && window.is_at_edge()
                    && window.focus_entered
                    && !self.has_focus(&window.key)
                    && !held(window.edge)
            })
            .map(|window| window.key.clone())
            .collect();
        for key in left {
            self.set_expanded(&key, false, ChangeOrigin::User);
        }
    }
    /// Switches a tool window between docked and overlay. Returns whether
    /// anything changed.
    pub(super) fn set_overlay(&mut self, key: &str, overlay: bool, origin: ChangeOrigin) -> bool {
        if self
            .window(key)
            .is_none_or(|window| window.overlay == overlay)
        {
            return false;
        }
        self.uncover(key, origin);
        let focused = self.has_focus(key);
        if let Some(window) = self.window_mut(key) {
            let next = Arrangement {
                overlay,
                ..window.arrangement()
            };
            window.arrange(next, focused);
            window.mode_chosen = true;
        }
        self.record(key, ToolWindowChangeKind::Mode, origin);
        self.request();
        true
    }
    /// Switches a tool window between docked, floating and its own window.
    /// A tool window that becomes docked while expanded collapses the one
    /// expanded in its edge group. Returns whether anything changed.
    pub(super) fn set_mode(
        &mut self,
        key: &str,
        mode: ToolWindowMode,
        origin: ChangeOrigin,
    ) -> bool {
        if self.window(key).is_none_or(|window| window.mode == mode) {
            return false;
        }
        self.uncover(key, origin);
        let focused = self.has_focus(key);
        let Some(window) = self.window_mut(key) else {
            return false;
        };
        let next = Arrangement {
            mode,
            ..window.arrangement()
        };
        window.arrange(next, focused);
        window.mode_chosen = true;
        let (edge, group, expanded) = (window.edge, window.group, window.expanded);
        if mode == ToolWindowMode::Docked && expanded {
            self.collapse_group_peers(key, edge, group, origin);
        }
        self.record(key, ToolWindowChangeKind::Mode, origin);
        self.request();
        true
    }
    /// Allocates a fresh incarnation ID for a newly added tool window.
    pub(super) fn alloc_incarnation(&mut self) -> u64 {
        let id = self.next_incarnation;
        self.next_incarnation = self.next_incarnation.saturating_add(1);
        id
    }
    /// The windows of `targets` that are still there.
    fn targeted<'a>(
        &'a mut self,
        targets: &'a [ResizeTarget],
    ) -> impl Iterator<Item = &'a mut Window> {
        self.windows.iter_mut().filter(|window| {
            targets
                .iter()
                .any(|target| target.key == window.key && target.incarnation == window.incarnation)
        })
    }
    /// Shows what a held resize sets without choosing it: an extent of its
    /// targets, or the share of the split. Returns whether it is another one.
    pub(super) fn preview_resize(
        &mut self,
        edge: ToolEdge,
        kind: DividerKind,
        targets: &[ResizeTarget],
        extent: f32,
    ) -> bool {
        let Some(geometry) = *self.geometry.get(edge).get(kind) else {
            return false;
        };
        let extent = extent.clamp(geometry.minimum, geometry.maximum.max(geometry.minimum));
        if extent == geometry.extent {
            return false;
        }
        if kind != DividerKind::Split {
            for window in self.targeted(targets) {
                window.preview_extent = Some(extent);
            }
            return true;
        }
        // The same share again changes nothing: the arranged length is the
        // share's, which rounding can keep a fraction off the pointer, and the
        // motion replayed after a layout must settle.
        let current = self.shown_share(edge);
        let Ok(share) = NormalizedValue::try_from(extent / geometry.room) else {
            return false;
        };
        *self.preview_split.get_mut(edge) = Some(share);
        current != Some(share)
    }
    /// Shows again what was chosen before a held resize.
    pub(super) fn drop_preview(
        &mut self,
        edge: ToolEdge,
        kind: DividerKind,
        targets: &[ResizeTarget],
    ) {
        if kind == DividerKind::Split {
            *self.preview_split.get_mut(edge) = None;
        } else {
            for window in self.targeted(targets) {
                window.preview_extent = None;
            }
        }
    }
    /// Chooses what a resize shows, for the user, and records what changed.
    pub(super) fn commit_preview(
        &mut self,
        edge: ToolEdge,
        kind: DividerKind,
        targets: &[ResizeTarget],
    ) {
        if kind == DividerKind::Split {
            if let Some(share) = self.preview_split.get_mut(edge).take()
                && self.split_share(edge) != Some(share)
            {
                self.choose_share(edge, Some(share));
                self.record_split(edge, ChangeOrigin::User);
            }
            return;
        }
        for ResizeTarget {
            key, incarnation, ..
        } in targets
        {
            let Some(window) = self
                .window_mut(key)
                .filter(|w| w.incarnation == *incarnation)
            else {
                continue;
            };
            if let Some(preview) = window.preview_extent.take()
                && window.extent != Some(preview)
            {
                window.extent = Some(preview);
                window.restored = None;
                self.record(key, ToolWindowChangeKind::Geometry, ChangeOrigin::User);
            }
        }
    }
    fn choose_share(&mut self, edge: ToolEdge, share: Option<NormalizedValue>) {
        *self.split.get_mut(edge) = share.map(|share| GroupSplit {
            share,
            restored: None,
        });
    }
    /// The start group's share of `edge` as it is shown: what a held resize
    /// sets, or else the chosen one.
    pub(super) fn shown_share(&self, edge: ToolEdge) -> Option<NormalizedValue> {
        self.preview_split
            .get(edge)
            .or_else(|| self.split_share(edge))
    }
    /// The tool windows an application's extent call for `key` writes: the
    /// expanded ones of its edge and layer while it is expanded and docked
    /// or overlaid, which share one extent, and only itself otherwise.
    pub(super) fn extent_peers(&self, key: &str) -> Vec<String> {
        let Some(window) = self.window(key) else {
            return Vec::new();
        };
        if !window.is_at_edge() {
            return vec![key.to_owned()];
        }
        // In the layout's order, in which the changes are reported.
        self.windows
            .iter()
            .filter(|other| {
                other.edge == window.edge && other.is_at_edge() && other.overlay == window.overlay
            })
            .map(|other| other.key.clone())
            .collect()
    }
    /// Ends a held resize of the divider that resizes `key`'s expanded
    /// panel, keeping what it set: the divider sees its flag cleared and
    /// gives the gesture up. Returns whether one was held.
    pub(super) fn end_resize_of(&mut self, key: &str) -> bool {
        let Some(window) = self.window(key) else {
            return false;
        };
        if !window.is_at_edge() {
            return false;
        }
        let (edge, overlay) = (window.edge, window.overlay);
        let kind = if overlay {
            DividerKind::Overlay
        } else {
            DividerKind::Docked
        };
        let held = std::mem::take(self.resizing.get_mut(edge).get_mut(kind));
        if held {
            // Clear previews across every window on this edge/layer, including
            // one that collapsed in the same batch before this controller write.
            for peer in self
                .windows
                .iter_mut()
                .filter(|other| other.edge == edge && other.overlay == overlay)
            {
                peer.preview_extent = None;
            }
        }
        held
    }
    /// Sets or clears the chosen extent of each of `keys` for the
    /// application, recording those that changed, or all of them when
    /// `force`. Returns whether any changed.
    pub(super) fn write_extents(
        &mut self,
        keys: &[String],
        extent: Option<f32>,
        force: bool,
    ) -> bool {
        let mut any = false;
        for key in keys {
            let Some(window) = self.window_mut(key) else {
                continue;
            };
            window.preview_extent = None;
            let changed = window.extent != extent;
            if changed {
                window.extent = extent;
                window.restored = None;
            }
            if changed || force {
                self.record(
                    key,
                    ToolWindowChangeKind::Geometry,
                    ChangeOrigin::Application,
                );
            }
            any |= changed;
        }
        if any || force {
            self.request();
        }
        any
    }
    /// Sets or clears the chosen floating frame of `key` for the
    /// application, ending a held move or resize of it without returning
    /// its frame. Returns whether the frame changed or a gesture ended.
    pub(super) fn write_floating(&mut self, key: &str, frame: Option<Rect>) -> bool {
        let held = self.release_frame(key);
        let changed = self.choose_frame(key, frame) || held;
        if changed {
            self.record(
                key,
                ToolWindowChangeKind::Geometry,
                ChangeOrigin::Application,
            );
            self.request();
        }
        changed
    }
    /// Chooses the floating frame of `key` for the user, ending a held move or
    /// resize of it. Returns whether it is another one.
    pub(super) fn commit_frame(&mut self, key: &str, frame: Rect) -> bool {
        self.release_frame(key);
        let changed = self.choose_frame(key, Some(frame));
        if changed {
            self.record(key, ToolWindowChangeKind::Geometry, ChangeOrigin::User);
        }
        changed
    }
    fn choose_frame(&mut self, key: &str, frame: Option<Rect>) -> bool {
        let Some(window) = self.window_mut(key).filter(|w| w.floating != frame) else {
            return false;
        };
        window.floating = frame;
        window.restored_floating = None;
        true
    }
    /// Ends a held move or resize of the floating frame of `key` and shows the
    /// chosen frame again. Returns whether one was held.
    pub(super) fn release_frame(&mut self, key: &str) -> bool {
        if let Some(window) = self.window_mut(key) {
            window.preview_floating = None;
        }
        self.floating_interactions.remove(key)
    }
    /// Shows the frame a held move or resize leads to, or the chosen one,
    /// without choosing it. Returns whether it is another one.
    pub(super) fn preview_frame(&mut self, key: &str, frame: Option<Rect>) -> bool {
        self.window_mut(key)
            .is_some_and(|window| adopt(&mut window.preview_floating, frame))
    }
    /// The center, when focus must return to it because the tool window that
    /// held it collapsed.
    pub(super) fn take_return_focus(&mut self) -> Option<WidgetId> {
        if !std::mem::take(&mut self.return_focus) {
            return None;
        }
        self.focused_panel = None;
        self.center.clone()
    }
    /// Whether the panel of `key` presents itself in a native window of its
    /// own, seen from a component in `window`. The layout learns of a committed
    /// detach at its own next update; until then the window tells.
    pub(super) fn is_away(&self, key: &str, window: &NativeWindowId) -> bool {
        self.detached.contains_key(key)
            || self.detaching.contains_key(key)
                && self.home.as_ref().is_some_and(|home| home != window)
    }
    /// Sets or clears the chosen split of `edge` for the application,
    /// ending a held move of its split divider without returning the split.
    /// Returns whether the share changed or a gesture ended.
    pub(super) fn write_split(&mut self, edge: ToolEdge, share: Option<NormalizedValue>) -> bool {
        let held = std::mem::take(self.resizing.get_mut(edge).get_mut(DividerKind::Split));
        *self.preview_split.get_mut(edge) = None;
        let changed = self.split_share(edge) != share;
        if changed {
            self.choose_share(edge, share);
        }
        if changed || held {
            self.record_split(edge, ChangeOrigin::Application);
            self.request();
        }
        changed || held
    }
    /// Asks the layout for a delivery, which also re-evaluates which parts
    /// are shown.
    pub(super) fn request(&mut self) {
        self.presentation_dirty = true;
        self.deliveries.request();
        // A detached panel decides in its own window whether it must return.
        for key in self.detached.keys() {
            if let Some(notifier) = self.panel_notifiers.get(key)
                && self.panel_pending.insert(key.clone())
            {
                notifier.request();
            }
        }
    }
    /// Whether the panel of `key` must ask its window to return and has not.
    pub(super) fn wants_return(&self, key: &str) -> bool {
        self.must_return(key) && !self.redocking.contains_key(key)
    }
    /// Whether the panel of `window` waits for a native window not yet asked for.
    pub(super) fn wants_window(&self, window: &Window) -> bool {
        window.expanded
            && window.mode == ToolWindowMode::Window
            && !self.detached.contains_key(&window.key)
            && !self.detaching.contains_key(&window.key)
    }
    /// Keeps a detached panel that could not return in its window, as the user
    /// or the application had it before.
    pub(super) fn stay_detached(&mut self, key: &str) {
        self.redocking.remove(key);
        if self.must_return(key) {
            // Window mode first, so that expanding never collapses a docked
            // peer in the same group.
            self.set_mode(key, ToolWindowMode::Window, ChangeOrigin::Presentation);
            self.set_expanded(key, true, ChangeOrigin::Presentation);
        }
    }
    /// The floating frames shown now: each tool window's key, the frame it asks
    /// for and the cascade step of a default one. A tool window waiting for its
    /// own native window shows in a frame until the window takes it.
    ///
    /// A default frame takes the lowest cascade step free when it appears and
    /// keeps it while it is shown, also through a move or resize in progress,
    /// which Escape returns to that step.
    pub(super) fn floating_frames(&mut self) -> Vec<(String, Option<Rect>, u32)> {
        let mut shown = Vec::new();
        for window in &mut self.windows {
            let floats = window.expanded
                && match window.mode {
                    ToolWindowMode::Docked => false,
                    ToolWindowMode::Floating => true,
                    ToolWindowMode::Window => !self.detached.contains_key(&window.key),
                };
            let held = self.floating_interactions.contains(&window.key);
            if !floats || window.floating.is_some() && !held {
                window.cascade = None;
            }
            if floats {
                shown.push(window);
            }
        }
        let mut taken: Vec<u32> = shown.iter().filter_map(|window| window.cascade).collect();
        shown
            .into_iter()
            .map(|window| {
                if window.floating.is_none() && window.cascade.is_none() {
                    let step = (0..).find(|step| !taken.contains(step)).unwrap_or(0);
                    taken.push(step);
                    window.cascade = Some(step);
                }
                let step = window.cascade.unwrap_or(0);
                (window.key.clone(), window.wanted_frame(), step)
            })
            .collect()
    }
    /// Whether a detached panel must return to the layout: its tool window
    /// collapsed or left window mode.
    pub(super) fn must_return(&self, key: &str) -> bool {
        self.detached.contains_key(key)
            && self
                .window(key)
                .is_none_or(|window| !window.expanded || window.mode != ToolWindowMode::Window)
    }
}

/// The described `windows` with those in `order`, the chosen order, following it
/// among the positions they hold. New ones keep their described place.
fn in_chosen_order(windows: Vec<Window>, order: &[String]) -> Vec<Window> {
    let rank = |window: &Window| order.iter().position(|key| *key == window.key);
    let stays: Vec<bool> = windows
        .iter()
        .map(|window| rank(window).is_some())
        .collect();
    let (mut staying, new): (Vec<_>, Vec<_>) = windows
        .into_iter()
        .partition(|window| rank(window).is_some());
    staying.sort_by_key(rank);
    let (mut staying, mut new) = (staying.into_iter(), new.into_iter());
    stays
        .into_iter()
        .filter_map(|stays| if stays { staying.next() } else { new.next() })
        .collect()
}

/// Whether a detached panel's request to return was turned down.
pub(super) fn refused(status: &PresentationStatus) -> bool {
    matches!(
        status,
        PresentationStatus::Failed(_) | PresentationStatus::CloseRejected
    )
}

/// Marks the model changed for the layout and its parts from an event phase
/// or outside a flush: the layout re-evaluates which parts it shows in the
/// same flush, before a focus request made in the same event is applied.
///
/// # Errors
/// Returns the phase error of writing a binding, such as `WriteDuringUpdate`.
pub(super) fn touch(model: &Rc<RefCell<Model>>) -> Result<(), RuntimeError> {
    let revision = model.borrow().revision.clone();
    if let Some(revision) = revision {
        revision.set(revision.get()?.wrapping_add(1))?;
    }
    Ok(())
}

/// Makes a change from an event phase or outside a flush, and marks the model
/// changed when it was one.
///
/// # Errors
/// As [`touch`], before anything changes, and those of `change`.
pub(super) fn change(
    model: &Rc<RefCell<Model>>,
    change: impl FnOnce(&mut Model) -> Result<bool, RuntimeError>,
) -> Result<bool, RuntimeError> {
    check_writable(model)?;
    let changed = change(&mut model.borrow_mut())?;
    if changed {
        touch(model)?;
    }
    Ok(changed)
}

/// Makes a change the user asked for, when `permission` allows it now. Returns
/// whether it changed anything.
///
/// # Errors
/// Those of reading the permission, and of [`change`].
pub(super) fn act(
    model: &Rc<RefCell<Model>>,
    permission: impl FnOnce(&Model) -> Permission,
    change: impl FnOnce(&mut Model) -> bool,
) -> Result<bool, RuntimeError> {
    let permission = permission(&model.borrow());
    Ok(permission.get()? && self::change(model, |model| Ok(change(model)))?)
}

/// Reads the bound titles of the tool windows `shows` accepts into the model,
/// for a part that presents them, subscribing that part to their bindings.
/// Returns whether a title changed.
///
/// # Errors
/// Returns the runtime error of reading a binding, such as
/// [`RuntimeError::ForeignRuntime`].
pub(super) fn read_titles(
    model: &Rc<RefCell<Model>>,
    cx: &mut UpdateContext,
    shows: impl Fn(&Window) -> bool,
) -> Result<bool, RuntimeError> {
    let sources: Vec<(String, TextSource)> = model
        .borrow()
        .windows
        .iter()
        .filter(|window| window.title_source.is_bound() && shows(window))
        .map(|window| (window.key.clone(), window.title_source.clone()))
        .collect();
    let mut changed = false;
    for (key, source) in sources {
        let title = source.read(cx)?.plain_text();
        let mut model = model.borrow_mut();
        if let Some(window) = model.window_mut(&key)
            && window.title != title
        {
            window.title = title;
            changed = true;
        }
    }
    Ok(changed)
}

/// The revision every part reads in its update to follow the model,
/// created by whichever part updates first.
pub(super) fn revision(model: &Rc<RefCell<Model>>, cx: &UpdateContext) -> Signal<u64> {
    model
        .borrow_mut()
        .revision
        .get_or_insert_with(|| cx.signal(0))
        .clone()
}

/// Checks that the model can be marked changed now, before changing it.
///
/// # Errors
/// As [`touch`].
pub(super) fn check_writable(model: &Rc<RefCell<Model>>) -> Result<(), RuntimeError> {
    let revision = model.borrow().revision.clone();
    if let Some(revision) = revision {
        revision.set(revision.get()?)?;
    }
    Ok(())
}

/// The model a description's parts reach. Re-describing a mounted layout
/// points the new description's link at the mounted model, so parts created
/// for the new description share the state of the parts that stay.
pub(super) struct Link(RefCell<Rc<RefCell<Model>>>);
impl Link {
    pub(super) fn new(model: Model) -> Rc<Self> {
        Rc::new(Self(RefCell::new(Rc::new(RefCell::new(model)))))
    }
    pub(super) fn model(&self) -> Rc<RefCell<Model>> {
        self.0.borrow().clone()
    }
    pub(super) fn redirect(&self, model: Rc<RefCell<Model>>) {
        *self.0.borrow_mut() = model;
    }
}
