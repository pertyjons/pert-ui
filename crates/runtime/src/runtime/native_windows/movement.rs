//! Moving a view into a window of its own and back.

use crate::runtime::{
    EventContext, Invalidation, Runtime, RuntimeError, WidgetId,
    native_windows::{
        NativeWindowId, NativeWindowOptions,
        state::{WindowData, WindowShared},
    },
    settings::effective,
    surfaces::ActiveSurface,
};
use std::{collections::BTreeSet, rc::Rc};

/// Rejects a view whose description forbids its own native window, reading
/// the permission's current value. Re-docking an already detached view stays
/// available regardless of a later refusal.
pub(super) fn permitted(view: &WidgetId) -> Result<(), RuntimeError> {
    if view.0.detachable.borrow().get_in(&view.0.shared)? {
        Ok(())
    } else {
        Err(RuntimeError::NotDetachable)
    }
}

/// Validated presentation movement awaiting native window/surface preparation.
///
/// Dropping this token leaves the view unchanged. The native host prepares all
/// resources before calling
/// [`HostIntegration::commit_detach`](crate::host::HostIntegration::commit_detach), which
/// revalidates identity
/// and modality and applies focus-loss cleanup. Tokens are UI-local and single-use.
#[must_use = "dropping the token leaves the movement uncommitted"]
pub struct PreparedDetach {
    view: WidgetId,
    source: NativeWindowId,
    destination: NativeWindowId,
    options: NativeWindowOptions,
}
/// Shows the moved view, its source and reserved destination and the options.
impl std::fmt::Debug for PreparedDetach {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedDetach")
            .field("view", &self.view)
            .field("source", &self.source)
            .field("destination", &self.destination)
            .field("options", &self.options)
            .finish()
    }
}
impl PreparedDetach {
    /// Reserved, not-yet-mounted destination identity for native preparation.
    pub fn destination(&self) -> NativeWindowId {
        self.destination.clone()
    }
    /// Options validated before the native host allocates resources.
    pub fn options(&self) -> &NativeWindowOptions {
        &self.options
    }
}

impl Runtime {
    /// The components inside `view`, itself included.
    fn subtree_of(&self, view: &WidgetId) -> BTreeSet<u64> {
        let serials = self.entries.keys().copied();
        serials
            .filter(|serial| self.descendant(*serial, view.0.serial))
            .collect()
    }
    /// Runs `act`, which ends in another window when it succeeds.
    fn keep_selection_on_error<T, E>(
        &mut self,
        act: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let previous = self.current_window();
        act(self).inspect_err(|_| self.restore_selection(&previous))
    }
    // Documented on `crate::host::HostIntegration::prepare_detach`.
    pub(crate) fn prepare_detach(
        &mut self,
        view: &WidgetId,
        options: NativeWindowOptions,
    ) -> Result<PreparedDetach, RuntimeError> {
        self.shared.writable()?;
        self.check(view)?;
        permitted(view)?;
        self.validate_move(view)?;
        if view.0.detached.get() {
            return Err(RuntimeError::AlreadyDetached);
        }
        self.window_serial = self
            .window_serial
            .checked_add(1)
            .ok_or(RuntimeError::Exhausted)?;
        let destination = WindowShared::new(self.window_serial, Rc::downgrade(&self.shared));
        destination.mounted.set(false);
        Ok(PreparedDetach {
            view: view.clone(),
            source: self.window_of(view)?,
            destination: NativeWindowId(destination),
            options,
        })
    }
    pub(super) fn validate_move(&self, view: &WidgetId) -> Result<(), RuntimeError> {
        self.check(view)?;
        if !view.0.visible.get() {
            return Err(RuntimeError::Hidden);
        }
        // Inspect current component declarations too: a just-opened dialog may
        // not yet have reached surface admission/layout.
        for serial in self.subtree_of(view) {
            let entry = &self.entries[&serial];
            if self.is_modal_surface(serial)
                && let Some(parent) = entry.node.presentation_parent_serial()
                && self.entries[&parent].component.child_visible(&entry.key)
            {
                return Err(RuntimeError::ModalBlocked);
            }
        }
        Ok(())
    }

