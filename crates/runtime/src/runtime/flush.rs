//! Flushing: timers, updates, requested changes and layout settlement.

use super::{
    Runtime,
    component::{ChildInfo, Invalidation},
    context::{EventContext, UpdateContext},
    error::{FailurePhase, RuntimeError},
    node::{Node, WidgetId},
    notify,
    shared::{Held, Phase, Shared},
};
use crate::layout::LabelText;
#[cfg(debug_assertions)]
use std::collections::BTreeMap;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

/// Observable work count and the earliest pending headless wake after a flush.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FlushReport {
    /// Number of component updates run by this flush, including presentation
    /// preparation and callback followups in other visible windows.
    pub components_updated: usize,
    /// Absolute elapsed deadline; `None` means no framework work is scheduled.
    pub next_deadline: Option<Duration>,
}

impl Runtime {
    /// Maximum update/settlement waves in one flush, including internal follow-ups.
    ///
    /// Each wave evaluates the currently queued components once; layout/focus/hover
    /// settle after updates drain. This bounds repeated scheduling, not component
    /// count, callback duration or tree depth. A callback must still return promptly.
    pub const MAX_FLUSH_WAVES: usize = 64;

    fn consume_flush_wave(&mut self) -> Result<(), RuntimeError> {
        if self.flush_state.waves.get() >= Self::MAX_FLUSH_WAVES {
            self.flush_state.exhausted.set(true);
            #[cfg(debug_assertions)]
            {
                let key = |serial: &u64| Some((*serial, self.entries.get(serial)?.key.clone()));
                let pending = self.window.shared.pending.borrow();
                let pending = pending.keys().filter_map(key).collect();
                // Refresh recipients that scheduled work more than once are
                // evidence of a pointer-refresh loop; once may be legitimate.
                let refreshed = self.flush_state.refresh_work.borrow();
                let refreshed = refreshed
                    .iter()
                    .filter(|(_, count)| **count >= 2)
                    .filter_map(|(serial, count)| {
                        key(serial).map(|(serial, key)| (serial, key, *count))
                    })
                    .collect();
                // The failing flush validates once it has returned.
                self.validator.update_limit(pending, refreshed);
            }
            return Err(RuntimeError::UpdateLimit);
        }
        self.flush_state.waves.set(self.flush_state.waves.get() + 1);
        Ok(())
    }

