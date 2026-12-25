//! Anchored presentation retains logical ownership while lifting drawing and hit order.
use super::*;
use crate::{Point, Rect, Size, layout::rect};

/// Pure routing classification for a pointer press against a window's active
/// interactive surfaces, shared by [`Runtime::surface_pointer`] and
/// [`Runtime::press_target`].
pub(super) enum SurfacePress {
    /// No surface intercepts the press; proceed to capture and hit testing.
    Pass,
    /// An active modal surface in this window blocks the press.
    ModalBlocked { root: u64, scope: crate::ModalScope },
    /// An outside press dismisses nonmodal surface(s) and consumes the press.
    DismissAll { topmost: u64, owners: Vec<u64> },
    /// A press inside a parent nonmodal surface dismisses an open submenu and
    /// continues to reach the parent menu.
    DismissSubmenu { owners: Vec<u64> },
}

pub(super) fn modal_scope_of(kind: SurfaceKind) -> Option<crate::ModalScope> {
    match kind {
        SurfaceKind::ApplicationDialog => Some(crate::ModalScope::Application),
        SurfaceKind::Dialog => Some(crate::ModalScope::Window),
        SurfaceKind::ViewDialog => Some(crate::ModalScope::View),
        SurfaceKind::Popover
        | SurfaceKind::Tooltip
        | SurfaceKind::Notification
        | SurfaceKind::Submenu
        | SurfaceKind::ContextMenu => None,
    }
}

/// Presentation and input policy for an owner's promoted child subtree.
///
/// A pointer press inside an admitted interactive surface keeps focus that is
/// already inside it rather than moving it to a focusable ancestor outside;
/// see [`Component::focusable`](crate::Component::focusable).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceKind {
    /// Interactive nonmodal surface. Shared routing transfers focus on admission,
    /// consumes outside presses, dismisses on Escape and restores the opener.
    Popover,
    /// Noninteractive help. Drawing is lifted but pointer/focus routing skips the
    /// entire subtree. It must not contain interactive children. The runtime
    /// places it on the compass side of its owner's bounds that the pointer
    /// chose when it was shown, `MetricRole::TooltipGap` away and never over
    /// the owner; an owner that names one of several parts it paints gives
    /// that part's rectangle instead with
    /// [`ArrangeContext::set_help_anchor`](crate::ArrangeContext::set_help_anchor).
    /// The runtime dismisses it on any pointer press in the window and on
    /// an unmodified Escape. The owner supplies the look, the show delay and
    /// the child's visibility, and should keep it hidden after
    /// `dismiss_surface` until the pointer and focus have left; wrapping a
    /// `Tooltip` provides all of it. See the
    /// [tooltip help contract](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/input-focus.md#tooltip-help).
    Tooltip,
    /// Window-modal content, centered in the window. Blocks input outside its
    /// subtree; Escape requests cancellation and outside presses are consumed.
    Dialog,
    /// Application-modal content in one available root. Blocks every other root
    /// until its admitted chain closes; unrelated modal admission is rejected.
    ApplicationDialog,
    /// Modal content centered/clipped within its logical owner's allocation.
    /// Only that owner's subtree is blocked; unrelated views remain interactive.
    ViewDialog,
    /// Nonmodal notifications placed at the bottom right of the window. Admission
    /// never transfers focus and outside presses do not dismiss notifications.
    Notification,
    /// A submenu using its owner's supplied child placement, preferring the right
    /// side and flipping left within the window. Shares popover dismissal rules.
    Submenu,
    /// A context menu at the owner's supplied local child position, constrained
    /// to the window. Shares popover focus and dismissal rules.
    ContextMenu,
}
impl SurfaceKind {
    pub(crate) fn nonmodal(self) -> bool {
        matches!(self, Self::Popover | Self::Submenu | Self::ContextMenu)
    }
    pub(crate) fn modal(self) -> bool {
        matches!(
            self,
            Self::Dialog | Self::ViewDialog | Self::ApplicationDialog
        )
    }
    pub(crate) fn interactive(self) -> bool {
        self.nonmodal() || self.modal()
    }
}
/// Why the framework asks an owner to close its anchored surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceDismissal {
    /// The window has no nonzero space above or below the anchor.
    ///
    /// The anchor is the owner's whole allocation, so an owner as tall as the
    /// window can never present a popover, select list or other anchored
    /// interactive surface. That includes any such owner mounted directly as
    /// a root, because a root is allocated the entire viewport; place the
    /// owner inside a layout container instead. Tooltip help may go beside
    /// the anchor or be cut to the room left, and is dismissed this way only
    /// when no room is left at all, as for an anchor that fills the window.
    NoSpace,
    /// Initial Escape press on the topmost interactive surface.
    Escape,
    /// A consumed pointer press outside the current surface chain. Tooltip
    /// help is dismissed this way by any pointer press in its window, which
    /// hiding the help does not consume.
    OutsidePress,
    /// Keyboard focus moved outside the logical owner subtree, or out of a
    /// nonmodal surface it had entered to another part of the owner, such as
    /// the surface's own anchor.
    FocusLeft,
    /// The native window lost its input context.
    WindowFocusLost,
    /// The owner or an ancestor became hidden. Hiding the native root ends
    /// nonmodal surfaces this way but only suspends a modal dialog.
    OwnerHidden,
    /// The owning incarnation was removed.
    OwnerRemoved,
    /// The anchor became fully clipped or the viewport lost its extent.
    AnchorClipped,
    /// Another independent nonmodal surface chain opened.
    Replaced,
    /// Another modal chain already blocks the requested scope.
    ModalConflict,
}