    /// Ends the moved subtree's part in its source window's input, leaving the
    /// rest of that window alone: no native focus loss happened, so held keys,
    /// modifiers, pointer buttons, capture and surfaces owned outside the subtree
    /// continue. Returns the focused component inside the subtree, if any.
    fn movement_cleanup(&mut self, view: &WidgetId) -> Result<Option<WidgetId>, RuntimeError> {
        let source = self.window_of(view)?;
        self.cancel_held_subtree(view.0.serial, crate::HeldCancellation::PresentationMoved);
        self.select_window(&source)?;
        let moved = self.subtree_of(view);
        let focus = self.window.focus.clone();
        let focus = focus.filter(|focus| moved.contains(&focus.0.serial));
        if let Some(focused) = &focus {
            self.release_moved_focus(focused);
        }
        // Ancestors inside the view that were told focus is within them, with
        // focus already cleared silently, leave this window's record; they are
        // not told later from here, and the other window keeps its own.
        self.window
            .focus_within
            .retain(|serial| !moved.contains(serial));
        self.window.shared.withdraw_focus_request(&moved);
        let captured = self.window.shared.capture.get();
        let captured = captured.is_some_and(|serial| moved.contains(&serial));
        let pointed = &self.window.pointer_target;
        let pointed = pointed
            .as_ref()
            .is_some_and(|target| moved.contains(&target.0.serial));
        if pointed {
            self.update_hover_path(None);
            self.window.pointer_target = None;
            self.window.shared.pointer_position.set(None);
        }
        // A press the moved content received must not complete elsewhere: its
        // release is swallowed. A press owned outside the UI (such as a host
        // drag passing across the view) continues unclaimed.
        if captured || pointed {
            self.window
                .dismissed_buttons
                .extend(self.window.claimed_buttons.iter().copied());
        }
        let source = self.shared.drag_source.get();
        if self.drag_in_window() && source.is_some_and(|serial| moved.contains(&serial)) {
            self.cancel_drag_infallibly();
        }
        if let Some(error) = self.window.focus_errors.pop_front() {
            return Err(error);
        }
        for serial in moved {
            self.dismiss_owner(serial, crate::SurfaceDismissal::WindowFocusLost)?;
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry.cancel_input_once();
            }
        }
        self.apply_requested_removals()?;
        self.validate_move(view)?;
        Ok(focus)
    }

    /// Drops what the selected window still keeps about a subtree that leaves
    /// it, once nothing can refuse the move: a surface record would focus its
    /// opener, a fallback the view itself, and a waiting dismissal would close
    /// a surface, all in the window the subtree moved to.
    fn forget_moved_subtree(&mut self, view: &WidgetId) {
        let moved = self.subtree_of(view);
        let window = &mut self.window;
        // A cancelled component can ask for focus after the cleanup dropped
        // an earlier request.
        window.shared.withdraw_focus_request(&moved);
        let (left, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut window.surfaces)
            .into_iter()
            .partition(|s| moved.contains(&s.root) || moved.contains(&s.owner));
        window.surfaces = kept;
        // An opener that stays in this window gets focus back, as when its surface
        // closes in place.
        if window.focus.is_none()
            && window.shared.requested_focus().is_none()
            && let Some(opener) = left
                .iter()
                .rev()
                .filter_map(ActiveSurface::focus_after)
                .find(|opener| {
                    !moved.contains(&opener.0.serial) && opener.0.in_window(&window.shared)
                })
        {
            window.shared.request_focus(&opener.0, false);
        }
        window
            .deferred_surface_dismissals
            .retain(|owner, _| !moved.contains(owner));
        window.focus_fallback.retain(|node| {
            node.upgrade()
                .is_some_and(|node| !moved.contains(&node.serial))
        });
        window.unfocused_keys.retain(|id| !moved.contains(id));
        window.help_sides.retain(|help| !moved.contains(&help));
    }

    /// Applies ordinary focus-loss policy to a focused component that moves
    /// away: `focus_lost` runs (a valid numeric draft saves), its IME session,
    /// timers, capture and gestures end, and the source window keeps no focus.
    /// A `focus_lost` error is queued like a native focus loss's.
    fn release_moved_focus(&mut self, focused: &WidgetId) {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Focus, None, "");
        self.window.restore_focus = false;
        self.window.focus = None;
        self.window.shared.focused.clear();
        // It ends before `focus_lost`, so the subtree-wide cancellation that
        // follows does not cancel this component a second time.
        if let Err(error) = self.leave_focus(&focused.0, true) {
            self.window.focus_errors.push_back(error);
        }
        // Runs before the presentation moves; the source window keeps no
        // focus, so every ancestor told it had focus within loses it.
        let leaving = self.notified_focus_chain();
        self.window.focus_within.clear();
        let errors = self.notify_focus_within(leaving, false);
        self.window.focus_errors.extend(errors);
        self.shared.record(crate::EventKind::Focus, None, None, || {
            crate::EventStatus::Succeeded
        });
    }
    // Documented on `crate::host::HostIntegration::commit_detach`.
    pub(crate) fn commit_detach(
        &mut self,
        prepared: PreparedDetach,
    ) -> Result<NativeWindowId, RuntimeError> {
        self.shared.writable()?;
        self.keep_selection_on_error(|ui| ui.commit_detach_selected(prepared))
    }
    fn commit_detach_selected(
        &mut self,
        prepared: PreparedDetach,
    ) -> Result<NativeWindowId, RuntimeError> {
        permitted(&prepared.view)?;
        self.validate_move(&prepared.view)?;
        if self.window_of(&prepared.view)? != prepared.source || prepared.view.0.detached.get() {
            return Err(RuntimeError::StalePresentation);
        }
        // Admission must use the current zoom, which can change after prepare.
        // Reject geometry before releasing focus/capture or moving ownership.
        let native = crate::Viewport::new(
            prepared.options.size.width(),
            prepared.options.size.height(),
            1.0,
        )?;
        effective(native, self.shared.zoom.get())?;
        let focus = self.movement_cleanup(&prepared.view)?;
        if self.window_of(&prepared.view)? != prepared.source {
            return Err(RuntimeError::StalePresentation);
        }
        // Cleanup callbacks may change global settings. Validate the resulting
        // scale once more before the destination becomes a mounted owner.
        let viewport = effective(native, self.shared.zoom.get())?;
        let mut window = WindowData::new(prepared.destination.0.clone());
        window.shared.native_viewport.set(native);
        window.shared.change_viewport(viewport);
        window.shared.mounted.set(true);
        window.detached_root = Some(prepared.view.clone());
        window.return_focus = focus;
        let title = Some(prepared.options.title().to_owned());
        window.shared.opening_title.replace(title.clone());
        window.shared.title.replace(title);
        window.options = Some(prepared.options);
        self.shared.windows.add(Rc::downgrade(&window.shared));
        self.parked_windows.insert(window.shared.serial, window);
        self.forget_moved_subtree(&prepared.view);
        prepared.view.0.detached.set(true);
        self.move_presentation(&prepared.view, &prepared.destination);
        // Its own window shows it at that window's scale, outside any view transform.
        let serial = prepared.view.0.serial;
        self.apply_view_scale(serial, self.inherited_scale(serial));
        if let Some(parent) = prepared.view.0.logical_parent() {
            parent.invalidate(Invalidation::Layout);
        }
        self.select_window(&prepared.destination)?;
        self.refresh_visibility(prepared.view.0.serial, true);
        self.window.shared.command_target.set(&prepared.view.0);
        Ok(prepared.destination)
    }
    fn move_presentation(&mut self, view: &WidgetId, destination: &NativeWindowId) {
        for serial in self.subtree_of(view) {
            let node = &self.entries[&serial].node;
            let old = node.window();
            old.pending.borrow_mut().remove(&serial);
            // The destination does not inherit a queued measurement: the
            // invalidation below empties the node's measurements, so its
            // next one there counts as changed.
            #[cfg(debug_assertions)]
            old.measure_changes.borrow_mut().remove(&serial);
            old.scene_dirty.set(true);
            old.layout_pending.set(true);
            node.stop_deadline();
            node.stop_timer();
            *node.window.borrow_mut() = destination.0.clone();
            #[cfg(debug_assertions)]
            self.validator.relocate(
                serial,
                destination.0.serial,
                node.presentation_parent_serial(),
            );
            node.invalidate(Invalidation::Layout);
        }
    }
    // Documented on `crate::host::HostIntegration::redock`.
    pub(crate) fn redock(&mut self, window: &NativeWindowId) -> Result<(), RuntimeError> {
        self.return_view(window).map_err(ReturnFailure::into_error)
    }
    pub(super) fn return_view(&mut self, window: &NativeWindowId) -> Result<(), ReturnFailure> {
        self.shared.writable()?;
        self.keep_selection_on_error(|ui| ui.redock_selected(window))
    }
    // Returns whether the destination is visible and may regain focus.
    pub(super) fn admit_return(
        &self,
        view: &WidgetId,
        destination: &NativeWindowId,
    ) -> Result<bool, RuntimeError> {
        if !self.contains_window(destination) {
            return Err(RuntimeError::Unmounted);
        }
        let parent = view.0.logical_parent();
        if let Some(owner) = &parent {
            self.check(&WidgetId(owner.clone()))?;
        }
        if destination.0.visible.get() && parent.as_ref().is_none_or(|p| p.visible.get()) {
            return Ok(true);
        }
        if let Some(owner) = parent
            && self.entries[&owner.serial]
                .component
                .accepts_hidden_redock(view)
        {
            return Ok(false);
        }
        Err(RuntimeError::Hidden)
    }

    fn redock_selected(&mut self, window: &NativeWindowId) -> Result<(), ReturnFailure> {
        self.select_window(window)?;
        let view = self
            .window
            .detached_root
            .clone()
            .ok_or(RuntimeError::NotDetached)?;
        self.validate_move(&view)?;
        let destination = self.return_destination(&view);
        self.admit_return(&view, &destination)?;
        self.movement_cleanup(&view)?;
        // Cleanup callbacks can hide or retire the destination.
        let visible = self
            .admit_return(&view, &destination)
            .map_err(ReturnFailure::Refused)?;
        // The detached window is retired below; a session in it ends first.
        if self.drag_in_window() {
            self.cancel_drag_infallibly();
        }
        let focus = self.window.return_focus.clone();
        self.move_presentation(&view, &destination);
        view.0.detached.set(false);
        self.apply_view_scale(view.0.serial, self.inherited_scale(view.0.serial));
        self.select_window(&destination)?;
        self.retire_window(window);
        if let Some(parent) = view.0.logical_parent() {
            if let Some(entry) = self.entries.get_mut(&parent.serial) {
                entry
                    .component
                    .child_redocked(&mut EventContext::new(&parent), &view);
            }
            parent.invalidate(Invalidation::Layout);
            self.refresh_child_visibility(parent.serial);
        } else {
            self.refresh_visibility(view.0.serial, self.window.shared.visible.get());
        }
        if visible
            && let Some(focus) = focus
                .filter(|f| f.0.mounted.get() && f.0.visible.get() && f.0.in_window(&destination.0))
        {
            self.window.shared.request_focus(&focus.0, false);
        }
        Ok(())
    }
    /// The window a detached view returns to: its owner's, or the main one.
    pub(super) fn return_destination(&self, view: &WidgetId) -> NativeWindowId {
        view.0.logical_parent().map_or_else(
            || self.primary_window(),
            |parent| NativeWindowId(parent.window()),
        )
    }
    pub(in crate::runtime) fn retire_window(&mut self, window: &NativeWindowId) {
        window.0.mounted.set(false);
        self.remove_window_commands(window);
        // The selected window survives both retirement callers. Preserve its
        // queue first, then append the retired window's undelivered causes.
        if let Some(mut retired) = self.parked_windows.remove(&window.0.serial) {
            if self.shared.shutting_down.get() {
                self.shutdown_errors.extend(retired.drain_cleanup_errors());
            } else {
                self.window
                    .focus_errors
                    .extend(retired.drain_cleanup_errors());
            }
        }
        // Remove registry weak references too: retaining a stale public identity
        // must not make later theme/zoom work visit a retired presentation root.
        self.shared.windows.retain(|window| window.mounted.get());
    }
}

/// Why a detached view did not return.
pub(super) enum ReturnFailure {
    /// The cleanup before the move left no window that takes the view.
    Refused(RuntimeError),
    /// The return was refused before that, or a callback failed.
    Failed(RuntimeError),
}
impl From<RuntimeError> for ReturnFailure {
    fn from(error: RuntimeError) -> Self {
        Self::Failed(error)
    }
}
impl ReturnFailure {
    fn into_error(self) -> RuntimeError {
        match self {
            Self::Refused(error) | Self::Failed(error) => error,
        }
    }
}
