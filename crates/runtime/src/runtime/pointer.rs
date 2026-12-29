use super::*;
use crate::{InputOutcome, ModalScope, NativeWindowId, PointerEvent, PointerKind};

/// How a direct hit on an active modal surface root's backdrop is classified
/// by [`Runtime::press_target`], returned from
/// [`Component::modal_backdrop`](crate::Component::modal_backdrop).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModalBackdrop {
    /// The backdrop blocks presses behind the modal surface, reporting
    /// [`PressTarget::Blocked`].
    Blocks,
    /// A press on the backdrop dismisses the modal surface, reporting
    /// [`PressTarget::Dismisses`].
    Dismisses,
}

/// What a pointer press at a window-logical point would reach first, returned
/// by [`Runtime::press_target`] without flushing or changing hover, focus,
/// capture or surface state.
///
/// Reflects the last committed layout and currently admitted surfaces. A real
/// press flushes pending updates first, hides shown tooltip help, and may
/// bubble from [`Self::Component`] to ancestors if ignored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PressTarget {
    /// First component whose `pointer_input` would be offered the press.
    ///
    /// When an open submenu sits over its parent menu and the point lies inside
    /// the parent menu, this returns the parent menu component that the press
    /// reaches after dismissing the submenu. A disabled control still reports
    /// `Component` when it intercepts presses at that point.
    Component(WidgetId),
    /// Active pointer-capture owner in this window, wherever the point lies.
    Captured(WidgetId),
    /// Active drag session in this window owns pointer transitions; holds its
    /// source component.
    Drag(WidgetId),
    /// An outside press (or a press on a dismissing modal backdrop such as a
    /// modal quick picker's scrim) would dismiss open surface(s) and be
    /// consumed without reaching components behind them; holds the topmost
    /// dismissed surface root.
    Dismisses(WidgetId),
    /// An active modal surface blocks the press (including an
    /// `ApplicationDialog` in another window, or a press on a dialog's
    /// blocking scrim); holds the blocking modal surface root and its
    /// [`ModalScope`].
    Blocked {
        /// Root component of the blocking modal surface (possibly in another
        /// window for [`ModalScope::Application`]).
        surface: WidgetId,
        /// Scope of the blocking modal surface.
        scope: ModalScope,
    },
    /// Nothing in the window would claim the press (empty background, outside
    /// the viewport, or only pass-through, tooltip or unmeasured components).
    Nothing,
}