    /// Returns the earliest deadline of the selected window and of the work
    /// all windows share, or `None` when the runtime can sleep.
    ///
    /// While immediate work waits, such as pending updates or layout, queued
    /// commands, reveals and structure changes, deferred tasks, background
    /// results that have arrived, queued focus errors, inspection requests or
    /// notifications, it is the current [`Self::now`]. A background worker
    /// still computing is not included: the runtime learns of it only when
    /// its result arrives. Otherwise it is the earliest of the selected
    /// window's update deadlines and event timers and the shared work's
    /// deadlines: interval timers, view-scale settling, unfinished font
    /// searches and polled live sources. Another window's own deadlines are not
    /// included; a host that drives every window reads
    /// [`HostIntegration::application_deadline`](crate::host::HostIntegration::application_deadline).
    #[must_use]
    pub fn next_deadline(&self) -> Option<Duration> {
        if self.shared.closed.get() {
            return None;
        }
        if !self.shared.tasks.borrow().is_empty()
            || self.drag_needs_service()
            || !self.shared.computations.borrow().is_empty()
            || !self.shared.command_requests.borrow().is_empty()
            || !self.shared.reveal_requests.borrow().is_empty()
            || self.shared.has_deferred()
            || self.window.unsettled()
            || self.shared.component_requests_pending()
            || self.shared.inspection_pending()
            || self.shared.notifications_due()
        {
            return Some(self.shared.now.get());
        }
        [
            self.window.shared.scheduled(),
            self.interval_deadline(),
            self.shared.scale_settle_deadline(),
            self.shared.font_search_deadline(),
            self.shared.source_deadline(self.shared.now.get()),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Delivers every event-phase timer that is due in the selected window, in
    /// deadline order. Each callback may write bindings, so it runs before the
    /// update waves of the same flush. A re-armed timer is strictly later than
    /// `now`, so this loop cannot starve the flush.
    fn dispatch_timers(&mut self, now: Duration) -> Result<(), RuntimeError> {
        while let Some(node) = {
            let window = &self.window.shared;
            window.timers.take_due(now)
        } {
            let serial = node.serial;
            let Some(entry) = self.entries.get_mut(&serial) else {
                continue;
            };
            if !node.visible.get() {
                continue;
            }
            let result = {
                let _timing = self.shared.profiler.span(
                    crate::ProfileOperation::Timer,
                    Some(serial),
                    &entry.key,
                );
                entry.component.timer_elapsed(&mut EventContext::new(&node))
            };
            self.shared
                .record(crate::EventKind::Timer, Some(serial), None, || {
                    crate::EventStatus::of(&result)
                });
            result?;
        }
        Ok(())
    }

    /// Flushes at the time of the last flush.
    pub(super) fn flush_now(&mut self) -> Result<(), RuntimeError> {
        self.flush(self.shared.now.get())?;
        Ok(())
    }

    /// Advances elapsed time, promotes due deadlines and evaluates pending mounts.
    ///
    /// Multiple writes before a flush coalesce. Static mounts are not scanned on
    /// live ticks. Newly exposed descendants update before their first measurement.
    /// Missed deadlines produce one update; no catch-up loop is used.
    /// A failed component retains its work for retry, and other pending mounts
    /// remain queued. Dependency sets are replaced even after a returned error,
    /// except the series [`UpdateContext::read_series`](crate::UpdateContext::read_series)
    /// keeps until the retry.
    /// Change notifications follow global request order across visible windows;
    /// their presentation and callback writes settle with the same wave budget.
    /// The previously selected window is restored when it remains mounted.
    /// Hidden native windows defer notifications until shown. Notification
    /// preparation does not repeat mailbox, task or timer delivery frontiers.
    ///
    /// Update/layout/focus/hover feedback is limited to [`Self::MAX_FLUSH_WAVES`],
    /// shared by internal presentation follow-ups. Ordinary queued reveals use
    /// their normal flush budgets independently of request count and path depth;
    /// an exhausted notification budget is not restarted for pending reveals.
    /// On exhaustion, repair the cause before retry;
    /// pending work remains queued. Development validation names pending components.
    /// A wave limit cannot interrupt a nonreturning callback or bound wall time.
    ///
    /// # Errors
    /// Returns `UpdateLimit` when feedback does not settle; rejects backwards time.
    /// Propagates a component's read/scheduling error or
    /// the oldest queued error from an infallible window focus-loss callback.
    pub fn flush(&mut self, now: Duration) -> Result<FlushReport, RuntimeError> {
        // Classification belongs to this flush's propagated error, not an error
        // a caller caught from an earlier invocation.
        self.shared
            .note_input_fault(|fault| fault.from_current_input = None);
        if self.shared.notification_settlement.get() && self.flush_state.depth.get() > 0 {
            if now < self.shared.now.get() {
                return Err(RuntimeError::TimeReversed);
            }
            self.shared.writable()?;
            return Ok(FlushReport {
                components_updated: self.settle_notification_presentation()?,
                next_deadline: self.next_deadline(),
            });
        }
        // A flush the runtime nests inside another (revealing focus scrolls
        // ancestors one flush each, a queued command flushes every window
        // before its action) and a per-window flush inside `flush_windows`
        // are not boundaries a reply may describe.
        if self.flush_state.depth.get() > 0 || self.shared.answer_depth.get() > 0 {
            let result = self.flush_inner(now);
            #[cfg(debug_assertions)]
            self.validate_failed_flush(&result);
            return result;
        }
        // A new outermost flush describes its own failure, if any.
        self.shared.reset_failure();
        let result = {
            let _boundary = self.shared.answer_boundary();
            self.flush_inner(now)
        };
        #[cfg(debug_assertions)]
        self.validate_failed_flush(&result);
        self.answer_after_flush(result, Self::next_deadline)
    }

    /// Answers queued inspection requests after an outermost flush, whether it
    /// succeeded or not, so a reply describes the state the flush left behind
    /// and an inspector called in to diagnose a failing flush is not left
    /// waiting. A successful report then states the deadline as it stands
    /// after answering, since the requests it counted are gone.
    pub(super) fn answer_after_flush(
        &mut self,
        result: Result<FlushReport, RuntimeError>,
        next_deadline: fn(&Self) -> Option<Duration>,
    ) -> Result<FlushReport, RuntimeError> {
        let shared = self.shared.clone();
        shared.answer_inspection(self, result.as_ref().err());
        result.map(|report| FlushReport {
            next_deadline: next_deadline(self),
            ..report
        })
    }

    fn flush_inner(&mut self, now: Duration) -> Result<FlushReport, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Flush, None, "");
        if now < self.shared.now.get() {
            return Err(RuntimeError::TimeReversed);
        }
        self.shared.writable()?;
        let external_origin = notify::NotificationOriginGuard::new(self.shared.clone(), None);
        self.shared.dispatch_deferred();
        if let Some(error) = self.window.focus_errors.pop_front() {
            return Err(error);
        }
        self.dispatch_queued_commands()?;
        // A command's own flush, or a mailbox handler inside it, may have
        // advanced the time past `now`; the runtime's time never goes back.
        let now = now.max(self.shared.now.get());
        let flush_guard = FlushGuard::new(self.flush_state.clone());
        self.apply_geometry_change()?;
        self.shared.now.set(now);
        self.dispatch_tasks()?;
        // A task or tick that flushed at a later time moved the runtime there.
        self.dispatch_intervals(self.shared.now.get())?;
        let now = self.shared.now.get();
        self.dispatch_timers(now)?;
        let woke = self.shared.take_source_wake();
        self.shared.service_sources(now, woke);
        self.deliver_mailboxes()?;
        // A handler that flushed at a later time moved the runtime there.
        let now = self.shared.now.get();
        self.promote_due_deadlines(now);
        self.settle_view_scale(now);
        self.shared.continue_font_search(now);
        let mut count = self.settle_notification_presentation()?;
        drop(external_origin);
        let mut notification_error = None;
        loop {
            match self.dispatch_notifications() {
                Ok((updated, followup)) => {
                    count += updated;
                    if !followup {
                        break;
                    }
                }
                Err(error) => {
                    notification_error = Some(error);
                    break;
                }
            }
        }
        #[cfg(debug_assertions)]
        let outermost = flush_guard.outermost;
        // Ordinary reveals keep their normal flush budgets: request count and
        // path depth are not feedback. An exhausted notification budget must
        // not restart while pending reveals report their outcomes.
        let exhausted_guard = if self.flush_state.exhausted.get() {
            Some(flush_guard)
        } else {
            drop(flush_guard);
            None
        };
        // After the waves settle, so a surface closed in the same event (a
        // palette that jumps elsewhere) no longer blocks the target.
        let reveal_result = self.dispatch_reveal_requests();
        #[cfg(debug_assertions)]
        {
            // Keep exhaustion diagnostics until the boundary succeeds.
            if outermost {
                if notification_error.is_none() && reveal_result.is_ok() {
                    self.validator.clear_update_limit();
                }
                self.refresh_validation_now();
            }
        }
        drop(exhausted_guard);
        {
            let _origin = notify::NotificationOriginGuard::new(self.shared.clone(), None);
            self.shared.dispatch_deferred();
        }
        if let Some((error, current_input)) = notification_error {
            self.shared
                .note_input_fault(|fault| fault.from_current_input = Some(current_input));
            return Err(error);
        }
        reveal_result?;
        Ok(FlushReport {
            components_updated: count,
            next_deadline: self.next_deadline(),
        })
    }

