//! Keyboard focus: admission, transfer notifications and fallback.

use super::{
    Runtime,
    component::Invalidation,
    context::EventContext,
    error::RuntimeError,
    node::{FocusRequest, Node, WidgetId},
};
use std::rc::{Rc, Weak};

impl Runtime {
    /// Current component input focus, or `None` after context loss.
    #[must_use]
    pub fn focused(&self) -> Option<WidgetId> {
        self.window.focus.clone()
    }

    /// Focuses a visible component, resetting the previous input/edit context.
    ///
    /// Physical held keys stay tracked during an in-window focus transfer. The new
    /// component receives only subsequent events, not fabricated key-downs.
    /// Scrollable ancestors reveal the target; pointer presses focus their hit
    /// target without this additional scrolling, and each ancestor that
    /// scrolls is settled by a flush before this returns.
    ///
    /// This is the low-level focus operation: unlike keyboard traversal and
    /// pointer presses, it also focuses a component whose
    /// [`Component::focusable`](crate::Component::focusable) is false, as that method documents. To reveal
    /// a hidden target first, use [`Self::reveal_and_focus`].
    ///
    /// Focusing a component of another window selects that window. A refused
    /// target leaves the selected window and its focus unchanged.
    ///
    /// Focus does not move a text editor's caret or selection: they stay where
    /// the editor's last edit or movement left them, which is the start of the
    /// text for an editor not edited since it was mounted or since its binding
    /// was written from outside. Typed text is inserted there. A pointer press
    /// places the caret where it lands; to replace the text, select it all
    /// first with [`TextCommand::SelectAll`](crate::TextCommand::SelectAll)
    /// through [`Self::text_command`].
    ///
    /// # Errors
    /// Before anything changes: a runtime phase error (see [`Runtime`]);
    /// [`RuntimeError::ForeignRuntime`] for an ID of another runtime;
    /// [`RuntimeError::Unmounted`] for an unmounted one;
    /// [`RuntimeError::Hidden`] for a hidden component; and
    /// [`RuntimeError::ModalBlocked`] for one a modal surface blocks.
    ///
    /// After the transfer has completed, with focus on the target, the
    /// callbacks' errors are forwarded. The first error of the previous
    /// recipient's [`Component::focus_lost`](crate::Component::focus_lost) and of
    /// [`Component::focus_within_changed`](crate::Component::focus_within_changed) on the ancestors focus leaves and
    /// then enters is returned, and later ones are queued for later
    /// [`Self::flush`] calls. Revealing the target then forwards an error of
    /// an ancestor's [`Component::reveal`](crate::Component::reveal) or of the flush that settles a
    /// scrolled ancestor; such an error is returned, and a callback error
    /// that would have been returned is queued ahead of the later ones.
    pub fn focus(&mut self, id: &WidgetId) -> Result<(), RuntimeError> {
        let previous = self.current_window();
        self.select_window(&self.window_of(id)?)?;
        if let Err(error) = self.admit_input(id) {
            self.restore_window(&previous)?;
            return Err(error);
        }
        self.focus_with_reveal(id, true)
    }