impl Runtime {
    /// Reports what a pointer press at `point` (in `window`'s logical
    /// coordinates) would reach first, without flushing or mutating hover,
    /// focus, capture, surfaces or the selected window.
    ///
    /// Follows the same routing precedence as [`Self::pointer_input`] on the
    /// last committed layout: active drag in `window`, cross-window
    /// application modal, topmost interactive surface in `window`, active
    /// pointer capture in `window`, frontmost non-pass-through hit test (with
    /// [`Component::modal_backdrop`](crate::Component::modal_backdrop)
    /// classification for modal scrim hits), and modal fallback. Shown
    /// tooltips are transparent to the query (though a real press hides them).
    /// Components whose geometry has not committed in `window` yet (such as
    /// right after detachment or redocking, before the destination flushes)
    /// are excluded.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown,
    /// [`RuntimeError::ForeignRuntime`] if `window` belongs to another
    /// runtime, [`RuntimeError::Unmounted`] if `window` has been retired, and
    /// [`RuntimeError::Hidden`] if `window` is currently host-hidden.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Constraints, Element, MeasureContext, Point, PressTarget,
    ///     Runtime, Size, UpdateContext, Viewport,
    /// };
    /// use std::time::Duration;
    ///
    /// struct BoxView;
    /// impl Component for BoxView {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), pert_ui::RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, pert_ui::RuntimeError> {
    ///         Ok(Size::from([100, 40]))
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    /// let root = ui.mount_tree(Element::new("box", BoxView))?;
    /// ui.flush(Duration::ZERO)?;
    /// let window = ui.primary_window();
    /// assert_eq!(
    ///     ui.press_target(&window, Point::new(20.0, 20.0)?)?,
    ///     PressTarget::Component(root)
    /// );
    /// assert_eq!(
    ///     ui.press_target(&window, Point::new(250.0, 20.0)?)?,
    ///     PressTarget::Nothing
    /// );
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn press_target(
        &self,
        window: &NativeWindowId,
        point: crate::Point,
    ) -> Result<PressTarget, RuntimeError> {
        if self.shared.is_closed() {
            return Err(RuntimeError::Closed);
        }
        let data = self.window_data(window)?;
        if !data.shared.visible.get() {
            return Err(RuntimeError::Hidden);
        }
        let _guard = self.shared.enter(Phase::Inspect);
        if let Some(source) = self.drag_source_in(data.shared.serial) {
            return Ok(PressTarget::Drag(source));
        }
        if let Some(root) = self.cross_window_application_modal(&data.shared)
            && let Some(surface) = self.id_of(root)
        {
            return Ok(PressTarget::Blocked {
                surface,
                scope: ModalScope::Application,
            });
        }
        match self.classify_surface_press(&data.surfaces, point, false) {
            surfaces::SurfacePress::ModalBlocked { root, scope } => {
                if let Some(surface) = self.id_of(root) {
                    return Ok(PressTarget::Blocked { surface, scope });
                }
            }
            surfaces::SurfacePress::Dismiss {
                consumed_by: Some(topmost),
                ..
            } => {
                if let Some(surface) = self.id_of(topmost) {
                    return Ok(PressTarget::Dismisses(surface));
                }
            }
            surfaces::SurfacePress::Pass | surfaces::SurfacePress::Dismiss { .. } => {}
        }
        if let Some(serial) = data.shared.capture.get()
            && let Some(owner) = self.id_of(serial)
            && self.modal_allows_among(serial, &data.surfaces)
        {
            return Ok(PressTarget::Captured(owner));
        }
        if let Some(serial) = self.pointer_hit_in(data, point)
            && let Some(entry) = self.entries.get(&serial)
        {
            if let Some(kind) = self.active_modal_kind(serial)
                && let Some(scope) = kind.modal_scope()
                && let Some(local) = entry.node.committed_window_to_local(point)
                && let Some(backdrop) = entry.component.modal_backdrop(local)
            {
                let surface = WidgetId(entry.node.clone());
                return Ok(match backdrop {
                    ModalBackdrop::Blocks => PressTarget::Blocked { surface, scope },
                    ModalBackdrop::Dismisses => PressTarget::Dismisses(surface),
                });
            }
            return Ok(PressTarget::Component(WidgetId(entry.node.clone())));
        }
        if let Some((root, scope)) = self.blocking_modal_in(data, point)
            && let Some(surface) = self.id_of(root)
        {
            return Ok(PressTarget::Blocked { surface, scope });
        }
        Ok(PressTarget::Nothing)
    }