/// The compass direction of help from its anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HelpSide {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}
impl HelpSide {
    /// Fallbacks after the preferred side and its opposite.
    const ORDER: [Self; 8] = [
        Self::North,
        Self::South,
        Self::East,
        Self::West,
        Self::NorthEast,
        Self::NorthWest,
        Self::SouthEast,
        Self::SouthWest,
    ];
    fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::NorthEast => Self::SouthWest,
            Self::East => Self::West,
            Self::SouthEast => Self::NorthWest,
            Self::South => Self::North,
            Self::SouthWest => Self::NorthEast,
            Self::West => Self::East,
            Self::NorthWest => Self::SouthEast,
        }
    }
    /// Horizontal and vertical steps: -1 west/north, 0 centered, 1 east/south.
    fn steps(self) -> (i8, i8) {
        match self {
            Self::North => (0, -1),
            Self::NorthEast => (1, -1),
            Self::East => (1, 0),
            Self::SouthEast => (1, 1),
            Self::South => (0, 1),
            Self::SouthWest => (-1, 1),
            Self::West => (-1, 0),
            Self::NorthWest => (-1, -1),
        }
    }
    /// Room for an outer shadow on the chosen side, up to the anchor.
    /// A diagonal can use the entire horizontal strip above or below it.
    pub(super) fn shadow_clip(self, anchor: Rect, window: Rect) -> Result<Rect, RuntimeError> {
        let [x, y, w, h] = anchor.values();
        let [_, _, width, height] = window.values();
        let bottom = (y + h).clamp(0.0, height);
        let right = (x + w).clamp(0.0, width);
        match self {
            Self::North | Self::NorthEast | Self::NorthWest => {
                rect(0.0, 0.0, width, y.clamp(0.0, height))
            }
            Self::South | Self::SouthEast | Self::SouthWest => {
                rect(0.0, bottom, width, height - bottom)
            }
            Self::East => rect(right, 0.0, width - right, height),
            Self::West => rect(0.0, 0.0, x.clamp(0.0, width), height),
        }
    }
    /// The side the pointer prefers: thirds of the anchor on each axis, with
    /// the middle and a pointer outside the anchor preferring north.
    pub(crate) fn preferred(anchor: Rect, pointer: Option<Point>) -> Self {
        let Some(pointer) = pointer.filter(|point| anchor.contains(*point)) else {
            return Self::North;
        };
        let [x, y, w, h] = anchor.values();
        let third = |at: f32, start: f32, extent: f32| -> i8 {
            if at < start + extent / 3.0 {
                -1
            } else if at > start + extent * 2.0 / 3.0 {
                1
            } else {
                0
            }
        };
        match (third(pointer.x(), x, w), third(pointer.y(), y, h)) {
            (0, 1) => Self::South,
            (1, 0) => Self::East,
            (-1, 0) => Self::West,
            (1, -1) => Self::NorthEast,
            (1, 1) => Self::SouthEast,
            (-1, 1) => Self::SouthWest,
            (-1, -1) => Self::NorthWest,
            _ => Self::North,
        }
    }
    /// Help's rectangle on this side, slid along a cardinal side into the
    /// window, or `None` when it does not fit whole.
    fn fit(self, anchor: Rect, size: Size, window: Size, gap: f32) -> Option<[f32; 2]> {
        let [ax, ay, aw, ah] = anchor.values();
        let (w, h) = (size.width(), size.height());
        let (sx, sy) = self.steps();
        let along = |start: f32, extent: f32, own: f32, limit: f32| {
            (start + (extent - own) / 2.0).clamp(0.0, (limit - own).max(0.0))
        };
        let x = match sx {
            -1 => ax - gap - w,
            1 => ax + aw + gap,
            _ => along(ax, aw, w, window.width()),
        };
        let y = match sy {
            -1 => ay - gap - h,
            1 => ay + ah + gap,
            _ => along(ay, ah, h, window.height()),
        };
        let inside = x >= 0.0 && y >= 0.0 && x + w <= window.width() && y + h <= window.height();
        inside.then_some([x, y])
    }
}

/// Places help of `size` beside `anchor` in a window of `window`, `gap` away
/// and never over the anchor, as the tooltip help contract describes: the
/// preferred side, its opposite, then the fixed order; with no side fitting
/// whole, north or south with more room, slid into the window and cut at its
/// edge. Returns the rectangle and the side taken.
pub(crate) fn place_help(
    anchor: Rect,
    size: Size,
    window: Size,
    gap: f32,
    preferred: HelpSide,
) -> Result<(Rect, HelpSide), RuntimeError> {
    let sides = [preferred, preferred.opposite()]
        .into_iter()
        .chain(HelpSide::ORDER);
    for side in sides {
        if let Some([x, y]) = side.fit(anchor, size, window, gap) {
            return Ok((rect(x, y, size.width(), size.height())?, side));
        }
    }
    let [ax, ay, aw, ah] = anchor.values();
    let above = (ay - gap).max(0.0);
    let below = (window.height() - (ay + ah + gap)).max(0.0);
    let width = size.width().min(window.width());
    let x = (ax + (aw - width) / 2.0).clamp(0.0, (window.width() - width).max(0.0));
    Ok(if above >= below {
        let height = size.height().min(above);
        (rect(x, above - height, width, height)?, HelpSide::North)
    } else {
        (
            rect(x, ay + ah + gap, width, size.height().min(below))?,
            HelpSide::South,
        )
    })
}

/// Places notifications of `wanted`'s size at the window's bottom right corner.
pub(super) fn place_notification(wanted: Rect, window: Rect) -> Result<Rect, RuntimeError> {
    let width = wanted.width().min(window.width());
    let height = wanted.height().min(window.height());
    rect(
        window.width() - width,
        window.height() - height,
        width,
        height,
    )
}

/// Places a menu at `wanted`, moved into the window. A submenu gives the item
/// it opens from in `flip_from` and moves to that item's left side instead of
/// over it when the right side has no room.
pub(super) fn place_menu(
    wanted: Rect,
    flip_from: Option<Rect>,
    window: Rect,
) -> Result<Rect, RuntimeError> {
    let [x, y, w, h] = wanted.values();
    let width = w.min(window.width());
    let height = h.min(window.height());
    let left = match flip_from {
        Some(item) if x + width > window.width() => (item.x() - width).max(0.0),
        _ => x.clamp(0.0, (window.width() - width).max(0.0)),
    };
    let top = y.clamp(0.0, (window.height() - height).max(0.0));
    rect(left, top, width, height)
}