    /// Whether `id` can take focus now: the component is mounted, visible,
    /// focusable by its own [`Component::focusable`](crate::Component::focusable) (a disabled built-in
    /// control is not), and no modal surface of its window blocks it.
    ///
    /// [`Self::focus`] refuses only the hidden, unmounted and modal-blocked
    /// cases and focuses a component whose `focusable` is false. A host that
    /// gives focus back to a component it took focus from asks this first,
    /// so a component disabled meanwhile stays unfocused. It is a query only:
    /// it reveals nothing, flushes nothing and changes no state, so its
    /// answer describes the state since the last flush.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    /// use std::time::Duration;
    ///
    /// struct Field;
    /// impl Component for Field {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn focusable(&self) -> bool { true }
    /// }
    /// struct Static;
    /// impl Component for Static {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    /// let root = ui.mount_tree(Element::new("form", Static).children([
    ///     Element::new("name", Field),
    ///     Element::new("title", Static),
    /// ]))?;
    /// ui.flush(Duration::ZERO)?;
    /// let name = ui.find(&root, &["name"])?.ok_or("not mounted")?;
    /// let title = ui.find(&root, &["title"])?.ok_or("not mounted")?;
    /// assert!(ui.can_focus(&name)?);
    /// assert!(!ui.can_focus(&title)?); // a non-focusable component takes no focus
    /// ui.set_visible(&name, false)?;
    /// assert!(!ui.can_focus(&name)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// [`RuntimeError::ForeignRuntime`] for an ID of another runtime, and
    /// nothing else: an unmounted or hidden component, including every
    /// component after [`Self::shutdown`], answers `false`. Reading needs no
    /// phase check, since it writes nothing.
    pub fn can_focus(&self, id: &WidgetId) -> Result<bool, RuntimeError> {
        match self.check(id) {
            Ok(()) => Ok(self.takes_focus(&id.0)),
            Err(RuntimeError::Unmounted) => Ok(false),
            Err(error) => Err(error),
        }
    }
    /// Whether the mounted `node` is shown, focusable and let through by the
    /// modal surfaces of its window.
    fn takes_focus(&self, node: &Node) -> bool {
        node.visible.get()
            && self.modal_allows_in_own_window(node.serial)
            && self
                .entries
                .get(&node.serial)
                .is_some_and(|entry| entry.component.focusable())
    }

    /// The refusals of input to a component, checked in its own window before
    /// anything changes.
    pub(super) fn admit_input(&self, id: &WidgetId) -> Result<(), RuntimeError> {
        self.check(id)?;
        if !id.0.visible.get() {
            return Err(RuntimeError::Hidden);
        }
        if !self.modal_allows_in_own_window(id.0.serial) {
            return Err(RuntimeError::ModalBlocked);
        }
        Ok(())
    }

    // Pointer presses already hit visible content; preserve that hit position.
    /// Presentation ancestors of a focused node, innermost first, excluding it.
    pub(super) fn focus_ancestors(node: &Node) -> Vec<u64> {
        node.presentation_ancestors()
            .map(|node| node.serial)
            .collect()
    }

    /// The ancestors last told that focus is within them and still mounted,
    /// visible and presented in this window, innermost first.
    pub(super) fn notified_focus_chain(&self) -> Vec<u64> {
        self.window
            .focus_within
            .iter()
            .copied()
            .filter(|serial| {
                self.entries.get(serial).is_some_and(|entry| {
                    entry.node.visible.get() && entry.node.in_window(&self.window.shared)
                })
            })
            .collect()
    }

    /// Ancestors that lose focus-within (innermost first) and gain it
    /// (outermost first) when focus moves from `old` to `new`, measured
    /// against what they were last told, and records the new chain.
    pub(super) fn focus_within_transfer(
        &mut self,
        old: Option<&WidgetId>,
        new: &WidgetId,
    ) -> (Vec<u64>, Vec<u64>) {
        let told = self.notified_focus_chain();
        let new_chain = Self::focus_ancestors(&new.0);
        let told_set: std::collections::BTreeSet<u64> = told.iter().copied().collect();
        let new_all: std::collections::BTreeSet<u64> =
            new_chain.iter().copied().chain([new.0.serial]).collect();
        let old_serial = old.map(|old| old.0.serial);
        let leaving = told
            .into_iter()
            .filter(|serial| !new_all.contains(serial))
            .collect();
        let entering = new_chain
            .iter()
            .rev()
            .copied()
            .filter(|serial| !told_set.contains(serial) && Some(*serial) != old_serial)
            .collect();
        self.window.focus_within = new_chain;
        (leaving, entering)
    }

