//! The state a tool window layout shares with its stripes, panels and
//! dividers: which tool windows exist, which are expanded, their sizes and
//! the changes not yet reported.
use super::{
    EdgeMode, StripeGroup, ToolEdge, ToolWindowChange, ToolWindowChangeKind, ToolWindowMode,
    ToolWindowOptionIcons,
};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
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

/// The arranged split of an edge with both groups expanded: the start
/// panel's length along the edge, the range the split divider may move it
/// in, and the room the two panels share.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SplitGeometry {
    pub(super) length: f32,
    pub(super) minimum: f32,
    pub(super) maximum: f32,
    pub(super) room: f32,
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
        }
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
    /// Whether focus entered its panel since it last expanded: only then
    /// does an overlay panel hide when focus leaves.
    pub(super) focus_entered: bool,
    /// The edge, group, mode and position the description gave; a restore
    /// returns to them for what its document leaves out.
    pub(super) described_edge: ToolEdge,
    pub(super) described_group: StripeGroup,
    pub(super) described_overlay: bool,
    pub(super) described_mode: ToolWindowMode,
    pub(super) described_index: usize,
}

/// The arranged extent of an edge's expanded panels and the range the
/// divider may move them in, both across the edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct EdgeGeometry {
    pub(super) extent: f32,
    pub(super) minimum: f32,
    pub(super) maximum: f32,
}

/// Everything the layout and its parts share. Only ever borrowed briefly and
/// never across a call into application code.
pub(super) struct Model {
    pub(super) windows: Vec<Window>,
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
    /// Detach requests not yet presented, by tool window key and incarnation.
    pub(super) detaching: BTreeMap<String, (u64, PresentationReceipt)>,
    /// Detached panels that asked their window to return, with the incarnation
    /// and request's receipt; cleared when it has returned or failed.
    pub(super) redocking: BTreeMap<String, (u64, PresentationReceipt)>,
    /// Each panel's notifier, so a detached panel hears that it must return.
    pub(super) panel_notifiers: BTreeMap<String, Notifier>,
    /// Coalesces idempotent detached-panel wakeups until delivery or removal.
    pub(super) panel_pending: RefCell<BTreeSet<String>>,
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
    /// The arranged geometry per edge, `None` while no panel is expanded there.
    pub(super) geometry: PerEdge<Option<EdgeGeometry>>,
    /// As `geometry`, for the edge's overlay panels.
    pub(super) overlay_geometry: PerEdge<Option<EdgeGeometry>>,
    /// The arranged split per edge, `None` unless both groups show a panel
    /// of the same kind there.
    pub(super) split_geometry: PerEdge<Option<SplitGeometry>>,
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
    pub(super) deliveries: RefCell<VecDeque<Option<ToolWindowChange>>>,
    pub(super) presentation_dirty: Cell<bool>,
    /// Coalesces housekeeping deliveries queued to synchronize a controller's
    /// expansion observer snapshot.
    pub(super) observer_sync_pending: Cell<bool>,
    /// The tool window whose panel holds focus, as its panel last heard.
    pub(super) focused_panel: Option<String>,
    /// Whether focus must return to the center at the next delivery, because
    /// the tool window that held it collapsed.
    pub(super) return_focus: bool,
    /// Whether each divider is being dragged or resized with held keys.
    pub(super) resizing: PerEdge<PerDivider<bool>>,
    pub(super) floating_interactions: BTreeSet<String>,
    /// Whether the layout has run its first update; changes before it, such
    /// as a restore during mounting, are applied but not reported.
    pub(super) started: bool,
    pub(super) notifier: Option<Notifier>,
    /// Incremented at each delivery so the stripes and panels repaint.
    pub(super) revision: Option<Signal<u64>>,
    pub(super) center: Option<WidgetId>,
    pub(super) panels: BTreeMap<String, WidgetId>,
}
impl Model {
    pub(super) fn new() -> Self {
        Self {
            windows: Vec::new(),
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
            panel_pending: RefCell::new(BTreeSet::new()),
            reordered: false,
            stripe_focus: false,
            names: false,
            names_binding: None,
            handle_focus: None,
            geometry: PerEdge::default(),
            overlay_geometry: PerEdge::default(),
            split_geometry: PerEdge::default(),
            split: PerEdge::default(),
            described_split: PerEdge::default(),
            preview_split: PerEdge::default(),
            deliveries: RefCell::new(VecDeque::new()),
            presentation_dirty: Cell::new(false),
            observer_sync_pending: Cell::new(false),
            focused_panel: None,
            return_focus: false,
            resizing: PerEdge::default(),
            floating_interactions: BTreeSet::new(),
            started: false,
            notifier: None,
            revision: None,
            center: None,
            panels: BTreeMap::new(),
        }
    }
    pub(super) fn window(&self, key: &str) -> Option<&Window> {
        self.windows.iter().find(|window| window.key == key)
    }
    fn window_mut(&mut self, key: &str) -> Option<&mut Window> {
        self.windows.iter_mut().find(|window| window.key == key)
    }
    pub(super) fn is_expanded(&self, key: &str) -> bool {
        self.window(key).is_some_and(|window| window.expanded)
    }
    /// The set of tool window keys currently expanded in this layout.
    pub(super) fn expanded_keys(&self) -> BTreeSet<String> {
        self.windows
            .iter()
            .filter(|window| window.expanded)
            .map(|window| window.key.clone())
            .collect()
    }
    /// Stacking and visibility only need counts, without allocating or sorting.
    pub(super) fn expanded_on(
        &self,
        edge: ToolEdge,
        overlay: bool,
    ) -> impl Iterator<Item = &Window> {
        self.windows.iter().filter(move |window| {
            window.edge == edge
                && window.expanded
                && window.mode == ToolWindowMode::Docked
                && window.overlay == overlay
        })
    }