    /// Settles presentation work only, without repeating external delivery frontiers.
    pub(super) fn settle_notification_presentation(&mut self) -> Result<usize, RuntimeError> {
        if let Some(error) = self.window.focus_errors.pop_front() {
            return Err(error);
        }
        self.apply_geometry_change()?;
        let mut count = 0;
        loop {
            self.consume_flush_wave()?;
            self.shared.settle_computations()?;
            count += self.update_pending()?;
            if !self.window.shared.pending.borrow().is_empty() {
                continue;
            }
            self.apply_requested_moves()?;
            self.apply_requested_children()?;
            if !self.window.shared.pending.borrow().is_empty() {
                continue;
            }
            self.apply_requested_text_commands()?;
            self.apply_requested_removals()?;
            let had_layout = self.settle_layout()?;
            self.apply_requested_focus()?;
            self.refresh_stack_hover(had_layout)?;
            self.service_drag()?;
            // Ending a drag can request another hover/layout wave, and the
            // callbacks of the later steps can request what earlier ones apply.
            if !self.window.shared.presentation_pending()
                && !self.shared.component_requests_pending()
                && self.shared.computations.borrow().is_empty()
            {
                break;
            }
        }
        Ok(count)
    }

    pub(super) fn notification_presentation_pending(&self) -> bool {
        self.geometry_pending()
            || self.window.unsettled()
            || self.window.shared.requested_focus().is_some()
            || !self.shared.computations.borrow().is_empty()
            || self.shared.component_requests_pending()
            || self.drag_needs_service_in_window()
    }