    /// Keeps the first focus error as the call's result and queues the rest
    /// for later flushes, so none is dropped.
    fn keep_focus_errors(
        &mut self,
        result: &mut Result<(), RuntimeError>,
        errors: Vec<RuntimeError>,
    ) {
        for error in errors {
            if result.is_ok() {
                *result = Err(error);
            } else {
                self.window.focus_errors.push_back(error);
            }
        }
    }

    /// Tells each still-mounted component in `serials`, in order, that focus
    /// entered or left its subtree, and returns every error.
    pub(super) fn notify_focus_within(
        &mut self,
        serials: Vec<u64>,
        within: bool,
    ) -> Vec<RuntimeError> {
        let mut errors = Vec::new();
        for serial in serials {
            if let Some(entry) = self.entries.get_mut(&serial)
                && let Err(error) = entry
                    .component
                    .focus_within_changed(&mut EventContext::new(&entry.node), within)
            {
                errors.push(error);
            }
        }
        errors
    }

    pub(super) fn focus_without_reveal(&mut self, id: &WidgetId) -> Result<(), RuntimeError> {
        self.focus_with_reveal(id, false)
    }

    fn focus_with_reveal(&mut self, id: &WidgetId, reveal: bool) -> Result<(), RuntimeError> {
        let _timing = self.profile_target(id, crate::ProfileOperation::Focus);
        self.admit_input(id)?;
        self.select_content_target(id.0.serial);
        self.raise_ancestors(id.0.serial);
        self.window.shared.requested_focus.take();
        let mut focus_result = Ok(());
        if self.window.focus.as_ref() != Some(id) {
            let old = self.window.focus.clone();
            if let Some(old) = &old {
                self.note_surface_departures(old.0.serial, id.0.serial);
            }
            let (leaving, entering) = self.focus_within_transfer(old.as_ref(), id);
            if let Some(old) = self.window.focus.take() {
                // Focus moving into the old recipient's own subtree, as into a
                // row's embedded editor, keeps its gestures, capture and
                // timers: it still owns the interaction it started.
                let ends_input = !self.descendant(id.0.serial, old.0.serial);
                focus_result = self.leave_focus(&old.0, ends_input);
            }
            let errors = self.notify_focus_within(leaving, false);
            self.keep_focus_errors(&mut focus_result, errors);
            self.window.restore_focus = false;
            id.0.invalidate_focus_path();
            self.window.focus = Some(id.clone());
            if self.window.detached_root.is_some() {
                self.window.return_focus = Some(id.clone());
            }
            self.window.focus_was_focusable = self
                .entries
                .get(&id.0.serial)
                .is_some_and(|entry| entry.component.focusable());
            self.window.shared.focused.set(&id.0);
            // Gaining focus starts a fresh input context even without a key.
            id.0.input_cancelled.set(false);
            let errors = self.notify_focus_within(entering, true);
            self.keep_focus_errors(&mut focus_result, errors);
            if let Some(entry) = self.entries.get_mut(&id.0.serial) {
                entry
                    .component
                    .focus_gained(&mut EventContext::new(&entry.node));
            }
            id.0.invalidate(Invalidation::Paint);
            #[cfg(debug_assertions)]
            self.validator.flags(id.0.serial, true, true);
            self.shared
                .record(crate::EventKind::Focus, Some(id.0.serial), None, || {
                    crate::EventStatus::Succeeded
                });
        }
        if reveal && let Err(error) = self.reveal_focus(id) {
            // The reveal error is returned; a held callback error is queued
            // ahead of the later ones rather than dropped.
            if let Err(held) = focus_result {
                self.window.focus_errors.push_front(held);
            }
            return Err(error);
        }
        focus_result
    }
    /// Tells `node` that it lost focus, after its input has ended when it
    /// `ends_input`. A later cleanup of a failed event does not repeat that end.
    pub(super) fn leave_focus(
        &mut self,
        node: &Rc<Node>,
        ends_input: bool,
    ) -> Result<(), RuntimeError> {
        node.invalidate_focus_path();
        if ends_input {
            node.input_cancelled.set(true);
            node.stop_deadline();
            node.lose_context();
        }
        let result = match self.entries.get_mut(&node.serial) {
            Some(entry) => entry
                .component
                .focus_lost(&mut EventContext::new(&entry.node)),
            None => Ok(()),
        };
        node.invalidate(Invalidation::Paint);
        #[cfg(debug_assertions)]
        self.validator.flags(node.serial, node.visible.get(), false);
        result
    }
    // Documented on `crate::host::HostIntegration::forget_suspended_focus`.
    pub(crate) fn forget_suspended_focus(&mut self) {
        self.window.resume_modal = false;
        self.window.resume_focus = None;
    }