    pub(super) fn has_pair_on(&self, edge: ToolEdge) -> bool {
        [false, true]
            .into_iter()
            .any(|overlay| self.expanded_on(edge, overlay).count() == 2)
    }

    /// The expanded docked tool windows of an edge, start group first: the
    /// ones that take space from the center.
    pub(super) fn open_on(&self, edge: ToolEdge) -> Vec<&Window> {
        let mut open: Vec<_> = self.expanded_on(edge, false).collect();
        open.sort_by_key(|window| window.group == StripeGroup::End);
        open
    }
    /// The expanded overlay tool windows of an edge, start group first.
    pub(super) fn overlays_on(&self, edge: ToolEdge) -> Vec<&Window> {
        let mut open: Vec<_> = self.expanded_on(edge, true).collect();
        open.sort_by_key(|window| window.group == StripeGroup::End);
        open
    }
    /// The tool windows of one edge group in stripe order.
    pub(super) fn group_keys(&self, edge: ToolEdge, group: StripeGroup) -> Vec<String> {
        self.windows
            .iter()
            .filter(|window| window.edge == edge && window.group == group)
            .map(|window| window.key.clone())
            .collect()
    }
    /// The layout's and the tool window's permission for one capability,
    /// combined so that the stricter wins.
    fn combined(&self, key: &str, capability: Capability) -> Permission {
        self.window(key).map_or_else(Permission::denied, |window| {
            self.permissions
                .get(capability)
                .clone()
                .and(window.permissions.get(capability).clone())
        })
    }
    /// Whether the user may move this tool window to another edge or group.
    pub(super) fn move_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Move)
    }
    /// Whether the user may reorder this tool window within its group.
    pub(super) fn reorder_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Reorder)
    }
    /// Whether the user may drag this tool window's stripe button.
    pub(super) fn drag_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Drag)
    }
    /// Whether the user may switch this tool window between docked and
    /// overlay.
    pub(super) fn overlay_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Overlay)
    }
    /// Whether the user may switch this tool window between docked and
    /// floating.
    pub(super) fn float_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Float)
    }
    /// Whether the user may switch this tool window into and out of its own
    /// native window.
    pub(super) fn detach_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Detach)
    }
    /// Whether the user may switch this tool window to `mode` from its
    /// current mode: leaving or entering floating needs the float
    /// permission, leaving or entering a native window the detach permission.
    pub(super) fn mode_permission(&self, key: &str, mode: ToolWindowMode) -> Permission {
        let Some(window) = self.window(key) else {
            return Permission::denied();
        };
        let need = |mode: ToolWindowMode| match mode {
            ToolWindowMode::Docked => Permission::allowed(),
            ToolWindowMode::Floating => self.float_permission(key),
            ToolWindowMode::Window => self.detach_permission(key),
        };
        need(window.mode).and(need(mode))
    }
    /// Whether this tool window has an options menu at all: not when the
    /// user may never move, reorder or switch it.
    pub(super) fn has_options(&self, key: &str) -> bool {
        [
            self.move_permission(key),
            self.reorder_permission(key),
            self.overlay_permission(key),
            self.float_permission(key),
            self.detach_permission(key),
        ]
        .iter()
        .any(|permission| permission.fixed() != Some(false))
    }
    /// Whether the user may expand and collapse this tool window: the
    /// layout's and the tool window's permission both allow.
    pub(super) fn toggle_permission(&self, key: &str) -> Permission {
        self.combined(key, Capability::Toggle)
    }
    /// The two panels a split divider lies between: the edge's docked pair,
    /// or its overlay pair. A docked panel beside an overlay is no pair.
    pub(super) fn pair_on(&self, edge: ToolEdge) -> Option<Vec<&Window>> {
        [self.open_on(edge), self.overlays_on(edge)]
            .into_iter()
            .find(|open| open.len() == 2)
    }
    /// The tool windows one of an edge's dividers resizes.
    pub(super) fn resized_by(&self, edge: ToolEdge, kind: DividerKind) -> Vec<&Window> {
        match kind {
            DividerKind::Docked => self.open_on(edge),
            DividerKind::Overlay => self.overlays_on(edge),
            DividerKind::Split => self.pair_on(edge).unwrap_or_default(),
        }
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
            [
                DividerKind::Docked,
                DividerKind::Overlay,
                DividerKind::Split,
            ]
            .into_iter()
            .any(|kind| *resizing.get(kind))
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
            .filter(|window| {
                window.edge == edge && window.expanded && window.mode == ToolWindowMode::Docked
            })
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
                other.key != key
                    && other.edge == edge
                    && other.group == group
                    && other.expanded
                    && other.mode == ToolWindowMode::Docked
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
        if expanded && docked {
            self.collapse_group_peers(key, edge, group, origin);
        }
        self.apply(key, expanded, origin);
        self.request();
        true
    }
    fn apply(&mut self, key: &str, expanded: bool, origin: ChangeOrigin) {
        if let Some(window) = self.window_mut(key) {
            window.expanded = expanded;
            window.focus_entered = false;
        }
        if !expanded && self.focused_panel.as_deref() == Some(key) {
            self.return_focus = true;
        }
        self.record(key, ToolWindowChangeKind::Expansion, origin);
    }
    /// Records a change of `key` for `on_change`, with its current state.
    pub(super) fn record(&mut self, key: &str, kind: ToolWindowChangeKind, origin: ChangeOrigin) {
        if !self.started {
            return;
        }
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
            .with_geometry(window.extent, window.floating)
            .with_group_split(self.split_share(window.edge));
        if let Some(notifier) = &self.notifier {
            if kind == ToolWindowChangeKind::Geometry
                && let Some(queued) = self.deliveries.borrow_mut().iter_mut().find(|queued| {
                    queued.as_ref().is_some_and(|queued| {
                        queued.key == key && queued.kind == ToolWindowChangeKind::Geometry
                    })
                })
            {
                // One delivery per tool window's geometry: the last value
                // and origin replace a change not yet delivered.
                *queued = Some(change);
                return;
            }
            self.presentation_dirty.set(true);
            self.deliveries.borrow_mut().push_back(Some(change));
            notifier.request();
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
        let (old_edge, old_group, expanded) = {
            let window = &self.windows[from];
            (
                window.edge,
                window.group,
                window.expanded && window.mode == ToolWindowMode::Docked,
            )
        };
        let before = self.group_keys(edge, group);
        let moved = old_edge != edge || old_group != group;
        if !moved {
            let target = index
                .unwrap_or_else(|| before.len().saturating_sub(1))
                .min(before.len().saturating_sub(1));
            if before.iter().position(|existing| existing == key) == Some(target) {
                return false;
            }
        }
        let mut window = self.windows.remove(from);
        window.edge = edge;
        window.group = group;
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
        self.windows.insert(at.min(self.windows.len()), window);
        if !moved && before == self.group_keys(edge, group) {
            return false;
        }
        if moved && let Some(window) = self.window_mut(key) {
            window.placed = true;
        }
        self.reordered = true;
        if moved && expanded {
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
        if self.stripe_focus {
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
                    && window.mode == ToolWindowMode::Docked
                    && window.expanded
                    && window.focus_entered
                    && self.focused_panel.as_deref() != Some(window.key.as_str())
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
        let Some(window) = self.window_mut(key) else {
            return false;
        };
        if window.overlay == overlay {
            return false;
        }
        window.overlay = overlay;
        window.mode_chosen = true;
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
        let Some(window) = self.window_mut(key) else {
            return false;
        };
        if window.mode == mode {
            return false;
        }
        window.mode = mode;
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
    /// Sets the live preview extent on the specified tool window incarnations.
    pub(super) fn set_preview_extents(
        &mut self,
        targets: &[(String, u64, bool)],
        extent: Option<f32>,
    ) {
        for (key, incarnation, _) in targets {
            if let Some(window) = self
                .windows
                .iter_mut()
                .find(|window| window.key == *key && window.incarnation == *incarnation)
            {
                window.preview_extent = extent;
            }
        }
    }
    /// Commits any live preview extent on `targets` into their persisted
    /// preferences and records geometry changes for those that changed.
    pub(super) fn commit_preview_extents(&mut self, targets: &[(String, u64, bool)]) {
        let mut changed = Vec::new();
        for (key, incarnation, _) in targets {
            if let Some(window) = self
                .windows
                .iter_mut()
                .find(|window| window.key == *key && window.incarnation == *incarnation)
                && let Some(preview) = window.preview_extent.take()
                && window.extent != Some(preview)
            {
                window.extent = Some(preview);
                window.restored = None;
                changed.push(key.clone());
            }
        }
        for key in changed {
            self.record(&key, ToolWindowChangeKind::Geometry, ChangeOrigin::User);
        }
    }
    /// Commits any live preview split on `edge` into its persisted preference.
    pub(super) fn commit_preview_split(&mut self, edge: ToolEdge) {
        if let Some(share) = self.preview_split.get_mut(edge).take()
            && self.split_share(edge) != Some(share)
        {
            *self.split.get_mut(edge) = Some(GroupSplit {
                share,
                restored: None,
            });
            self.record_split(edge, ChangeOrigin::User);
        }
    }
    /// The tool windows an application's extent call for `key` writes: the
    /// expanded ones of its edge and layer while it is expanded and docked
    /// or overlaid, which share one extent, and only itself otherwise.
    pub(super) fn extent_peers(&self, key: &str) -> Vec<String> {
        let Some(window) = self.window(key) else {
            return Vec::new();
        };
        if !(window.expanded && window.mode == ToolWindowMode::Docked) {
            return vec![key.to_owned()];
        }
        self.windows
            .iter()
            .filter(|other| {
                other.edge == window.edge
                    && other.expanded
                    && other.mode == ToolWindowMode::Docked
                    && other.overlay == window.overlay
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
        if !(window.expanded && window.mode == ToolWindowMode::Docked) {
            return false;
        }
        let kind = if window.overlay {
            DividerKind::Overlay
        } else {
            DividerKind::Docked
        };
        let edge = window.edge;
        let overlay = window.overlay;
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
        let held = self.floating_interactions.remove(key);
        let Some(window) = self.window_mut(key) else {
            return false;
        };
        window.preview_floating = None;
        let changed = window.floating != frame;
        if changed {
            window.floating = frame;
            window.restored_floating = None;
        }
        if changed || held {
            self.record(
                key,
                ToolWindowChangeKind::Geometry,
                ChangeOrigin::Application,
            );
            self.request();
        }
        changed || held
    }
    /// Sets or clears the chosen split of `edge` for the application,
    /// ending a held move of its split divider without returning the split.
    /// Returns whether the share changed or a gesture ended.
    pub(super) fn write_split(&mut self, edge: ToolEdge, share: Option<NormalizedValue>) -> bool {
        let held = std::mem::take(self.resizing.get_mut(edge).get_mut(DividerKind::Split));
        *self.preview_split.get_mut(edge) = None;
        let changed = self.split_share(edge) != share;
        if changed {
            *self.split.get_mut(edge) = share.map(|share| GroupSplit {
                share,
                restored: None,
            });
        }
        if changed || held {
            self.record_split(edge, ChangeOrigin::Application);
            self.request();
        }
        changed || held
    }
    /// Asks the layout for a delivery, which also re-evaluates which parts
    /// are shown.
    pub(super) fn request(&self) {
        if let Some(notifier) = &self.notifier {
            self.presentation_dirty.set(true);
            self.deliveries.borrow_mut().push_back(None);
            notifier.request();
        }
        // A detached panel decides in its own window whether it must return.
        for key in self.detached.keys() {
            if let Some(notifier) = self.panel_notifiers.get(key)
                && self.panel_pending.borrow_mut().insert(key.clone())
            {
                notifier.request();
            }
        }
    }
    /// Reconciles a failed, rejected, or refused detached-panel return so the
    /// model continues to match the still-open native window without looping.
    pub(super) fn reconcile_failed_return(&mut self, key: &str, incarnation: u64) {
        if self
            .redocking
            .get(key)
            .is_some_and(|(cur, _)| *cur == incarnation)
        {
            self.redocking.remove(key);
        }
        if self.detached.contains_key(key)
            && self.must_return(key)
            && self
                .window(key)
                .is_some_and(|window| window.incarnation == incarnation)
        {
            // Restore Window mode first so restoring `expanded = true` never
            // collapses a docked peer in the same group.
            self.set_mode(key, ToolWindowMode::Window, ChangeOrigin::Presentation);
            self.set_expanded(key, true, ChangeOrigin::Presentation);
        }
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
        if let Some(window) = model.windows.iter_mut().find(|window| window.key == key)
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
