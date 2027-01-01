//! What a press or Escape does to a window's surfaces before anything else sees it.

use crate::{
    ModalScope, Point, PointerEvent, PointerKind, RuntimeError, SurfaceDismissal, SurfaceKind,
    runtime::{Runtime, surfaces::ActiveSurface},
};

/// Pure routing classification for a pointer press against a window's active
/// interactive surfaces, shared by [`Runtime::surface_pointer`] and
/// [`Runtime::press_target`].
pub(in crate::runtime) enum SurfacePress {
    /// No surface intercepts the press; proceed to capture and hit testing.
    Pass,
    /// An active modal surface in this window blocks the press.
    ModalBlocked { root: u64, scope: ModalScope },
    /// An outside press dismisses the nonmodal surfaces of `owners`.
    Dismiss {
        owners: Vec<u64>,
        /// The topmost surface, which consumes the press. A press inside the
        /// menu that an open submenu belongs to goes on to that menu instead.
        consumed_by: Option<u64>,
    },
}

impl Runtime {
    /// Dismisses shown help on an unmodified Escape, which it takes; a
    /// modified Escape and one with no help shown go on to editors, surfaces
    /// and components. Both key paths call this before their editing phase,
    /// so help is the first thing Escape dismisses.
    pub(in crate::runtime) fn tooltip_escape(&mut self) -> Result<bool, RuntimeError> {
        if self.keyboard.modifiers() != crate::Modifiers::default() {
            return Ok(false);
        }
        self.dismiss_and_settle(self.help_owners(), SurfaceDismissal::Escape)
    }
    fn help_owners(&self) -> Vec<u64> {
        let surfaces = self.window.surfaces.iter();
        surfaces
            .filter(|surface| surface.kind == SurfaceKind::Tooltip)
            .map(|surface| surface.owner)
            .collect()
    }
    /// Asks each owner to close its surface, and settles the result. Returns
    /// whether there was any.
    fn dismiss_and_settle(
        &mut self,
        owners: Vec<u64>,
        reason: SurfaceDismissal,
    ) -> Result<bool, RuntimeError> {
        if owners.is_empty() {
            return Ok(false);
        }
        for owner in owners {
            self.dismiss_owner(owner, reason)?;
        }
        self.flush_now()?;
        Ok(true)
    }
    /// Hides shown help in the window and cancels pending help on the pressed
    /// anchors, `hit` and its ancestors, for a pointer press, which it never
    /// consumes. Each owner keeps its help away until the pointer and focus
    /// have left its anchor. A failed dismissal is returned rather than
    /// deferred, so the caller reports it after the press reached its target.
    pub(in crate::runtime) fn help_press(
        &mut self,
        event: PointerEvent,
        hit: Option<u64>,
    ) -> Vec<RuntimeError> {
        if !matches!(event.kind(), PointerKind::Press(_)) {
            return Vec::new();
        }
        let mut owners = self.help_owners();
        for entry in hit.into_iter().flat_map(|hit| self.presented_in(hit)) {
            if !owners.contains(&entry.node.serial)
                && entry
                    .children
                    .iter()
                    .any(|child| self.surface_kind(*child) == Some(SurfaceKind::Tooltip))
            {
                owners.push(entry.node.serial);
            }
        }
        owners
            .into_iter()
            .filter_map(|owner| {
                self.dismiss_owner(owner, SurfaceDismissal::OutsidePress)
                    .err()
            })
            .collect()
    }
    pub(in crate::runtime) fn surface_escape(&mut self) -> Result<bool, RuntimeError> {
        if self.tooltip_escape()? {
            return Ok(true);
        }
        let mut surfaces = self.window.surfaces.iter().rev();
        let topmost = surfaces.find(|surface| {
            surface.kind.interactive()
                && self.entries.contains_key(&surface.root)
                && (surface.kind != SurfaceKind::ViewDialog
                    || self.focus_is_in(surface.root) == Some(true))
        });
        let owners = topmost.map(|surface| surface.owner).into_iter().collect();
        self.dismiss_and_settle(owners, SurfaceDismissal::Escape)
    }
    pub(in crate::runtime) fn classify_surface_press(
        &self,
        surfaces: &[ActiveSurface],
        point: Point,
        outside: bool,
    ) -> SurfacePress {
        let Some(top) = surfaces.iter().rev().find(|s| {
            s.kind.interactive()
                && (s.kind != SurfaceKind::ViewDialog || self.shows_at(s.owner, point))
        }) else {
            return SurfacePress::Pass;
        };
        let inside = |root| !outside && self.shows_at(root, point);
        if inside(top.root) {
            return SurfacePress::Pass;
        }
        if let Some(scope) = top.kind.modal_scope() {
            return SurfacePress::ModalBlocked {
                root: top.root,
                scope,
            };
        }
        let mut owners = Vec::new();
        let mut consumed_by = Some(top.root);
        for s in surfaces.iter().rev().filter(|s| s.kind.nonmodal()) {
            if inside(s.root) {
                if top.kind == SurfaceKind::Submenu {
                    consumed_by = None;
                }
                break;
            }
            owners.push(s.owner);
        }
        SurfacePress::Dismiss {
            owners,
            consumed_by,
        }
    }
    pub(in crate::runtime) fn surface_pointer(
        &mut self,
        event: PointerEvent,
    ) -> Result<bool, RuntimeError> {
        let button = match event.kind() {
            PointerKind::Press(button) => button,
            PointerKind::Release(button) => {
                return Ok(self.window.dismissed_buttons.remove(&button));
            }
            _ => return Ok(false),
        };
        let press = self.classify_surface_press(
            &self.window.surfaces,
            event.position(),
            event.is_outside(),
        );
        let (owners, consumed) = match press {
            SurfacePress::Pass => return Ok(false),
            SurfacePress::ModalBlocked { .. } => (Vec::new(), true),
            SurfacePress::Dismiss {
                owners,
                consumed_by,
            } => (owners, consumed_by.is_some()),
        };
        if consumed {
            self.window.dismissed_buttons.insert(button);
            self.window.claimed_buttons.insert(button);
        }
        self.dismiss_and_settle(owners, SurfaceDismissal::OutsidePress)?;
        Ok(consumed)
    }
}