    /// Promotes every deadline due by `now` to a paint invalidation.
    fn promote_due_deadlines(&self, now: Duration) {
        while let Some(node) = self.window.shared.deadlines.take_due(now) {
            node.invalidate(Invalidation::Paint);
        }
    }

    /// Evaluates every component queued at the start of this wave once,
    /// returning how many updated. A component the wave queues is left
    /// for the next wave.
    fn update_pending(&mut self) -> Result<usize, RuntimeError> {
        let pending: Vec<u64> = self
            .window
            .shared
            .pending
            .borrow()
            .keys()
            .copied()
            .collect();
        let mut count = 0;
        for serial in pending {
            if self.update_component(serial)? {
                count += 1;
            }
        }
        Ok(count)
    }

    /// Captures the actual children without forcing layout or component updates.
    pub(super) fn child_snapshot(&self, serial: u64) -> Vec<ChildInfo> {
        let Some(entry) = self.entries.get(&serial) else {
            return Vec::new();
        };
        let window = entry.node.window();
        let focus_chain = self.ownership_chain(window.focused_serial());
        let capture_chain = self.ownership_chain(window.capture.get());
        entry
            .children
            .iter()
            .filter_map(|serial| {
                let child = self.entries.get(serial)?;
                Some(ChildInfo {
                    detachable: child.node.detachable.borrow().clone(),
                    key: child.key.clone(),
                    label: child.metadata.label.text.clone(),
                    id: WidgetId(child.node.clone()),
                    visible: child.node.visible.get(),
                    focus_within: focus_chain.contains(serial),
                    captures_pointer: capture_chain.contains(serial),
                })
            })
            .collect()
    }

