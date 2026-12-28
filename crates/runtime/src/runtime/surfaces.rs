//! Anchored presentation retains logical ownership while lifting drawing and hit order.
use super::*;

mod help;
mod modal;
mod placement;
mod routing;
mod sync;

pub(super) use help::{ChosenSide, HelpSide, HelpSides, place_help};
pub(super) use placement::{place_menu, place_notification, place_popover};
pub(super) use routing::SurfacePress;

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
    /// What a modal surface blocks; `None` for the others.
    pub(crate) fn modal_scope(self) -> Option<crate::ModalScope> {
        match self {
            Self::ApplicationDialog => Some(crate::ModalScope::Application),
            Self::Dialog => Some(crate::ModalScope::Window),
            Self::ViewDialog => Some(crate::ModalScope::View),
            Self::Popover
            | Self::Tooltip
            | Self::Notification
            | Self::Submenu
            | Self::ContextMenu => None,
        }
    }
    pub(crate) fn modal(self) -> bool {
        self.modal_scope().is_some()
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

/// A surface that a visible component presents.
#[derive(Clone, Copy)]
struct Candidate {
    root: u64,
    owner: u64,
    kind: SurfaceKind,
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
    /// A surface that waits for admission.
    fn new(Candidate { root, owner, kind }: Candidate, opener: Option<WidgetId>) -> Self {
        Self {
            root,
            owner,
            kind,
            opener,
            admitted: false,
            focus_inside: false,
            departed: false,
            admission: 0,
        }
    }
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
        let mut surfaces = std::mem::take(&mut self.window.surfaces);
        for surface in &mut surfaces {
            if surface.admitted
                && self.descendant(from, surface.root)
                && !self.descendant(to, surface.root)
            {
                surface.departed = true;
            }
        }
        self.window.surfaces = surfaces;
    }
    /// Whether the window's focus is inside `ancestor`; `None` without focus.
    pub(super) fn focus_is_in(&self, ancestor: u64) -> Option<bool> {
        let focus = self.window.focus.as_ref()?;
        Some(self.descendant(focus.0.serial, ancestor))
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
    pub(super) fn surface_kind(&self, serial: u64) -> Option<SurfaceKind> {
        let entry = self.entries.get(&serial)?;
        let parent = self
            .entries
            .get(&entry.node.presentation_parent_serial()?)?;
        parent.component.child_surface(&entry.key)
    }
    pub(super) fn is_modal_surface(&self, serial: u64) -> bool {
        self.surface_kind(serial).is_some_and(SurfaceKind::modal)
    }
    pub(super) fn tooltip_node(&self, serial: u64) -> bool {
        self.presented_in(serial)
            .any(|entry| self.surface_kind(entry.node.serial) == Some(SurfaceKind::Tooltip))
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
            entry
                .component
                .dismiss_surface(&mut EventContext::new(&entry.node), reason)?;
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
                reason != SurfaceDismissal::WindowFocusLost || !self.is_modal_surface(s.root)
            })
            .map(|s| s.owner)
            .collect();
        for owner in owners {
            self.defer_surface_dismissal(owner, reason);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod help_placement_tests;

#[cfg(test)]
mod placement_tests;
