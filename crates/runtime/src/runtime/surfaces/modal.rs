//! What the open modal surfaces let input reach.

use crate::{
    ModalScope, Point, SurfaceKind,
    runtime::{
        Runtime,
        native_windows::{WindowData, WindowShared},
        surfaces::ActiveSurface,
    },
};

impl Runtime {
    /// Whether an application-modal root still blocks other windows: see
    /// [`Self::surface_shown`].
    pub(in crate::runtime) fn application_modal_active(&self, root: u64) -> bool {
        self.surface_kind(root) == Some(SurfaceKind::ApplicationDialog) && self.surface_shown(root)
    }
    /// Whether another window than its own admitted a conflicting modal after
    /// `surface`. It was not open then, so a session it shows now is a new one,
    /// even though its window has not seen the earlier one end.
    pub(super) fn superseded(&self, surface: &ActiveSurface) -> bool {
        let Some(entry) = self.entries.get(&surface.root) else {
            return false;
        };
        let own = entry.node.window();
        self.windows()
            .filter(|window| !std::ptr::eq(&*window.shared, &*own))
            .flat_map(|window| &window.surfaces)
            .any(|other| {
                other.admitted
                    && other.admission > surface.admission
                    && other.kind.modal()
                    && (other.kind == SurfaceKind::ApplicationDialog
                        || surface.kind == SurfaceKind::ApplicationDialog)
                    && self.surface_kind(other.root) == Some(other.kind)
                    && self.surface_shown(other.root)
            })
    }
    /// Whether the owners of a surface show it now, asked of the components
    /// themselves: its window may be hidden, or flushed later in this turn,
    /// and then its last presentation is out of date. A root that only its
    /// native window hides (minimized or occluded) counts as shown, since that
    /// suspends a modal session instead of ending it.
    pub(in crate::runtime) fn surface_shown(&self, root: u64) -> bool {
        let Some(entry) = self.entries.get(&root) else {
            return false;
        };
        if !entry.node.visible.get() && entry.node.window().visible.get() {
            return false;
        }
        for entry in self.owned_by(root) {
            if !entry.node.local_visible.get() {
                return false;
            }
            if entry.node.detached.get() {
                break;
            }
            let Some(parent) = entry.node.logical_parent_serial() else {
                break;
            };
            let parent = self.entries.get(&parent);
            if !parent.is_some_and(|parent| parent.component.child_visible(&entry.key)) {
                return false;
            }
        }
        true
    }
    pub(in crate::runtime) fn modal_allows(&self, serial: u64) -> bool {
        self.modal_allows_among(serial, &self.window.surfaces)
    }
    /// Like [`Self::modal_allows`], but against the surfaces of the window
    /// that presents `serial`, whichever window is selected; content search
    /// walks every window.
    pub(in crate::runtime) fn modal_allows_in_own_window(&self, serial: u64) -> bool {
        self.entries.contains_key(&serial) && self.blocking_modal_of(serial).is_none()
    }
    /// The modal that keeps input from `serial`, in the window that presents it.
    pub(in crate::runtime) fn blocking_modal_of(&self, serial: u64) -> Option<u64> {
        let entry = self.entries.get(&serial)?;
        let own = self
            .windows()
            .find(|window| entry.node.in_window(&window.shared));
        self.blocking_modal_among(serial, &own.unwrap_or(&self.window).surfaces)
    }
    /// The admitted application dialog, then those that are shown.
    pub(in crate::runtime) fn application_modal_roots(&self) -> impl Iterator<Item = u64> + '_ {
        self.shared
            .application_modal
            .get()
            .into_iter()
            .chain(self.application_modals())
    }
    /// The application dialogs that block other content.
    pub(in crate::runtime) fn active_application_modals(&self) -> impl Iterator<Item = u64> + '_ {
        self.application_modal_roots()
            .filter(|root| self.application_modal_active(*root))
    }
    // Failed admission and a known root changing into an application dialog
    // block every window before synchronization, and an outer application dialog
    // still does once the one opened inside it has ended.
    pub(in crate::runtime) fn application_modals(&self) -> impl Iterator<Item = u64> + '_ {
        self.windows()
            .flat_map(|window| &window.surfaces)
            .filter(|surface| {
                self.application_modal_active(surface.root)
                    && !(surface.admitted && self.superseded(surface))
            })
            .map(|surface| surface.root)
    }
    /// Current modal policy of a live root. Cached admission kind describes the
    /// last synchronized frame, not changes awaiting the next surface pass.
    pub(in crate::runtime) fn active_modal_kind(&self, root: u64) -> Option<SurfaceKind> {
        let entry = self.entries.get(&root)?;
        if !entry.node.mounted.get() || !entry.node.visible.get() {
            return None;
        }
        self.surface_kind(root).filter(|kind| kind.modal())
    }
    /// The modals of `surfaces` that block now, topmost first.
    fn open_modals<'a>(
        &'a self,
        surfaces: &'a [ActiveSurface],
    ) -> impl Iterator<Item = (&'a ActiveSurface, ModalScope)> {
        surfaces.iter().rev().filter_map(|surface| {
            let scope = self.active_modal_kind(surface.root)?.modal_scope()?;
            Some((surface, scope))
        })
    }
    /// Widest active modal dialog restriction affecting the selected window.
    pub(crate) fn modal_scope(&self) -> ModalScope {
        if self.active_application_modals().next().is_some() {
            return ModalScope::Application;
        }
        // `ModalScope` declares its scopes from the narrowest to the widest.
        self.open_modals(&self.window.surfaces)
            .map(|(_, scope)| scope)
            .max_by_key(|scope| *scope as u8)
            .unwrap_or_default()
    }
    /// The modal of `window` that blocks pointer transitions at `point`: any
    /// for window and application modals, and for view modals one whose owner
    /// shows there.
    pub(in crate::runtime) fn blocking_modal_in(
        &self,
        window: &WindowData,
        point: Point,
    ) -> Option<(u64, ModalScope)> {
        if let Some(root) = self.active_application_modals().next() {
            return Some((root, ModalScope::Application));
        }
        let mut view = None;
        for (surface, scope) in self.open_modals(&window.surfaces) {
            let found = Some((surface.root, scope));
            if scope != ModalScope::View {
                return found;
            }
            if view.is_none() && self.shows_at(surface.owner, point) {
                view = found;
            }
        }
        view
    }
    /// Whether the last layout of its window left `serial` visible at `point`.
    pub(in crate::runtime) fn shows_at(&self, serial: u64, point: Point) -> bool {
        self.entries
            .get(&serial)
            .and_then(|entry| entry.node.committed_geometry())
            .is_some_and(|geometry| geometry.clip.contains(point))
    }
    pub(in crate::runtime) fn modal_allows_among(
        &self,
        serial: u64,
        surfaces: &[ActiveSurface],
    ) -> bool {
        self.blocking_modal_among(serial, surfaces).is_none()
    }
    /// An application dialog that `serial` is not in, or the topmost of
    /// `surfaces` that blocks it.
    fn blocking_modal_among(&self, serial: u64, surfaces: &[ActiveSurface]) -> Option<u64> {
        let mut application = self.active_application_modals();
        if let Some(root) = application.find(|root| !self.descendant(serial, *root)) {
            return Some(root);
        }
        let mut open = self.open_modals(surfaces);
        let blocking = open.find(|(surface, scope)| {
            !self.descendant(serial, surface.root)
                && (*scope != ModalScope::View || self.descendant(serial, surface.owner))
        });
        blocking.map(|(surface, _)| surface.root)
    }
    pub(in crate::runtime) fn modal_navigation_allows(&self, serial: u64) -> bool {
        self.modal_allows(serial)
            && self
                .open_modals(&self.window.surfaces)
                .find(|(surface, _)| self.focus_is_in(surface.root).unwrap_or(true))
                .is_none_or(|(surface, _)| self.descendant(serial, surface.root))
    }
    pub(in crate::runtime) fn cross_window_application_modal(
        &self,
        window: &WindowShared,
    ) -> Option<u64> {
        self.active_application_modals().find(|root| {
            self.entries
                .get(root)
                .is_some_and(|entry| !entry.node.in_window(window))
        })
    }
}