    /// Reads the bound labels (`Element::with_label` with a binding) of the
    /// children of `serial` with its update context, storing the text in each
    /// child's metadata and in the context's child snapshot. A root reads its
    /// own label, which no parent reads.
    ///
    /// Adds each changed child's previous label to `previous`, also when a
    /// later child's label fails to read; the caller restores them when the
    /// parent's update fails.
    fn resolve_child_labels(
        &mut self,
        serial: u64,
        cx: &mut UpdateContext,
        previous: &mut Vec<(u64, LabelText)>,
    ) -> Result<(), RuntimeError> {
        let mut serials = self.entries[&serial].children.clone();
        if cx.node.logical_parent().is_none() {
            serials.push(serial);
        }
        for serial in serials {
            let Some(entry) = self.entries.get_mut(&serial) else {
                continue;
            };
            let label = &mut entry.metadata.label;
            let Some(source) = label.source.clone() else {
                continue;
            };
            let text = LabelText::new(source.read(cx)?, label.leading.clone());
            if label.text != text {
                previous.push((serial, std::mem::replace(&mut label.text, text.clone())));
            }
            let mut children = cx.children.iter_mut();
            if let Some(info) = children.find(|info| info.id.0.serial == serial) {
                info.label = text;
            }
        }
        Ok(())
    }

    /// Runs one queued component's update, returning whether it ran: an
    /// unmounted, hidden or no longer dirty component is skipped.
    fn update_component(&mut self, serial: u64) -> Result<bool, RuntimeError> {
        self.window.shared.pending.borrow_mut().remove(&serial);
        let children = self.child_snapshot(serial);
        let Some(entry) = self.entries.get_mut(&serial) else {
            return Ok(false);
        };
        let node = entry.node.clone();
        if !node.visible.get() {
            return Ok(false);
        }
        let Some(kind) = node.dirty.take() else {
            return Ok(false);
        };
        node.stop_deadline();
        entry.subscriptions.clear();
        node.animated.set(false);
        let was_focusable = entry.component.focusable();
        let mut context = UpdateContext {
            children,
            node: node.clone(),
            kind,
            subscriptions: Vec::new(),
            series: Vec::new(),
            deadline: None,
        };
        // Bound child labels are read for this parent, so a change updates
        // it again and its children's metadata is current in its update.
        let mut previous = Vec::new();
        let resolved = self.resolve_child_labels(serial, &mut context, &mut previous);
        let Some(entry) = self.entries.get_mut(&serial) else {
            return Ok(false);
        };
        node.reads.update.clear();
        let guard = EvaluationGuard::new(node.clone(), kind);
        let result = {
            let _timing = self.shared.profiler.span(
                crate::ProfileOperation::Update,
                Some(serial),
                &entry.key,
            );
            resolved.and_then(|()| entry.component.update(&mut context))
        };
        self.shared
            .record(crate::EventKind::Update, Some(serial), None, || {
                crate::EventStatus::of(&result)
            });
        entry.subscriptions = std::mem::take(&mut context.subscriptions);
        if let Err(error) = result {
            // A failed update may not have reached every series it reads. Those
            // of the last successful one stay active until the retry, or they
            // would discard what arrives.
            for series in &entry.series {
                let kind = crate::live_data::series::READ_KIND;
                entry.subscriptions.push(series.subscribe(&node, kind));
            }
            self.note_failure(serial, FailurePhase::Update);
            // It commits no child label it read: each one it replaced gets back
            // what it held before the update.
            for (child, label) in previous {
                if let Some(child) = self.entries.get_mut(&child) {
                    child.metadata.label.text = label;
                }
            }
            return Err(error);
        }
        entry.series = std::mem::take(&mut context.series);
        entry.paint_dirty.set(true);
        if entry.component.opacity() != entry.last_opacity.get() {
            node.window().scene_dirty.set(true);
        }
        #[cfg(debug_assertions)]
        self.observe_update(serial);
        // A component that is not presented is updated again when it is.
        let presented = node.is_presented();
        if let Some(deadline) = context.deadline.filter(|_| presented) {
            node.window().deadlines.set(&node, deadline);
        }
        node.presentation_suspended
            .set(context.deadline.is_some() && !presented);
        guard.succeeded.set(true);
        drop(guard);
        if was_focusable
            && let Some(entry) = self.entries.get_mut(&serial)
            && !entry.component.focusable()
        {
            entry.cancel_input_once();
            self.drop_focus(&node);
        }
        self.refresh_child_visibility(serial);
        self.sync_view_scale(serial);
        Ok(true)
    }