/// Places a popover of `wanted`'s size under `anchor`, or above it when it
/// does not fit under and there is more room above, cut to the room it gets.
pub(super) fn place_popover(
    anchor: Rect,
    wanted: Rect,
    window: Rect,
) -> Result<Rect, RuntimeError> {
    let [x, y, _, h] = anchor.values();
    let width = wanted.width().min(window.width());
    let height = wanted.height().min(window.height());
    let left = x.clamp(0.0, (window.width() - width).max(0.0));
    let below = (window.height() - y - h).max(0.0);
    let above = y.max(0.0);
    let top = if height <= below || below >= above {
        (y + h).min(window.height())
    } else {
        (y - height).max(0.0)
    };
    let height = height.min(if top >= y + h { below } else { above });
    rect(left, top, width, height)
}

#[derive(Clone)]
pub(super) struct ActiveSurface {
    pub(super) root: u64,
    pub(super) owner: u64,
    pub(super) kind: SurfaceKind,
    opener: Option<WidgetId>,
    admitted: bool,
    /// Whether focus was inside the surface's root at the last
    /// synchronization. Focus that leaves the root for another part of the
    /// owner, such as the popup's own anchor, still leaves the popup.
    focus_inside: bool,
    /// Whether focus moved from inside the surface's root to outside it since
    /// the last synchronization, even if it came back before that
    /// synchronization ran: a brief departure still leaves the popup.
    pub(super) departed: bool,
    /// When it was admitted, counted over all windows; 0 before that.
    admission: u64,
}
impl ActiveSurface {
    /// The component that gets focus back when this surface ends.
    pub(super) fn focus_after(&self) -> Option<&WidgetId> {
        self.opener
            .as_ref()
            .filter(|_| self.admitted && self.kind.interactive())
    }
}
impl Runtime {
    /// Records, for every open surface whose root holds `from` but not `to`,
    /// that focus left it, so the next synchronization dismisses a nonmodal
    /// one even when focus returns before that synchronization runs.
    pub(super) fn note_surface_departures(&mut self, from: u64, to: u64) {
        let departed: Vec<_> = self
            .window
            .surfaces
            .iter()
            .enumerate()
            .filter(|(_, surface)| {
                surface.admitted
                    && self.descendant(from, surface.root)
                    && !self.descendant(to, surface.root)
            })
            .map(|(index, _)| index)
            .collect();
        for index in departed {
            self.window.surfaces[index].departed = true;
        }
    }
    /// Whether an application-modal root still blocks other windows: see
    /// [`Self::surface_shown`].
    pub(super) fn application_modal_active(&self, root: u64) -> bool {
        self.surface_kind(root) == Some(SurfaceKind::ApplicationDialog) && self.surface_shown(root)
    }
    /// Whether another window than its own admitted a conflicting modal after
    /// `surface`. It was not open then, so a session it shows now is a new one,
    /// even though its window has not seen the earlier one end.
    fn superseded(&self, surface: &ActiveSurface) -> bool {
        let Some(entry) = self.entries.get(&surface.root) else {
            return false;
        };
        let own = entry.node.window();
        let mut others = std::iter::once(&self.window)
            .chain(self.parked_windows.values())
            .filter(|window| !Rc::ptr_eq(&window.shared, &own));
        others.any(|window| {
            window.surfaces.iter().any(|other| {
                other.admitted
                    && other.admission > surface.admission
                    && other.kind.modal()
                    && (other.kind == SurfaceKind::ApplicationDialog
                        || surface.kind == SurfaceKind::ApplicationDialog)
                    && self.surface_kind(other.root) == Some(other.kind)
                    && self.surface_shown(other.root)
            })
        })
    }
    /// Whether the owners of a surface show it now, asked of the components
    /// themselves: its window may be hidden, or flushed later in this turn,
    /// and then its last presentation is out of date. A root that only its
    /// native window hides (minimized or occluded) counts as shown, since that
    /// suspends a modal session instead of ending it.
    fn surface_shown(&self, root: u64) -> bool {
        let Some(entry) = self.entries.get(&root) else {
            return false;
        };
        if !entry.node.visible.get() && entry.node.window().visible.get() {
            return false;
        }
        let mut serial = root;
        loop {
            let Some(entry) = self.entries.get(&serial) else {
                return false;
            };
            if !entry.node.local_visible.get() {
                return false;
            }
            if entry.node.detached.get() {
                return true;
            }
            let Some(parent) = entry.node.logical_parent_serial() else {
                return true;
            };
            if !self
                .entries
                .get(&parent)
                .is_some_and(|p| p.component.child_visible(&entry.key))
            {
                return false;
            }
            serial = parent;
        }
    }
    pub(super) fn modal_allows(&self, serial: u64) -> bool {
        self.modal_allows_among(serial, &self.window.surfaces)
    }
    /// Like [`Self::modal_allows`], but against the surfaces of the window
    /// that presents `serial`, whichever window is selected; content search
    /// walks every window.
    pub(super) fn modal_allows_in_own_window(&self, serial: u64) -> bool {
        let Some(entry) = self.entries.get(&serial) else {
            return false;
        };
        let window = entry.node.window();
        if Rc::ptr_eq(&window, &self.window.shared) {
            return self.modal_allows(serial);
        }
        match self
            .parked_windows
            .values()
            .find(|data| Rc::ptr_eq(&data.shared, &window))
        {
            Some(data) => self.modal_allows_among(serial, &data.surfaces),
            None => self.modal_allows(serial),
        }
    }
    // Failed admission and a known root changing into an application dialog
    // block every window before synchronization, and an outer application dialog
    // still does once the one opened inside it has ended.
    pub(super) fn application_modals(&self) -> impl Iterator<Item = u64> + '_ {
        self.window
            .surfaces
            .iter()
            .chain(
                self.parked_windows
                    .values()
                    .flat_map(|window| &window.surfaces),
            )
            .filter(|surface| {
                self.application_modal_active(surface.root)
                    && !(surface.admitted && self.superseded(surface))
            })
            .map(|surface| surface.root)
    }
    /// Current modal policy of a live root. Cached admission kind describes the
    /// last synchronized frame, not changes awaiting the next surface pass.
    pub(super) fn active_modal_kind(&self, root: u64) -> Option<SurfaceKind> {
        let entry = self.entries.get(&root)?;
        if !entry.node.mounted.get() || !entry.node.visible.get() {
            return None;
        }
        self.surface_kind(root).filter(|kind| kind.modal())
    }
    /// Widest active modal dialog restriction affecting the selected window.
    pub(crate) fn modal_scope(&self) -> crate::ModalScope {
        if self
            .shared
            .application_modal
            .get()
            .into_iter()
            .chain(self.application_modals())
            .any(|root| self.application_modal_active(root))
        {
            return crate::ModalScope::Application;
        }
        let mut scope = crate::ModalScope::None;
        for surface in &self.window.surfaces {
            match self.active_modal_kind(surface.root) {
                Some(SurfaceKind::ApplicationDialog) => return crate::ModalScope::Application,
                Some(SurfaceKind::Dialog) => scope = crate::ModalScope::Window,
                Some(SurfaceKind::ViewDialog) if scope == crate::ModalScope::None => {
                    scope = crate::ModalScope::View;
                }
                _ => {}
            }
        }
        scope
    }
    /// Whether an active modal dialog blocks pointer transitions at `point`
    /// in the selected window (always for window/application modals, and
    /// within the owning view's clip for view modals).
    pub(super) fn modal_blocks_at(&self, point: crate::Point) -> bool {
        match self.modal_scope() {
            crate::ModalScope::Application | crate::ModalScope::Window => true,
            crate::ModalScope::View => self.window.surfaces.iter().any(|surface| {
                self.active_modal_kind(surface.root) == Some(SurfaceKind::ViewDialog)
                    && self
                        .entries
                        .get(&surface.owner)
                        .and_then(|entry| entry.node.clip.get())
                        .is_some_and(|clip| clip.contains(point))
            }),
            crate::ModalScope::None => false,
        }
    }
    pub(super) fn modal_allows_among(&self, serial: u64, surfaces: &[ActiveSurface]) -> bool {
        if self
            .shared
            .application_modal
            .get()
            .into_iter()
            .chain(self.application_modals())
            .any(|root| self.application_modal_active(root) && !self.descendant(serial, root))
        {
            return false;
        }
        surfaces.iter().rev().all(|surface| {
            self.active_modal_kind(surface.root).is_none_or(|kind| {
                self.descendant(serial, surface.root)
                    || (kind == SurfaceKind::ViewDialog && !self.descendant(serial, surface.owner))
            })
        })
    }
    pub(super) fn modal_navigation_allows(&self, serial: u64) -> bool {
        self.modal_allows(serial)
            && self
                .window
                .surfaces
                .iter()
                .rev()
                .find(|s| {
                    self.active_modal_kind(s.root).is_some()
                        && self
                            .window
                            .focus
                            .as_ref()
                            .is_none_or(|id| self.descendant(id.0.serial, s.root))
                })
                .is_none_or(|s| self.descendant(serial, s.root))
    }

    /// Whether `root` is the root of an interactive surface this window
    /// admitted at its last synchronization and that its owner still
    /// declares with the admitted kind. Records awaiting admission after a
    /// failed synchronization, notifications and a kind the owner has changed
    /// since do not qualify; parked windows' records are not consulted.
    pub(super) fn admitted_interactive_surface(&self, root: u64) -> bool {
        self.window.surfaces.iter().any(|surface| {
            surface.root == root
                && surface.admitted
                && surface.kind.interactive()
                && self.surface_kind(root) == Some(surface.kind)
        })
    }
    pub(super) fn descendant(&self, mut serial: u64, ancestor: u64) -> bool {
        loop {
            if serial == ancestor {
                return true;
            }
            let Some(parent) = self
                .entries
                .get(&serial)
                .and_then(|e| e.node.presentation_parent_serial())
            else {
                return false;
            };
            serial = parent;
        }
    }
    pub(super) fn surface_kind(&self, serial: u64) -> Option<SurfaceKind> {
        let entry = self.entries.get(&serial)?;
        let parent = self
            .entries
            .get(&entry.node.presentation_parent_serial()?)?;
        parent.component.child_surface(&entry.key)
    }
    pub(super) fn tooltip_node(&self, mut serial: u64) -> bool {
        loop {
            if self.surface_kind(serial) == Some(SurfaceKind::Tooltip) {
                return true;
            }
            let Some(parent) = self
                .entries
                .get(&serial)
                .and_then(|e| e.node.presentation_parent_serial())
            else {
                return false;
            };
            serial = parent;
        }
    }
    pub(super) fn dismiss_owner(
        &mut self,
        owner: u64,
        reason: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        let owns_surface = self
            .entries
            .get(&owner)
            .is_some_and(|e| e.children.iter().any(|id| self.surface_kind(*id).is_some()));
        if !owns_surface {
            return Ok(());
        }
        if let Some(entry) = self.entries.get_mut(&owner) {
            entry.component.dismiss_surface(
                &mut EventContext {
                    node: entry.node.clone(),
                },
                reason,
            )?;
            // A surviving owner lays out again without its surface. An owner
            // that is being removed has nothing left to arrange, and marking it
            // would leave the window reporting layout work after `unmount`.
            if reason != SurfaceDismissal::OwnerRemoved {
                entry.node.invalidate(Invalidation::Layout);
            }
        }
        Ok(())
    }
    pub(super) fn defer_surface_dismissal(&mut self, owner: u64, reason: SurfaceDismissal) {
        if reason == SurfaceDismissal::OwnerRemoved {
            // Terminal cleanup cannot retry a retired incarnation. Keep each
            // cause, rather than coalescing distinct removed owners' failures.
            self.window.deferred_surface_dismissals.remove(&owner);
            if let Err(error) = self.dismiss_owner(owner, reason) {
                self.window.focus_errors.push_back(error);
            }
        } else if let Err(error) = self.dismiss_owner(owner, reason) {
            self.window
                .deferred_surface_dismissals
                .insert(owner, reason);
            self.window.surface_error.get_or_insert(error);
        }
    }
    /// Remembers the focused component if a modal holds it. Without focus the
    /// earlier record stays: a host reports the lost focus before the hide.
    pub(super) fn remember_modal_focus(&mut self) {
        if let Some(id) = self.window.focus.clone() {
            self.window.resume_focus = Some(id).filter(|id| self.in_open_modal(id));
        }
    }
    fn in_open_modal(&self, id: &WidgetId) -> bool {
        self.window
            .surfaces
            .iter()
            .any(|surface| surface.kind.modal() && self.descendant(id.0.serial, surface.root))
    }
    pub(super) fn close_all_surfaces(&mut self, reason: SurfaceDismissal) {
        let owners: Vec<_> = self
            .window
            .surfaces
            .iter()
            .rev()
            .filter(|s| {
                reason != SurfaceDismissal::WindowFocusLost
                    || !self.surface_kind(s.root).is_some_and(SurfaceKind::modal)
            })
            .map(|s| s.owner)
            .collect();
        for owner in owners {
            self.defer_surface_dismissal(owner, reason);
        }
    }
    /// Dismisses shown help on an unmodified Escape, which it takes; a
    /// modified Escape and one with no help shown go on to editors, surfaces
    /// and components. Both key paths call this before their editing phase,
    /// so help is the first thing Escape dismisses.
    pub(super) fn tooltip_escape(&mut self) -> Result<bool, RuntimeError> {
        let unmodified = self.keyboard.modifiers() == crate::Modifiers::default();
        let tooltips: Vec<u64> = self
            .window
            .surfaces
            .iter()
            .filter(|s| unmodified && s.kind == SurfaceKind::Tooltip)
            .map(|s| s.owner)
            .collect();
        if tooltips.is_empty() {
            return Ok(false);
        }
        for owner in tooltips {
            self.dismiss_owner(owner, SurfaceDismissal::Escape)?;
        }
        self.flush(self.shared.now.get())?;
        Ok(true)
    }
    /// Hides shown help in the window and cancels pending help on the pressed
    /// anchors, `hit` and its ancestors, for a pointer press, which it never
    /// consumes. Each owner keeps its help away until the pointer and focus
    /// have left its anchor. A failed dismissal is returned rather than
    /// deferred, so the caller reports it after the press reached its target.
    pub(super) fn help_press(
        &mut self,
        event: crate::PointerEvent,
        hit: Option<u64>,
    ) -> Vec<RuntimeError> {
        if !matches!(event.kind(), crate::PointerKind::Press(_)) {
            return Vec::new();
        }
        let mut owners: Vec<u64> = self
            .window
            .surfaces
            .iter()
            .filter(|s| s.kind == SurfaceKind::Tooltip && self.entries.contains_key(&s.owner))
            .map(|s| s.owner)
            .collect();
        let mut serial = hit;
        while let Some(current) = serial {
            let entry = &self.entries[&current];
            if !owners.contains(&current)
                && entry
                    .children
                    .iter()
                    .any(|child| self.surface_kind(*child) == Some(SurfaceKind::Tooltip))
            {
                owners.push(current);
            }
            serial = entry.node.presentation_parent_serial();
        }
        owners
            .into_iter()
            .filter_map(|owner| {
                self.dismiss_owner(owner, SurfaceDismissal::OutsidePress)
                    .err()
            })
            .collect()
    }
    pub(super) fn surface_escape(&mut self) -> Result<bool, RuntimeError> {
        if self.tooltip_escape()? {
            return Ok(true);
        }
        if let Some(owner) = self
            .window
            .surfaces
            .iter()
            .rev()
            .find(|s| {
                s.kind.interactive()
                    && self.entries.contains_key(&s.root)
                    && (s.kind != SurfaceKind::ViewDialog
                        || self
                            .window
                            .focus
                            .as_ref()
                            .is_some_and(|id| self.descendant(id.0.serial, s.root)))
            })
            .map(|s| s.owner)
        {
            self.dismiss_owner(owner, SurfaceDismissal::Escape)?;
            self.flush(self.shared.now.get())?;
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn cross_window_application_modal(
        &self,
        window: &native_windows::WindowShared,
    ) -> Option<u64> {
        self.shared
            .application_modal
            .get()
            .into_iter()
            .chain(self.application_modals())
            .find(|&root| {
                self.application_modal_active(root)
                    && self.entries.get(&root).is_some_and(|entry| {
                        !std::ptr::eq(Rc::as_ptr(&entry.node.window()), window)
                    })
            })
    }
    pub(super) fn blocking_modal_in(
        &self,
        window: &native_windows::WindowData,
        point: crate::Point,
    ) -> Option<(u64, crate::ModalScope)> {
        if let Some(root) = self
            .shared
            .application_modal
            .get()
            .into_iter()
            .chain(self.application_modals())
            .find(|&root| self.application_modal_active(root))
        {
            return Some((root, crate::ModalScope::Application));
        }
        let mut view_match = None;
        for surface in window.surfaces.iter().rev() {
            match self.active_modal_kind(surface.root) {
                Some(SurfaceKind::ApplicationDialog) => {
                    return Some((surface.root, crate::ModalScope::Application));
                }
                Some(SurfaceKind::Dialog) => {
                    return Some((surface.root, crate::ModalScope::Window));
                }
                Some(SurfaceKind::ViewDialog)
                    if view_match.is_none()
                        && self
                            .entries
                            .get(&surface.owner)
                            .and_then(|entry| {
                                entry
                                    .node
                                    .committed_geometry()
                                    .and_then(|_| entry.node.clip.get())
                            })
                            .is_some_and(|clip| clip.contains(point)) =>
                {
                    view_match = Some((surface.root, crate::ModalScope::View));
                }
                _ => {}
            }
        }
        view_match
    }
    pub(super) fn classify_surface_press(
        &self,
        surfaces: &[ActiveSurface],
        point: crate::Point,
        outside: bool,
    ) -> SurfacePress {
        let committed_clip = |serial| {
            self.entries.get(&serial).and_then(|entry| {
                entry
                    .node
                    .committed_geometry()
                    .and_then(|_| entry.node.clip.get())
            })
        };
        let Some(top) = surfaces.iter().rev().find(|s| {
            s.kind.interactive()
                && (s.kind != SurfaceKind::ViewDialog
                    || committed_clip(s.owner).is_some_and(|r| r.contains(point)))
        }) else {
            return SurfacePress::Pass;
        };
        let inside = |root| committed_clip(root).is_some_and(|r| !outside && r.contains(point));
        if inside(top.root) {
            return SurfacePress::Pass;
        }
        if let Some(scope) = modal_scope_of(top.kind) {
            return SurfacePress::ModalBlocked {
                root: top.root,
                scope,
            };
        }
        let mut owners = Vec::new();
        let mut parent_press = false;
        for s in surfaces.iter().rev().filter(|s| s.kind.nonmodal()) {
            if inside(s.root) {
                parent_press = top.kind == SurfaceKind::Submenu;
                break;
            }
            owners.push(s.owner);
        }
        if parent_press {
            SurfacePress::DismissSubmenu { owners }
        } else {
            SurfacePress::DismissAll {
                topmost: top.root,
                owners,
            }
        }
    }
    pub(super) fn surface_pointer(
        &mut self,
        event: crate::PointerEvent,
    ) -> Result<bool, RuntimeError> {
        use crate::PointerKind;
        if let PointerKind::Release(button) = event.kind()
            && self.window.dismissed_buttons.remove(&button)
        {
            return Ok(true);
        }
        let PointerKind::Press(button) = event.kind() else {
            return Ok(false);
        };
        match self.classify_surface_press(
            &self.window.surfaces,
            event.position(),
            event.is_outside(),
        ) {
            SurfacePress::Pass => Ok(false),
            SurfacePress::ModalBlocked { .. } => {
                self.window.dismissed_buttons.insert(button);
                self.window.claimed_buttons.insert(button);
                Ok(true)
            }
            SurfacePress::DismissAll { owners, .. } => {
                self.window.dismissed_buttons.insert(button);
                self.window.claimed_buttons.insert(button);
                for owner in owners {
                    self.dismiss_owner(owner, SurfaceDismissal::OutsidePress)?;
                }
                self.flush(self.shared.now.get())?;
                Ok(true)
            }
            SurfacePress::DismissSubmenu { owners } => {
                for owner in owners {
                    self.dismiss_owner(owner, SurfaceDismissal::OutsidePress)?;
                }
                self.flush(self.shared.now.get())?;
                Ok(false)
            }
        }
    }
    pub(super) fn sync_surfaces(&mut self) -> Result<(), RuntimeError> {
        let mut previous = self.window.surfaces.clone();
        let result = self.sync_surfaces_inner();
        // Help that is no longer a surface, such as a removed owner's,
        // forgets its side; hiding forgets it as soon as visibility changes.
        let shown: Vec<u64> = self
            .window
            .surfaces
            .iter()
            .filter(|s| s.kind == SurfaceKind::Tooltip)
            .map(|s| s.root)
            .collect();
        self.window
            .help_sides
            .borrow_mut()
            .retain(|root, _| shown.contains(root));
        self.window
            .help_rechosen
            .borrow_mut()
            .retain(|root| shown.contains(root));
        if result.is_err() {
            // Admission can complete before a later candidate fails. Preserve
            // those visible modal blockers during recovery, including direct focus.
            for surface in &self.window.surfaces {
                if let Some(old) = previous.iter_mut().find(|old| old.root == surface.root) {
                    if surface.admitted {
                        *old = surface.clone();
                    }
                } else if surface.kind.modal() {
                    previous.push(surface.clone());
                }
            }
            // A preexisting deferred error can precede admission entirely. Keep
            // every already-laid-out modal fail-closed and project changes to
            // existing nonmodal roots. Retry real admission (safe focus and
            // cancellation) after the error is repaired.
            for root in self.paint_order() {
                if let Some(kind) = self.surface_kind(root)
                    && (kind.modal() || previous.iter().any(|s| s.root == root))
                    && !previous.iter().any(|s| s.root == root && s.kind == kind)
                    && let Some(owner) = self.entries[&root].node.presentation_parent_serial()
                    && self.entries[&owner]
                        .component
                        .child_visible(&self.entries[&root].key)
                {
                    let existing = previous.iter().position(|surface| surface.root == root);
                    let opener = existing
                        .map(|index| previous[index].opener.clone())
                        .unwrap_or_else(|| self.window.focus.clone());
                    let pending = ActiveSurface {
                        root,
                        owner,
                        kind,
                        opener,
                        admitted: false,
                        focus_inside: false,
                        departed: false,
                        admission: 0,
                    };
                    if let Some(index) = existing {
                        previous[index] = pending;
                    } else {
                        previous.push(pending);
                    }
                }
            }
            self.window.surfaces = previous;
            self.window.shared.layout_pending.set(true);
        }
        result
    }
    fn sync_surfaces_inner(&mut self) -> Result<(), RuntimeError> {
        if self
            .shared
            .application_modal
            .get()
            .is_some_and(|root| !self.application_modal_active(root))
        {
            self.shared.application_modal.set(None);
        }
        if let Some(error) = self.window.surface_error.take() {
            return Err(error);
        }
        let retries = std::mem::take(&mut self.window.deferred_surface_dismissals);
        let retried = !retries.is_empty();
        for (owner, reason) in retries {
            self.defer_surface_dismissal(owner, reason);
        }
        if let Some(error) = self.window.surface_error.take() {
            return Err(error);
        }
        if retried && !self.window.shared.pending.borrow().is_empty() {
            return Ok(());
        } // Reevaluate visible child changes before admission; retire removed owners now.
        // Reuse the visible walk so an idle command key need not rediscover
        // every child's surface kind. Stacking can differ from navigation
        // order, which matters only if more than one component opts in.
        let mut opt_ins = std::mem::take(&mut self.window.unfocused_keys);
        opt_ins.clear();
        let candidates: Vec<_> = self
            .paint_order()
            .into_iter()
            .filter_map(|root| {
                if self.entries[&root].component.receives_unfocused_keys()
                    && !self.in_drag_preview(root)
                {
                    opt_ins.push(root);
                }
                let kind = self.surface_kind(root)?;
                let owner = self.entries[&root].node.presentation_parent_serial()?;
                Some((root, owner, kind))
            })
            .collect();
        if opt_ins.len() > 1 {
            opt_ins.sort_unstable();
            self.window.unfocused_keys = self
                .navigation_order()
                .into_iter()
                .filter(|id| opt_ins.binary_search(id).is_ok())
                .collect();
        } else {
            self.window.unfocused_keys = opt_ins;
        }
        let old = std::mem::take(&mut self.window.surfaces);
        // Keep surviving blockers in force during opener restoration.
        self.window.surfaces = old
            .iter()
            .filter_map(|surface| {
                let (_, owner, kind) = candidates
                    .iter()
                    .find(|(root, _, _)| *root == surface.root)?;
                let mut current = surface.clone();
                if current.kind != *kind {
                    current.owner = *owner;
                    current.kind = *kind;
                    current.admitted = false;
                    current.focus_inside = false;
                    current.departed = false;
                }
                Some(current)
            })
            .collect();
        for previous in old.iter().rev() {
            if candidates.iter().any(|(root, _, _)| *root == previous.root)
                || !previous.admitted
                || !previous.kind.interactive()
                || self
                    .window
                    .focus
                    .as_ref()
                    .is_some_and(|id| !self.descendant(id.0.serial, previous.root))
            {
                continue;
            }
            let eligible = |id: u64| {
                self.modal_allows(id)
                    && !self.tooltip_node(id)
                    && self.entries.get(&id).is_some_and(|e| {
                        e.node.visible.get()
                            && Rc::ptr_eq(&e.node.window(), &self.window.shared)
                            && e.component.focusable()
                            && e.node.clip.get().is_some_and(|clip| !clip.is_empty())
                    })
            };
            let target = previous
                .opener
                .as_ref()
                .map(|id| id.0.serial)
                .filter(|id| eligible(*id))
                .or_else(|| {
                    self.paint_order().into_iter().find(|id| {
                        self.descendant(*id, previous.owner)
                            && eligible(*id)
                            && !self.entries[id].component.can_reveal()
                    })
                })
                .or_else(|| {
                    self.paint_order()
                        .into_iter()
                        .find(|id| self.descendant(*id, previous.owner) && eligible(*id))
                });
            if let Some(target) = target {
                let id = WidgetId(self.entries[&target].node.clone());
                self.focus_without_reveal(&id)?;
                self.window.restore_focus = false;
            }
        }
        self.window.surfaces.clear();
        if !self.window.shared.visible.get() {
            // A hidden window presents no candidate, but its open modals are
            // only suspended: they keep their place and their conflicts.
            let suspended: Vec<_> = old
                .iter()
                .filter_map(|surface| {
                    let kind = self.surface_kind(surface.root)?;
                    (kind.modal() && self.surface_shown(surface.root)).then(|| ActiveSurface {
                        kind,
                        admitted: surface.admitted && surface.kind == kind,
                        ..surface.clone()
                    })
                })
                .collect();
            self.window.surfaces = suspended;
        }
        // Open modals this pass has not reached yet conflict too: a new one
        // earlier in paint order does not displace them.
        let open: Vec<_> = old
            .iter()
            .filter(|surface| {
                surface.admitted
                    && surface.kind.modal()
                    && candidates
                        .iter()
                        .any(|(root, _, kind)| *root == surface.root && *kind == surface.kind)
            })
            .cloned()
            .collect();
        for (root, owner, kind) in candidates {
            let valid_anchor = self.entries[&owner]
                .node
                .clip
                .get()
                .is_some_and(|clip| !clip.is_empty());
            let has_space = self.entries[&root]
                .node
                .clip
                .get()
                .is_some_and(|clip| !clip.is_empty());
            if kind == SurfaceKind::Notification {
                self.window.surfaces.push(ActiveSurface {
                    root,
                    owner,
                    kind,
                    opener: None,
                    admitted: true,
                    focus_inside: false,
                    departed: false,
                    admission: 0,
                });
                continue;
            }
            if (!valid_anchor && !kind.modal()) || !has_space {
                if let Some(previous) = old.iter().find(|s| s.root == root) {
                    self.window.surfaces.push(previous.clone());
                }
                self.dismiss_owner(
                    owner,
                    if valid_anchor {
                        SurfaceDismissal::NoSpace
                    } else {
                        SurfaceDismissal::AnchorClipped
                    },
                )?;
                continue;
            }
            if let Some(previous) = old
                .iter()
                .find(|s| s.root == root && s.kind == kind && s.admitted)
                .filter(|previous| !(kind.modal() && self.superseded(previous)))
            {
                let focus = self.window.focus.as_ref().map(|id| id.0.serial);
                let inside = focus.map(|serial| self.descendant(serial, root));
                // Focus leaves a nonmodal surface when it moves outside its
                // owner, or out of its root after having been inside it: Tab
                // from the popup to its own anchor, which lies in the owner
                // but not in the popup, leaves the popup too.
                if kind.nonmodal()
                    && (focus.is_some_and(|serial| !self.descendant(serial, owner))
                        || previous.departed
                        || (previous.focus_inside && inside == Some(false)))
                {
                    self.dismiss_owner(owner, SurfaceDismissal::FocusLeft)?;
                    continue;
                }
                let mut kept = previous.clone();
                kept.focus_inside = inside.unwrap_or(previous.focus_inside);
                kept.departed = false;
                self.window.surfaces.push(kept);
                continue;
            }
            if kind.modal()
                && self
                    .shared
                    .application_modal
                    .get()
                    .into_iter()
                    .chain(self.application_modals())
                    .any(|active| !self.descendant(owner, active) && root != active)
            {
                self.dismiss_owner(owner, SurfaceDismissal::ModalConflict)?;
                return Err(RuntimeError::ModalConflict);
            }
            if kind.modal()
                && self.window.surfaces.iter().chain(&open).any(|s| {
                    s.kind.modal()
                        && !self.descendant(s.root, root)
                        && !self.descendant(owner, s.root)
                        && (matches!(kind, SurfaceKind::Dialog | SurfaceKind::ApplicationDialog)
                            || matches!(
                                s.kind,
                                SurfaceKind::Dialog | SurfaceKind::ApplicationDialog
                            )
                            || self.descendant(owner, s.owner)
                            || self.descendant(s.owner, owner))
                })
            {
                self.dismiss_owner(owner, SurfaceDismissal::ModalConflict)?;
                return Err(RuntimeError::ModalConflict);
            }
            if kind == SurfaceKind::ApplicationDialog {
                let conflict = self.parked_windows.values().any(|window| {
                    window.surfaces.iter().any(|surface| {
                        self.surface_kind(surface.root)
                            .is_some_and(SurfaceKind::modal)
                            && self.surface_shown(surface.root)
                    })
                });
                if conflict || !self.window.shared.visible.get() {
                    self.dismiss_owner(owner, SurfaceDismissal::ModalConflict)?;
                    return Err(RuntimeError::ModalConflict);
                }
            }
            if !self.modal_allows(owner) {
                self.dismiss_owner(owner, SurfaceDismissal::ModalConflict)?;
                continue;
            }
            // A window permits one nonmodal surface chain. Opening an unrelated
            // owner replaces the old chain; nested owners remain independently keyed.
            if kind.nonmodal() {
                let unrelated: Vec<_> = self
                    .window
                    .surfaces
                    .iter()
                    .filter(|s| s.kind.nonmodal() && !self.descendant(owner, s.root))
                    .map(|s| s.owner)
                    .collect();
                for other in unrelated {
                    self.dismiss_owner(other, SurfaceDismissal::Replaced)?;
                }
            }
            let opener = old
                .iter()
                .find(|surface| surface.root == root)
                .map(|surface| surface.opener.clone())
                .unwrap_or_else(|| self.window.focus.clone());
            self.surface_admissions += 1;
            self.window.surfaces.push(ActiveSurface {
                root,
                owner,
                kind,
                opener,
                admitted: true,
                focus_inside: false,
                departed: false,
                admission: self.surface_admissions,
            });
            if kind == SurfaceKind::ApplicationDialog {
                self.shared.application_modal.set(Some(root));
                self.cancel_blocked_held();
                let current = self.current_window();
                for window in self
                    .native_windows()
                    .into_iter()
                    .filter(|window| *window != current)
                {
                    self.select_window(&window)?;
                    let cancelled = self.cancel_input();
                    self.select_window(&current)?;
                    cancelled?;
                }
            }
            self.cancel_blocked_held();
            if kind.interactive() {
                if kind.modal() {
                    // Cancel the old editing context without invoking focus-loss
                    // save policy a second time. Physical pressed keys remain held.
                    let recipients = self.input_recipients();
                    self.cancel_recipients(recipients);
                    // The cancelled ancestors are forgotten: a modal taking
                    // focus is a cancellation, not a departure to announce.
                    self.window.focus_within.clear();
                    if let Some(old) = self.window.focus.take() {
                        old.0.invalidate_focus_path();
                    }
                    self.window.shared.forget_focus();
                } else if let Some(captured) = self.window.shared.capture.take()
                    && let Some(entry) = self.entries.get_mut(&captured)
                {
                    entry.cancel_input();
                }
                self.focus_into_surface(root, kind)?;
                let inside = self
                    .window
                    .focus
                    .as_ref()
                    .is_some_and(|id| self.descendant(id.0.serial, root));
                if let Some(admitted) = self.window.surfaces.iter_mut().find(|s| s.root == root) {
                    admitted.focus_inside = inside;
                }
            }
        }
        // Hiding the window took focus from a modal it only suspended.
        if self.window.shared.visible.get()
            && std::mem::take(&mut self.window.resume_modal)
            && self.window.focus.is_none()
        {
            let held = self
                .window
                .resume_focus
                .take()
                .filter(|id| self.in_open_modal(id));
            // The dialog that held focus, unless another one now blocks it.
            let modals = || self.window.surfaces.iter().rev().filter(|s| s.kind.modal());
            let modal = modals()
                .find(|surface| {
                    held.as_ref().is_some_and(|id| {
                        self.descendant(id.0.serial, surface.root)
                            && self.modal_allows(surface.root)
                    })
                })
                .or_else(|| modals().next())
                .map(|surface| (surface.root, surface.kind));
            match (held, modal) {
                (Some(id), _) if self.can_focus(&id)? => self.focus_without_reveal(&id)?,
                (_, Some((root, kind))) => self.focus_into_surface(root, kind)?,
                _ => {}
            }
        }
        Ok(())
    }
    /// Focuses the first component of a surface that can hold focus, or a
    /// modal's root when none can.
    fn focus_into_surface(&mut self, root: u64, kind: SurfaceKind) -> Result<(), RuntimeError> {
        let eligible: Vec<_> = self
            .paint_order()
            .into_iter()
            .filter(|id| {
                self.descendant(*id, root)
                    && !self.tooltip_node(*id)
                    && self.entries[id].component.focusable()
                    && self.entries[id]
                        .node
                        .clip
                        .get()
                        .is_some_and(|clip| !clip.is_empty())
            })
            .collect();
        let target = eligible
            .iter()
            .copied()
            .find(|id| !self.entries[id].component.can_reveal())
            .or_else(|| eligible.first().copied());
        if let Some(target) = target.or(kind.modal().then_some(root)) {
            let id = WidgetId(self.entries[&target].node.clone());
            self.focus_without_reveal(&id)?;
        }
        Ok(())
    }
    pub(super) fn update_hover_path(&mut self, hit: Option<u64>) {
        let mut changed = Vec::new();
        let mut path = Vec::new();
        let mut current = hit;
        while let Some(id) = current {
            path.push(id);
            current = self
                .entries
                .get(&id)
                .and_then(|e| e.node.presentation_parent_serial());
        }
        // Diff against the exact set of serials last marked hovered, so hiding,
        // unmounting or reparenting a hovered leaf still clears surviving
        // former ancestors.
        let previous = std::mem::replace(&mut self.window.hover_within, path.clone());
        for id in previous {
            if !path.contains(&id)
                && let Some(entry) = self.entries.get(&id)
                && entry.node.hover_within.replace(false)
            {
                changed.push((id, false));
                if entry.node.hover_reader.get() {
                    entry.node.invalidate(Invalidation::Paint);
                }
            }
        }
        for id in path {
            let node = &self.entries[&id].node;
            if !node.hover_within.replace(true) {
                changed.push((id, true));
                if node.hover_reader.get() {
                    node.invalidate(Invalidation::Paint);
                }
            }
        }
        for (serial, hovered) in changed {
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry.component.hover_changed(
                    &mut EventContext {
                        node: entry.node.clone(),
                    },
                    hovered,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod help_placement_tests;

#[cfg(test)]
mod placement_tests;
