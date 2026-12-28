//! Following which surfaces the components of a window present.

use crate::{
    RuntimeError, SurfaceDismissal, SurfaceKind,
    runtime::{
        Runtime,
        surfaces::{ActiveSurface, Candidate},
    },
};

impl Runtime {
    pub(in crate::runtime) fn sync_surfaces(&mut self) -> Result<(), RuntimeError> {
        let previous = self.window.surfaces.clone();
        let result = self.sync_surfaces_inner();
        // Help that is no longer a surface, such as a removed owner's,
        // forgets its side; hiding forgets it as soon as visibility changes.
        let surfaces = &self.window.surfaces;
        self.window.help_sides.retain(|root| {
            let help = |s: &ActiveSurface| s.root == root && s.kind == SurfaceKind::Tooltip;
            surfaces.iter().any(help)
        });
        if result.is_err() {
            self.recover_surfaces(previous);
        }
        result
    }
    /// Keeps the window blocked as its content asks after a synchronization failed,
    /// until a later one succeeds.
    fn recover_surfaces(&mut self, mut previous: Vec<ActiveSurface>) {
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
            let Some(candidate) = self.surface_candidate(root) else {
                continue;
            };
            let existing = previous.iter_mut().find(|surface| surface.root == root);
            let changed = match &existing {
                Some(surface) => surface.kind != candidate.kind,
                None => candidate.kind.modal(),
            };
            let owner = &self.entries[&candidate.owner];
            if !changed || !owner.component.child_visible(&self.entries[&root].key) {
                continue;
            }
            match existing {
                Some(surface) => {
                    *surface = ActiveSurface::new(candidate, surface.opener.clone());
                }
                None => previous.push(ActiveSurface::new(candidate, self.window.focus.clone())),
            }
        }
        self.window.surfaces = previous;
        self.window.shared.layout_pending.set(true);
    }
    fn sync_surfaces_inner(&mut self) -> Result<(), RuntimeError> {
        let admitted = self.shared.application_modal.get();
        if admitted.is_some_and(|root| !self.application_modal_active(root)) {
            self.shared.application_modal.set(None);
        }
        if !self.retry_dismissals()? {
            return Ok(());
        }
        // Reevaluate visible child changes before admission; retire removed owners now.
        let candidates = self.surface_candidates();
        let declared = |root| candidates.iter().find(|candidate| candidate.root == root);
        let old = std::mem::take(&mut self.window.surfaces);
        // Keep surviving blockers in force during opener restoration.
        self.window.surfaces = old
            .iter()
            .filter_map(|surface| {
                let candidate = declared(surface.root)?;
                Some(if surface.kind == candidate.kind {
                    surface.clone()
                } else {
                    ActiveSurface::new(*candidate, surface.opener.clone())
                })
            })
            .collect();
        for ended in old.iter().rev() {
            if declared(ended.root).is_none() {
                self.return_focus(ended)?;
            }
        }
        self.window.surfaces = self.suspended_modals(&old);
        // Open modals this pass has not reached yet conflict too: a new one
        // earlier in paint order does not displace them.
        let open: Vec<_> = old
            .iter()
            .filter(|surface| {
                surface.admitted
                    && surface.kind.modal()
                    && declared(surface.root).is_some_and(|now| now.kind == surface.kind)
            })
            .cloned()
            .collect();
        for candidate in &candidates {
            let previous = old.iter().find(|surface| surface.root == candidate.root);
            self.sync_surface(*candidate, previous, &open)?;
        }
        self.resume_modal_focus()
    }

    /// Reports or repeats the dismissals that failed. Returns whether the pass
    /// can go on, which it cannot while they left updates to run.
    fn retry_dismissals(&mut self) -> Result<bool, RuntimeError> {
        if let Some(error) = self.window.surface_error.take() {
            return Err(error);
        }
        let retries = std::mem::take(&mut self.window.deferred_surface_dismissals);
        let retried = !retries.is_empty();
        for (owner, reason) in retries {
            self.defer_surface_dismissal(owner, reason);
        }
        match self.window.surface_error.take() {
            Some(error) => Err(error),
            None => Ok(!retried || self.window.shared.pending.borrow().is_empty()),
        }
    }

    fn surface_candidate(&self, root: u64) -> Option<Candidate> {
        Some(Candidate {
            root,
            owner: self.presentation_parent_of(root)?,
            kind: self.surface_kind(root)?,
        })
    }
    /// The surfaces that the window's visible components present, in paint
    /// order. Notes the components that take keys without focus on the way.
    fn surface_candidates(&mut self) -> Vec<Candidate> {
        // Reuse the visible walk so an idle command key need not rediscover
        // every child's surface kind. Stacking can differ from navigation
        // order, which matters only if more than one component opts in.
        let mut opt_ins = std::mem::take(&mut self.window.unfocused_keys);
        opt_ins.clear();
        let candidates = self
            .paint_order()
            .into_iter()
            .filter_map(|root| {
                if self.entries[&root].component.receives_unfocused_keys()
                    && !self.in_drag_preview(root)
                {
                    opt_ins.push(root);
                }
                self.surface_candidate(root)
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
        candidates
    }

    /// Gives focus back after an admitted surface ended, unless it has moved
    /// elsewhere: to the opener, else to what is left of the owner.
    fn return_focus(&mut self, ended: &ActiveSurface) -> Result<(), RuntimeError> {
        if !ended.admitted
            || !ended.kind.interactive()
            || self.focus_is_in(ended.root) == Some(false)
        {
            return Ok(());
        }
        let eligible = |id: u64| self.modal_allows(id) && self.takes_surface_focus(id);
        let opener = ended.opener.as_ref().map(|id| id.0.serial);
        let target = opener
            .filter(|id| eligible(*id))
            .or_else(|| self.focus_target_in(ended.owner, eligible));
        if let Some(id) = target.and_then(|target| self.id_of(target)) {
            self.focus_without_reveal(&id)?;
            self.window.restore_focus = false;
        }
        Ok(())
    }

    /// A hidden window presents no candidate, but its open modals are only
    /// suspended: they keep their place and their conflicts.
    fn suspended_modals(&self, old: &[ActiveSurface]) -> Vec<ActiveSurface> {
        if self.window.shared.visible.get() {
            return Vec::new();
        }
        old.iter()
            .filter_map(|surface| {
                let kind = self.surface_kind(surface.root)?;
                (kind.modal() && self.surface_shown(surface.root)).then(|| ActiveSurface {
                    kind,
                    admitted: surface.admitted && surface.kind == kind,
                    ..surface.clone()
                })
            })
            .collect()
    }

    /// Keeps, admits or dismisses one surface, which was `previous` before. The
    /// admitted ones of `open` are still to come in this pass.
    fn sync_surface(
        &mut self,
        candidate: Candidate,
        previous: Option<&ActiveSurface>,
        open: &[ActiveSurface],
    ) -> Result<(), RuntimeError> {
        let Candidate { root, owner, kind } = candidate;
        if kind == SurfaceKind::Notification {
            self.window.surfaces.push(ActiveSurface {
                admitted: true,
                ..ActiveSurface::new(candidate, None)
            });
            return Ok(());
        }
        let valid_anchor = self.entries[&owner].node.has_area();
        if (!valid_anchor && !kind.modal()) || !self.entries[&root].node.has_area() {
            self.window.surfaces.extend(previous.cloned());
            let reason = if valid_anchor {
                SurfaceDismissal::NoSpace
            } else {
                SurfaceDismissal::AnchorClipped
            };
            return self.dismiss_owner(owner, reason);
        }
        if let Some(previous) = previous.filter(|previous| {
            previous.kind == kind
                && previous.admitted
                && !(kind.modal() && self.superseded(previous))
        }) {
            return self.keep_surface(owner, previous);
        }
        if self.modal_conflict(candidate, open) {
            self.dismiss_owner(owner, SurfaceDismissal::ModalConflict)?;
            return Err(RuntimeError::ModalConflict);
        }
        if !self.modal_allows(owner) {
            return self.dismiss_owner(owner, SurfaceDismissal::ModalConflict);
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
        self.surface_admissions += 1;
        let opener = previous.map_or_else(
            || self.window.focus.clone(),
            |surface| surface.opener.clone(),
        );
        self.window.surfaces.push(ActiveSurface {
            admitted: true,
            admission: self.surface_admissions,
            ..ActiveSurface::new(candidate, opener)
        });
        if kind == SurfaceKind::ApplicationDialog {
            self.shared.application_modal.set(Some(root));
            self.cancel_blocked_held();
            let current = self.current_window();
            for window in self.native_windows() {
                if window != current {
                    self.in_window(&window, Self::cancel_input)?;
                }
            }
        }
        self.cancel_blocked_held();
        if kind.interactive() {
            self.take_over_input(root, kind)?;
        }
        Ok(())
    }

    /// Keeps an admitted surface, unless focus left it: a nonmodal surface
    /// loses focus when it moves outside its owner, or out of its root after
    /// having been inside it. Tab from the popup to its own anchor, which lies
    /// in the owner but not in the popup, leaves the popup too.
    fn keep_surface(&mut self, owner: u64, surface: &ActiveSurface) -> Result<(), RuntimeError> {
        let inside = self.focus_is_in(surface.root);
        if surface.kind.nonmodal()
            && (self.focus_is_in(owner) == Some(false)
                || surface.departed
                || (surface.focus_inside && inside == Some(false)))
        {
            return self.dismiss_owner(owner, SurfaceDismissal::FocusLeft);
        }
        self.window.surfaces.push(ActiveSurface {
            focus_inside: inside.unwrap_or(surface.focus_inside),
            departed: false,
            ..surface.clone()
        });
        Ok(())
    }

    /// Whether another modal chain already blocks the scope that a modal
    /// candidate asks for.
    fn modal_conflict(&self, candidate: Candidate, open: &[ActiveSurface]) -> bool {
        let Candidate { root, owner, kind } = candidate;
        if !kind.modal() {
            return false;
        }
        let blocked = self
            .application_modal_roots()
            .any(|active| !self.descendant(owner, active) && root != active);
        let mut competing = self.window.surfaces.iter().chain(open).filter(|s| {
            s.kind.modal() && !self.descendant(s.root, root) && !self.descendant(owner, s.root)
        });
        blocked
            || competing.any(|s| {
                kind != SurfaceKind::ViewDialog
                    || s.kind != SurfaceKind::ViewDialog
                    || self.descendant(owner, s.owner)
                    || self.descendant(s.owner, owner)
            })
            || (kind == SurfaceKind::ApplicationDialog
                && (!self.window.shared.visible.get()
                    || self
                        .parked_windows
                        .values()
                        .flat_map(|window| &window.surfaces)
                        .any(|s| self.is_modal_surface(s.root) && self.surface_shown(s.root))))
    }

    /// Ends the input that a new interactive surface interrupts, and moves
    /// focus into it.
    fn take_over_input(&mut self, root: u64, kind: SurfaceKind) -> Result<(), RuntimeError> {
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
            self.window.shared.focused.clear();
        } else if let Some(captured) = self.window.shared.capture.take()
            && let Some(entry) = self.entries.get_mut(&captured)
        {
            entry.cancel_input();
        }
        self.focus_into_surface(root, kind)?;
        let inside = self.focus_is_in(root) == Some(true);
        let mut surfaces = self.window.surfaces.iter_mut();
        if let Some(admitted) = surfaces.find(|s| s.root == root) {
            admitted.focus_inside = inside;
        }
        Ok(())
    }

    /// Gives a suspended modal of a window that is shown again its focus back.
    fn resume_modal_focus(&mut self) -> Result<(), RuntimeError> {
        // Hiding the window took focus from a modal it only suspended.
        if !self.window.shared.visible.get()
            || !std::mem::take(&mut self.window.resume_modal)
            || self.window.focus.is_some()
        {
            return Ok(());
        }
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
                    self.descendant(id.0.serial, surface.root) && self.modal_allows(surface.root)
                })
            })
            .or_else(|| modals().next())
            .map(|surface| (surface.root, surface.kind));
        match (held, modal) {
            (Some(id), _) if self.can_focus(&id)? => self.focus_without_reveal(&id)?,
            (_, Some((root, kind))) => self.focus_into_surface(root, kind)?,
            _ => {}
        }
        Ok(())
    }

    /// Focuses the first component of a surface that can hold focus, or a
    /// modal's root when none can.
    fn focus_into_surface(&mut self, root: u64, kind: SurfaceKind) -> Result<(), RuntimeError> {
        let target = self.focus_target_in(root, |id| self.takes_surface_focus(id));
        let target = target.or(kind.modal().then_some(root));
        match target.and_then(|target| self.id_of(target)) {
            Some(id) => self.focus_without_reveal(&id),
            None => Ok(()),
        }
    }
    /// The first `eligible` component inside `ancestor`, in paint order. One that
    /// scrolls its content comes after the content.
    pub(super) fn focus_target_in(
        &self,
        ancestor: u64,
        eligible: impl Fn(u64) -> bool,
    ) -> Option<u64> {
        let mut scroller = None;
        for id in self.paint_order() {
            if !self.descendant(id, ancestor) || !eligible(id) {
                continue;
            }
            if !self.entries[&id].component.can_reveal() {
                return Some(id);
            }
            scroller.get_or_insert(id);
        }
        scroller
    }
    fn takes_surface_focus(&self, serial: u64) -> bool {
        self.entries.get(&serial).is_some_and(|entry| {
            entry.node.visible.get()
                && entry.node.in_window(&self.window.shared)
                && !self.tooltip_node(serial)
                && entry.component.focusable()
                && entry.node.has_area()
        })
    }
}