    /// Hands development validation what a successful update left.
    #[cfg(debug_assertions)]
    fn observe_update(&mut self, serial: u64) {
        let promoted = self.surface_kind(serial).is_some() || self.stacked_child(serial);
        let entry = &self.entries[&serial];
        let node = &entry.node;
        let _inspection_guard = self.shared.enter(Phase::Inspect);
        let mut details = entry.component.inspect();
        if promoted {
            details.validation.overlap = crate::OverlapPolicy::Allow;
        }
        // Geometry committed in another window, before a move's
        // destination lays the node out, is not this window's, as
        // the move's relocation already recorded.
        let committed = node.committed_geometry();
        details.box_model.border_box = committed.map(|geometry| geometry.bounds.values());
        details.validation.clip = committed.map(|geometry| geometry.clip.values());
        let window = node.window();
        self.validator.update(
            serial,
            crate::tooling::validation::development::NodeData {
                measured: node.measured_extent(),
                slot: node.slot_extent(),
                collection: entry.component.collection_extent(),
                parent: node.presentation_parent_serial(),
                window: window.serial,
                key: entry.key.clone(),
                visible: node.visible.get(),
                focused: window.focused_serial() == Some(serial),
                has_semantics: details.semantics.is_some(),
                box_model: details.box_model,
                hints: details.validation,
            },
        );
    }