    // Documented on `crate::host::HostIntegration::clear_focus`.
    pub(crate) fn clear_focus(&mut self) {
        if self.drag_in_window() || self.drag.is_none() {
            self.cancel_drag_infallibly();
        }
        self.cancel_held(crate::HeldCancellation::FocusLost);
        let recipients = self.input_recipients();
        self.remember_modal_focus();
        if self.window.shared.visible.get() {
            // The host says that the window, though shown, has no focus.
            self.window.resume_modal = false;
        }
        self.close_all_surfaces(crate::SurfaceDismissal::WindowFocusLost);
        // Modal chains survive native focus loss; clearing physical input must
        // not turn switching applications into an implicit dialog response.
        let mut surfaces = std::mem::take(&mut self.window.surfaces);
        surfaces.retain(|surface| self.is_modal_surface(surface.root));
        self.window.surfaces = surfaces;
        self.update_hover_path(None);
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Focus, None, "");
        self.window.shared.requested_focus.take();
        self.shared.record(crate::EventKind::Focus, None, None, || {
            crate::EventStatus::Succeeded
        });
        self.window.restore_focus = false;
        self.forget_physical_input();
        let focused = self.window.shared.focused_serial();
        self.window.shared.capture.set(None);
        // Ancestors told that focus is within them hear that it left before
        // their own input is cancelled, so their focus policy still sees the
        // state it applies to; everything else is cancelled first, as before.
        let told = self.notified_focus_chain();
        let (later, now): (Vec<u64>, Vec<u64>) = recipients
            .into_iter()
            .filter(|id| Some(*id) != focused)
            .partition(|id| told.contains(id));
        self.cancel_recipients(now);
        self.window.shared.pointer_position.set(None);
        self.window.pointer_target = None;
        self.window.shared.focused.clear();
        if let Some(id) = self.window.focus.take()
            && let Err(error) = self.leave_focus(&id.0, true)
        {
            self.window.focus_errors.push_back(error);
        }
        self.window.focus_within.clear();
        let errors = self.notify_focus_within(told, false);
        self.window.focus_errors.extend(errors);
        self.cancel_recipients(later);
    }

    /// Clears focus, as a cancellation, from a component that was focusable
    /// when it received focus and no longer is, whatever changed it: its own
    /// update, or another component, as an owner ending its editor's session.
    fn drop_unfocusable_focus(&mut self) {
        let Some(id) = self.window.focus.clone() else {
            return;
        };
        if !self.window.focus_was_focusable {
            return;
        }
        let Some(entry) = self.entries.get_mut(&id.0.serial) else {
            return;
        };
        if entry.component.focusable() {
            return;
        }
        entry.cancel_input_once();
        self.drop_focus(&id.0);
    }

    /// Takes focus from `node`, if it has it, and lets the next flush restore
    /// focus nearby.
    pub(super) fn drop_focus(&mut self, node: &Rc<Node>) {
        if self.window.focus.as_ref().map(|id| id.0.serial) != Some(node.serial) {
            return;
        }
        node.invalidate_focus_path();
        self.window.focus = None;
        self.window.shared.focused.clear();
        self.window.restore_focus = true;
        self.window.focus_fallback = Self::focus_fallback_of(node);
    }

    /// The target itself when it is focusable, otherwise the first focusable,
    /// visible, modally allowed component inside it in Tab order.
    fn first_focusable_within(&self, target: &Rc<Node>) -> Option<Rc<Node>> {
        if self.takes_focus(target) {
            return Some(target.clone());
        }
        self.navigation_order()
            .into_iter()
            .filter(|serial| *serial != target.serial && self.descendant(*serial, target.serial))
            .map(|serial| &self.entries[&serial].node)
            .find(|&node| self.takes_focus(node))
            .cloned()
    }

    /// Moves focus to a requested focusable target, then restores focus
    /// after the focused component was lost.
    pub(super) fn apply_requested_focus(&mut self) -> Result<(), RuntimeError> {
        let request = self.window.shared.requested_focus.take();
        let requested = request.as_ref().and_then(FocusRequest::target);
        // The one difference from dropping a hidden target's request: a
        // mounted target hidden only until an update still pending in this
        // flush shows it (an ancestor's, as the label whose text command
        // began an edit shows its editor) keeps the request for the next
        // pass of this flush, so focus reaches it once that update has run.
        // A flush that fails first leaves it pending, with that update, for
        // the next flush. The rest of this step runs as without the request,
        // and a focus restoration in it cancels the request, as any transfer
        // does, with one exception: a focused component that contains the
        // target hands focus to it, as the label does to its editor, so its
        // loss of focusability waits for that transfer instead of counting
        // as a cancellation now. A request dropped later, its target still
        // hidden, lets that loss restore focus in its own pass.
        if let Some(node) = &requested
            && node.mounted.get()
            && !node.visible.get()
            && self.ancestor_update_pending(node)
        {
            let hands_over = self
                .window
                .focus
                .as_ref()
                .is_some_and(|focus| self.descendant(node.serial, focus.0.serial));
            if !hands_over {
                self.drop_unfocusable_focus();
            }
            if !self.window.restore_focus {
                self.window.shared.requested_focus.replace(request);
            }
            return self.restore_fallback_focus();
        }
        let within = request.is_some_and(|request| request.within);
        let node = match requested {
            Some(node) if within && node.visible.get() => self.first_focusable_within(&node),
            other => other,
        };
        if let Some(node) = node
            && self.takes_focus(&node)
        {
            self.focus(&WidgetId(node))?;
        }
        // After a request, which may move focus out of a component that made
        // itself non-focusable for that very reason.
        self.drop_unfocusable_focus();
        self.restore_fallback_focus()
    }

    /// Whether a presentation ancestor of `node` has an update pending in
    /// its window.
    fn ancestor_update_pending(&self, node: &Node) -> bool {
        let pending = self.window.shared.pending.borrow();
        node.presentation_ancestors()
            .any(|node| pending.contains_key(&node.serial))
    }

    /// Gives focus that a cancellation cleared back to the nearest ancestor
    /// that can hold it again.
    fn restore_fallback_focus(&mut self) -> Result<(), RuntimeError> {
        if self.window.restore_focus {
            self.window.restore_focus = false;
            // The nearest ancestor that can hold focus again takes it, as an
            // owner does when an embedded editor's session ends; otherwise
            // focus moves to the window's first focusable component.
            let fallback = std::mem::take(&mut self.window.focus_fallback);
            for node in fallback.iter().filter_map(Weak::upgrade) {
                if node.mounted.get()
                    && node.in_window(&self.window.shared)
                    && self.takes_focus(&node)
                {
                    return self.focus(&WidgetId(node));
                }
            }
            self.focus_next(crate::FocusDirection::Forward)?;
        }
        Ok(())
    }

    /// Where focus goes back to after a cancellation clears it from `node`:
    /// its presentation ancestors, innermost first.
    pub(super) fn focus_fallback_of(node: &Node) -> Vec<Weak<Node>> {
        node.presentation_ancestors()
            .map(|node| Rc::downgrade(&node))
            .collect()
    }
}