    /// Tells components that the pointer came over or left them, now that it hits
    /// `hit`.
    pub(super) fn update_hover_path(&mut self, hit: Option<u64>) {
        let path: Vec<_> = hit
            .into_iter()
            .flat_map(|hit| self.presented_in(hit))
            .map(|entry| entry.node.serial)
            .collect();
        // Diff against the exact set of serials last marked hovered, so hiding,
        // unmounting or reparenting a hovered leaf still clears surviving
        // former ancestors.
        let left = std::mem::replace(&mut self.window.hover_within, path.clone());
        let left = left.into_iter().filter(|serial| !path.contains(serial));
        let changes = left
            .map(|serial| (serial, false))
            .chain(path.iter().map(|serial| (*serial, true)))
            .filter(|(serial, hovered)| {
                let Some(entry) = self.entries.get(serial) else {
                    return false;
                };
                let changed = entry.node.hover_within.replace(*hovered) != *hovered;
                if changed && entry.node.reads.update.hover.get() {
                    entry.node.invalidate(Invalidation::Paint);
                }
                changed
            });
        // Every mark is set before a component hears of its own.
        let changes: Vec<_> = changes.collect();
        for (serial, hovered) in changes {
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry
                    .component
                    .hover_changed(&mut EventContext::new(&entry.node), hovered);
            }
        }
    }

    pub(super) fn pointer_hit(&self, point: crate::Point) -> Option<u64> {
        self.pointer_hit_in(&self.window, point)
    }

    pub(super) fn pointer_hit_in(
        &self,
        window: &native_windows::WindowData,
        point: crate::Point,
    ) -> Option<u64> {
        let _guard = self.shared.enter(Phase::Inspect);
        self.drawing_order_in(&window.shared)
            .into_iter()
            .rev()
            .find_map(|(serial, foreground)| {
                let entry = &self.entries[&serial];
                let local = entry.node.committed_window_to_local(point)?;
                if !entry.node.covers(point)
                    || self.tooltip_node(serial)
                    || !self.modal_allows_among(serial, &window.surfaces)
                    || self.in_drag_preview(serial)
                {
                    return None;
                }
                let hits = if foreground {
                    entry.component.hit_test_foreground(local)
                } else if entry.metadata.pass_through {
                    false
                } else {
                    entry.component.hit_test(local)
                };
                if !hits {
                    return None;
                }
                Some(serial)
            })
    }

    // Documented on `crate::host::HostIntegration::pointer_hits_ui`.
    #[must_use]
    pub(crate) fn pointer_hits_ui(&self, point: crate::Point) -> bool {
        self.pointer_hit(point).is_some()
    }

    // Documented on `crate::host::HostIntegration::interaction_state`.
    #[must_use]
    pub(crate) fn interaction_state(&self) -> crate::InteractionState {
        let _guard = self.shared.enter(Phase::Inspect);
        crate::InteractionState {
            pointer_captured: self.window.shared.capture.get().is_some(),
            pointer_buttons_claimed: !self.window.claimed_buttons.is_empty(),
            dragging: self.drag_in_window(),
            modal_scope: self.modal_scope(),
            focused: self.window.focus.is_some(),
            text_input_active: self.has_text_input_focus(),
        }
    }
    // Documented on `crate::host::HostIntegration::button_presses`.
    pub(crate) fn button_presses(&self) -> std::collections::BTreeMap<crate::PointerButton, u64> {
        self.window.buttons.clone()
    }
    // Documented on `crate::host::HostIntegration::cursor_icon`.
    pub(crate) fn cursor_icon(&self) -> crate::CursorIcon {
        if let Some(icon) = self.drag_cursor() {
            return icon;
        }
        let Some(point) = self.window.shared.pointer_position.get() else {
            return crate::CursorIcon::Default;
        };
        let _guard = self.shared.enter(Phase::Inspect);
        let captured = self.window.shared.capture.get();
        captured
            .or_else(|| self.pointer_hit(point))
            .into_iter()
            .flat_map(|serial| self.presented_in(serial))
            .find_map(|entry| {
                let local = entry.node.window_to_local(point)?;
                entry.component.cursor(local)
            })
            .unwrap_or_default()
    }

    pub(super) fn refresh_hover(&mut self) -> Result<(), RuntimeError> {
        // A drag session suspends ordinary hover and resolves its own target.
        if self.drag_in_window() {
            return Ok(());
        }
        let Some(point) = self.window.shared.pointer_position.get() else {
            return Ok(());
        };
        // A stationary pointer may enter another subregion of the same component
        // after layout (split track, tab title, or a custom widget's hit regions).
        self.pointer_input(PointerEvent::new(point, PointerKind::Move).refreshed())?;
        Ok(())
    }

    /// Applies a pointer transition and dispatches through the frontmost clipped tree.
    ///
    /// While a [drag session](EventContext::start_drag) is active in this window,
    /// transitions drive the session instead: motion resolves the drop target and
    /// moves the preview, the wheel still scrolls what is under the pointer, and
    /// releasing the last button drops or cancels. Ordinary hover, press focus
    /// and tooltips are suspended until the session ends.
    ///
    /// Press focuses the nearest focusable ancestor without scrolling the already
    /// hit target. Explicit focus and keyboard traversal still reveal their target.
    /// When focus is already inside an admitted popover, context menu, submenu
    /// or modal dialog, its root included, and no focusable component lies
    /// between the target and that surface's root, focus stays where it is, as
    /// [`Component::focusable`] describes: the press does not close a popup or
    /// leave a view dialog by moving focus out, and a press inside a window or
    /// application dialog returns the outcome of its dispatch instead of
    /// [`RuntimeError::ModalBlocked`] for an ancestor the dialog blocks. Focus
    /// outside the surface takes the ordinary walk.
    /// Ignored events bubble toward
    /// the root; they never fall through to covered siblings. Capture is released
    /// after the last physical button goes up or the owner loses context. Input
    /// state is updated even if a callback returns an error. Coordinates are logical
    /// window pixels; the platform adapter handles native DPI and wheel units.
    ///
    /// Before dispatch, the runtime settles queued computations and flushes
    /// pending readers in this window, including during drag and drop.
    /// The event is delivered at once and its recipient writes what its own
    /// rules write, as [`Self::text_input`] describes; the tree, derived
    /// bindings and layout show the result after the next [`Self::flush`].
    /// A click is a press and a release at one point inside the target's
    /// [`Self::bounds`], which are known once a flush has laid it out; a
    /// component scrolled out of view or inside a closed container is revealed
    /// first with [`Self::reveal`]. [`Driver::click`](crate::testing::Driver::click)
    /// does all of this.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use std::time::Duration;
    ///
    /// struct ClickTarget(Signal<i32>);
    /// impl Component for ClickTarget {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(80.0, 32.0)?)
    ///     }
    ///     fn pointer_input(&mut self, _: &mut EventContext, event: PointerEvent)
    ///         -> Result<InputOutcome, RuntimeError> {
    ///         match event.kind() {
    ///             PointerKind::Press(PointerButton::Primary) => Ok(InputOutcome::Handled),
    ///             PointerKind::Release(PointerButton::Primary) => {
    ///                 self.0.update(|n| *n += 1)?;
    ///                 Ok(InputOutcome::Handled)
    ///             }
    ///             _ => Ok(InputOutcome::Ignored),
    ///         }
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let clicks = ui.signal(0);
    /// let button = ui.mount_tree(Element::new("add", ClickTarget(clicks.clone())))?;
    /// ui.flush(Duration::ZERO)?; // lays the button out
    /// let middle = ui.bounds(&button)?.ok_or("not laid out")?.center();
    /// for kind in [
    ///     PointerKind::Press(PointerButton::Primary),
    ///     PointerKind::Release(PointerButton::Primary),
    /// ] {
    ///     ui.pointer_input(PointerEvent::new(middle, kind))?;
    /// }
    /// assert_eq!(clicks.get()?, 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Propagates pending update/layout errors, callback errors (including those of
    /// the flush that delivers a notification the event requested) and phase
    /// restrictions.
    /// Older or external notification failures, and collective settlement errors
    /// without a uniquely attributable request, propagate without cancelling the
    /// current capture or drag. A failure attributable to this dispatch cancels it.
    /// If a preflush prevents the last held button's release from reaching its
    /// capture owner, cleanup still ends that owner's gesture.
    /// A previous recipient's focus-loss error is returned after delivering the
    /// press to its new target, without canceling that target's successful capture.
    pub fn pointer_input(&mut self, event: PointerEvent) -> Result<InputOutcome, RuntimeError> {
        self.host_dispatch_pointer(event)
            .map(|dispatch| dispatch.outcome)
    }

    // Documented on `crate::host::HostIntegration::dispatch_pointer`.
    pub(crate) fn host_dispatch_pointer(
        &mut self,
        event: PointerEvent,
    ) -> Result<crate::PointerDispatch, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(event.kind().operation(), None, "");
        self.shared.writable()?;
        let notifications = super::notify::InputNotificationGuard::new(self.shared.clone());
        notifications.activate();
        let terminal = matches!(event.kind(), PointerKind::Release(button)
            if self.window.buttons.contains_key(&button) && self.window.buttons.len() == 1);
        if self.drag_in_window() {
            let dispatch = self.drag_pointer(event)?;
            // A notification a participant requested fails the session as the
            // participant's own error would.
            if let Err(error) = self.deliver_input_notifications() {
                if notifications.cancel_on_error(terminal) && self.drag.is_some() {
                    self.fail_drag(&error);
                }
                return Err(error);
            }
            return Ok(dispatch);
        }
        let owner = self.window.shared.capture.get();
        if let Some(serial) = owner
            && let Some(entry) = self.entries.get(&serial)
        {
            entry.node.input_cancelled.set(false);
        }
        // Help errors belong to this event: a refresh move dispatched from a
        // flush inside it reports only its own.
        let outer_help_errors = std::mem::take(&mut self.window.help_errors);
        let result = self.pointer_transition(event);
        // A source that called `start_drag` in this dispatch: adopt its session
        // now, so the very next transition is already routed as a drag.
        let result = match (result, self.service_drag()) {
            (Ok(mut dispatch), Ok(())) => {
                if self.drag_in_window() {
                    dispatch.claimed_by_ui = true;
                    if let PointerKind::Press(button) = event.kind() {
                        self.window.claimed_buttons.insert(button);
                    }
                }
                Ok(dispatch)
            }
            (Err(error), _) | (Ok(_), Err(error)) => Err(error),
        };
        // A notification the event requested fails like the event itself.
        let result =
            result.and_then(|dispatch| self.deliver_input_notifications().map(|()| dispatch));
        if result.is_err()
            && notifications.cancel_on_error(terminal)
            && let Some(serial) = self.window.shared.capture.get().or(owner)
            && let Some(entry) = self.entries.get_mut(&serial)
            && !entry.node.input_cancelled.get()
        {
            entry.cancel_input();
            entry.node.invalidate(Invalidation::Paint);
        }
        // A help owner's failed dismissal waited outside the dispatch and its
        // notifications, so it neither took the press nor cancelled a capture.
        let help_errors = std::mem::replace(&mut self.window.help_errors, outer_help_errors);
        self.window.focus_errors.extend(help_errors);
        // A previous focus recipient's failure must not swallow this event or
        // cancel the new recipient's capture. Deliver it after normal dispatch.
        if result.is_ok()
            && let Some(error) = self.window.focus_errors.pop_front()
        {
            return Err(error);
        }
        result
    }
    /// Notes what a transition does to the held buttons. Returns whether it
    /// releases one that the UI claimed.
    pub(super) fn note_buttons(&mut self, event: PointerEvent) -> bool {
        let window = &mut self.window;
        let mut released_claimed = false;
        match event.kind() {
            PointerKind::Press(button) => {
                window.presses = window.presses.wrapping_add(1);
                window.buttons.insert(button, window.presses);
            }
            PointerKind::Release(button) => {
                window.buttons.remove(&button);
                released_claimed = window.claimed_buttons.remove(&button);
            }
            _ => {}
        }
        window.shared.held_buttons.set(window.buttons.len());
        released_claimed
    }
    /// The last release ends capture and every claim.
    fn end_released_capture(&mut self) {
        if self.window.buttons.is_empty() {
            self.window.shared.capture.set(None);
            self.window.claimed_buttons.clear();
        }
    }
    fn pointer_transition(
        &mut self,
        event: PointerEvent,
    ) -> Result<crate::PointerDispatch, RuntimeError> {
        const CONSUMED: crate::PointerDispatch = crate::PointerDispatch {
            outcome: InputOutcome::Handled,
            claimed_by_ui: true,
        };
        // Preserve capture ownership until pending zoom/density cancellation,
        // including the last release of a nonfocusable captured component.
        let geometry = self.settle_geometry();
        let released_claimed = self.note_buttons(event);
        let captured = self.window.shared.capture.get();
        // Physical release bookkeeping also survives failed layout/hover callbacks.
        self.end_released_capture();
        if let PointerKind::Release(button) = event.kind()
            && self.window.dismissed_buttons.remove(&button)
        {
            return geometry.map(|()| CONSUMED);
        }
        geometry?;
        self.prepare_input(false)?;
        let position = event.inside();
        if self.surface_pointer(event)? {
            if let PointerKind::Press(button) = event.kind() {
                self.window.claimed_buttons.insert(button);
            }
            // A press an interactive surface consumed still hides help.
            let hit = position.and_then(|point| self.pointer_hit(point));
            let help_errors = self.help_press(event, hit);
            self.window.help_errors.extend(help_errors);
            return Ok(CONSUMED);
        }
        if self.window.shared.layout_pending.get() {
            self.flush_now()?;
        }
        self.window.shared.pointer_position.set(position);
        let hit = position.and_then(|point| self.pointer_hit(point));
        self.update_hover_path(hit);
        // After hover moved to the target and before focus does, so the
        // suppression sees the pointer over the pressed anchor. Failures wait
        // until the press has reached its target.
        let help_errors = self.help_press(event, hit);
        self.window.help_errors.extend(help_errors);
        let target = hit.and_then(|serial| self.id_of(serial));
        let old = std::mem::replace(&mut self.window.pointer_target, target)
            .filter(|id| id.0.mounted.get() && id.0.visible.get());
        if let Some(old) = old
            && Some(old.0.serial) != hit
        {
            self.deliver_pointer_to(
                old.0.serial,
                PointerEvent::new(event.position(), PointerKind::Leave),
            )?;
        }
        // Revalidate capture after pre-dispatch flushes so a component
        // unmounted during flush cannot be retargeted (and a final release
        // still reaches a surviving capture owner).
        let captured = if self.window.buttons.is_empty() {
            captured
        } else {
            self.window.shared.capture.get()
        }
        .filter(|serial| self.entries.contains_key(serial));
        let target = captured.or(hit);
        let elsewhere = captured.is_some() && captured != hit;
        self.window.shared.captured_elsewhere.set(elsewhere);
        let blocked = |ui: &Self| {
            position.is_some_and(|point| ui.blocking_modal_in(&ui.window, point).is_some())
        };
        let press_claimed =
            matches!(event.kind(), PointerKind::Press(_)) && (target.is_some() || blocked(self));
        if let PointerKind::Press(button) = event.kind()
            && press_claimed
        {
            // Latch ownership before callbacks run so a failing press callback
            // does not surrender later moves and the matching release to the host.
            self.window.claimed_buttons.insert(button);
        }
        let result = match target {
            Some(serial) => self.deliver_transition(serial, event),
            None => Ok(InputOutcome::Ignored),
        };
        self.end_released_capture();
        if elsewhere && self.window.shared.capture.get().is_none() {
            // What the pointer now rests on has not heard of it.
            self.window.shared.stack_hover_pending.set(true);
        }
        let outcome = result?;
        let handled = outcome == InputOutcome::Handled;
        let blocked = blocked(self);
        let owned = !self.window.claimed_buttons.is_empty()
            || captured.is_some()
            || self.window.shared.capture.get().is_some();
        let claimed_by_ui = match event.kind() {
            PointerKind::Press(button) => {
                let claimed = press_claimed || handled || blocked;
                if claimed {
                    self.window.claimed_buttons.insert(button);
                }
                claimed
            }
            PointerKind::Release(_) => released_claimed,
            // Held buttons alone decide whose drag this is.
            PointerKind::Move if !self.window.buttons.is_empty() => owned,
            PointerKind::Move | PointerKind::Scroll(_) | PointerKind::Pinch(_) => {
                handled || owned || hit.is_some() || blocked
            }
            PointerKind::Leave => handled || owned,
        };
        Ok(crate::PointerDispatch {
            outcome,
            claimed_by_ui,
        })
    }
    /// Delivers a transition to its target. A press without capture first moves
    /// focus as [`Self::focus_pressed`] decides.
    fn deliver_transition(
        &mut self,
        serial: u64,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(event.kind(), PointerKind::Press(_))
            && self.window.shared.capture.get().is_none()
        {
            self.focus_pressed(serial)?;
        }
        self.shared.input_dispatched();
        #[cfg(debug_assertions)]
        {
            let settled = event.is_refresh() && !self.refresh_work_pending();
            self.flush_state.refresh_handler.set(None);
            let outcome = self.deliver_pointer_to(serial, event);
            if settled && self.refresh_work_pending() {
                // Name the component that handled it, else the target.
                let recipient = self.flush_state.refresh_handler.take().unwrap_or(serial);
                *self
                    .flush_state
                    .refresh_work
                    .borrow_mut()
                    .entry(recipient)
                    .or_default() += 1;
            }
            outcome
        }
        #[cfg(not(debug_assertions))]
        self.deliver_pointer_to(serial, event)
    }
    #[cfg(debug_assertions)]
    fn refresh_work_pending(&self) -> bool {
        !self.window.shared.pending.borrow().is_empty()
            || self.window.shared.layout_pending.get()
            || !self.shared.computations.borrow().is_empty()
    }
    /// Moves focus to what a press on `serial` focuses, and settles what that
    /// changed before the press is delivered.
    fn focus_pressed(&mut self, serial: u64) -> Result<(), RuntimeError> {
        self.select_content_target(serial);
        self.raise_ancestors(serial);
        let queued = self.window.focus_errors.len();
        let focus_error = self
            .press_focus(serial)
            .and_then(|id| self.focus_without_reveal(&id).err());
        // A focus-loss save can change this target's binding. Refresh
        // retained content/geometry before using it for the press (e.g.
        // caret placement). Defer its callback error until dispatch.
        // Errors the transfer queued after its first wait with it, so
        // the refresh below cannot take one and skip the press.
        let transfer_errors: Vec<_> = self.window.focus_errors.drain(queued..).collect();
        let prepared = self.flush_now();
        self.window.focus_errors.extend(focus_error);
        self.window.focus_errors.extend(transfer_errors);
        prepared
    }
    /// The nearest focusable component at or around a pressed one, or `None`
    /// when the press leaves focus where it is.
    fn press_focus(&self, serial: u64) -> Option<WidgetId> {
        let focused = self.window.focus.as_ref().map(|id| id.0.serial);
        for entry in self.presented_in(serial) {
            let current = entry.node.serial;
            if entry.component.focusable() {
                return Some(WidgetId(entry.node.clone()));
            }
            let Some(focused) = focused.filter(|focused| self.descendant(*focused, current)) else {
                continue;
            };
            // A press on a pressed component that is not focusable but
            // holds focus inside it, such as the caption of a row whose
            // editor is typing, leaves focus where it is. Ancestors
            // passed on the way up do not: a press on other content
            // still moves focus.
            let caption = current == serial && focused != serial;
            // Focus already inside an admitted interactive surface,
            // its root included, stays there: the walk would otherwise
            // leave the surface for a focusable ancestor outside it,
            // which dismisses a popup, leaves a view dialog or is
            // refused by a window or application dialog. A root that
            // does not hold focus is passed, so an enclosing
            // menu's root can still stop a press on its submenu.
            if caption || self.admitted_interactive_surface(current) {
                return None;
            }
        }
        None
    }

    pub(super) fn deliver_pointer_to(
        &mut self,
        mut serial: u64,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        loop {
            if !self.modal_allows(serial) {
                return Ok(InputOutcome::Handled);
            }
            let Some(entry) = self.entries.get_mut(&serial) else {
                return Ok(InputOutcome::Ignored);
            };
            if !entry.node.visible.get() {
                return Ok(InputOutcome::Ignored);
            }
            let _timing =
                self.shared
                    .profiler
                    .span(event.kind().operation(), Some(serial), &entry.key);
            // A new delivered event can acquire a new context after a successful
            // geometry reset. Leave only clears hover; attaching a gesture or
            // capture explicitly clears the cancellation marker even during Leave.
            if event.kind() != PointerKind::Leave {
                entry.node.input_cancelled.set(false);
            }
            let delivered = event.for_scale(entry.node.scale.get());
            let result = entry
                .component
                .pointer_input(&mut EventContext::new(&entry.node), delivered);
            if result.is_err()
                && !entry.node.input_cancelled.get()
                && (self.window.shared.capture.get() == Some(serial)
                    || entry.node.gestures.any(|_| true))
            {
                entry.cancel_input();
                entry.node.invalidate(Invalidation::Paint);
            }
            let result = result?;
            if result == InputOutcome::Handled {
                #[cfg(debug_assertions)]
                if event.is_refresh() {
                    self.flush_state.refresh_handler.set(Some(serial));
                }
                return Ok(result);
            }
            match entry.node.presentation_parent_serial() {
                Some(parent) => serial = parent,
                None => return Ok(result),
            }
        }
    }
}