    /// Hands each request in `queue` to `apply`. After an error the rest stays
    /// queued, ahead of any new ones.
    fn apply_requests<T>(
        &mut self,
        queue: fn(&Shared) -> &RefCell<Vec<T>>,
        mut apply: impl FnMut(&mut Self, T) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let mut requests = std::mem::take(&mut *queue(&self.shared).borrow_mut()).into_iter();
        while let Some(request) = requests.next() {
            if let Err(error) = apply(self, request) {
                queue(&self.shared).borrow_mut().splice(0..0, requests);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Applies the reparenting requests components made.
    fn apply_requested_moves(&mut self) -> Result<(), RuntimeError> {
        self.apply_requests(
            |shared| &shared.requested_moves,
            |ui, (child, parent, position)| match (mounted(&child), mounted(&parent)) {
                (Some(child), Some(parent)) => {
                    ui.reparent(&WidgetId(child), &WidgetId(parent), position)
                }
                _ => Ok(()),
            },
        )
    }

    /// Reconciles the child descriptions components requested.
    fn apply_requested_children(&mut self) -> Result<(), RuntimeError> {
        self.apply_requests(
            |shared| &shared.requested_children,
            |ui, (owner, children)| {
                let Some(owner) = mounted(&owner) else {
                    return Ok(());
                };
                ui.describe_children(&WidgetId(owner.clone()), children)
                    .map_err(|mut refusal| {
                        refusal.trail.reverse();
                        ui.note_failure_at(owner.serial, FailurePhase::Reconcile, refusal.trail);
                        refusal.error
                    })?;
                owner.children_current.set(true);
                Ok(())
            },
        )
    }

    /// Delivers the text commands components requested to visible targets.
    fn apply_requested_text_commands(&mut self) -> Result<(), RuntimeError> {
        self.apply_requests(
            |shared| &shared.requested_text_commands,
            |ui, (target, command)| match mounted(&target).filter(|node| node.visible.get()) {
                Some(node) if !ui.modal_allows_in_own_window(node.serial) => {
                    Err(RuntimeError::ModalBlocked)
                }
                Some(node) => ui.deliver_text_command(&node, command).map(drop),
                None => Ok(()),
            },
        )
    }

    /// Unmounts the components whose removal was requested.
    pub(super) fn apply_requested_removals(&mut self) -> Result<(), RuntimeError> {
        let removals = std::mem::take(&mut *self.shared.requested_removals.borrow_mut());
        for node in removals.values().filter_map(mounted) {
            self.unmount(&WidgetId(node))?;
        }
        Ok(())
    }

    /// Lays out pending geometry and resynchronizes anchored surfaces when
    /// layout ran or surface focus changed, returning whether layout was
    /// pending.
    fn settle_layout(&mut self) -> Result<bool, RuntimeError> {
        let had_layout = self.window.shared.layout_pending.get();
        self.layout()?;
        if had_layout
            || self.window.surface_error.is_some()
            || (!self.window.surfaces.is_empty()
                && self.window.surface_focus != self.window.shared.focused_serial())
            || self.window.surfaces.iter().any(|surface| surface.departed)
        {
            self.sync_surfaces()?;
            self.window.surface_focus = self.window.shared.focused_serial();
        }
        Ok(had_layout)
    }

    /// Refreshes hover after layout or a stacking change; a failed refresh
    /// keeps the stacking change pending.
    fn refresh_stack_hover(&mut self, had_layout: bool) -> Result<(), RuntimeError> {
        let stack_changed = self.window.shared.stack_hover_pending.replace(false);
        if (had_layout || stack_changed)
            && let Err(error) = self.refresh_hover()
        {
            self.window.shared.stack_hover_pending.set(stack_changed);
            return Err(error);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct FlushState {
    pub(super) depth: Cell<usize>,
    waves: Cell<usize>,
    exhausted: Cell<bool>,
    /// Per target, how often a refresh move left new work scheduled during
    /// the outermost flush: evidence for an `UpdateLimit` report.
    #[cfg(debug_assertions)]
    pub(super) refresh_work: RefCell<BTreeMap<u64, usize>>,
    /// The component that handled the refresh move being dispatched, which
    /// may be an ancestor of its target.
    #[cfg(debug_assertions)]
    pub(super) refresh_handler: Cell<Option<u64>>,
}
struct FlushGuard {
    state: Rc<FlushState>,
    outermost: bool,
}
impl FlushGuard {
    fn new(state: Rc<FlushState>) -> Self {
        let outermost = state.depth.get() == 0;
        if outermost {
            state.waves.set(0);
            state.exhausted.set(false);
            #[cfg(debug_assertions)]
            state.refresh_work.borrow_mut().clear();
        }
        state.depth.set(state.depth.get() + 1);
        Self { state, outermost }
    }
}
impl Drop for FlushGuard {
    fn drop(&mut self) {
        self.state.depth.set(self.state.depth.get() - 1);
        // Read in release too, where the development validator is absent.
        if self.outermost {
            self.state.waves.set(0);
            self.state.exhausted.set(false);
            #[cfg(debug_assertions)]
            self.state.refresh_work.borrow_mut().clear();
        }
    }
}

/// The component a request names, unless it was unmounted meanwhile.
fn mounted(node: &Weak<Node>) -> Option<Rc<Node>> {
    node.upgrade().filter(|node| node.mounted.get())
}

/// Marks one component's update; one that did not succeed runs again.
struct EvaluationGuard {
    node: Rc<Node>,
    kind: Invalidation,
    succeeded: Cell<bool>,
    _phase: Held<Phase>,
}
impl EvaluationGuard {
    fn new(node: Rc<Node>, kind: Invalidation) -> Self {
        Self {
            _phase: node.shared.enter(Phase::Update),
            node,
            kind,
            succeeded: Cell::new(false),
        }
    }
}
impl Drop for EvaluationGuard {
    fn drop(&mut self) {
        if !self.succeeded.get() {
            self.node.invalidate(self.kind);
        }
    }
}
