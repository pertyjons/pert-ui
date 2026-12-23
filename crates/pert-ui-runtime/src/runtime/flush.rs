//! Flushing: timers, updates, requested changes and layout settlement.

use super::{
    Runtime,
    component::{ChildInfo, Invalidation},
    context::{EventContext, UpdateContext},
    error::{FailurePhase, RuntimeError},
    node::{Node, PreviousLabel, WidgetId},
    notify,
    shared::{Phase, Shared},
};
use std::{cell::Cell, rc::Rc, time::Duration};
#[cfg(debug_assertions)]
use std::{cell::RefCell, collections::BTreeMap};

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
                let pending = self
                    .window
                    .shared
                    .pending
                    .borrow()
                    .keys()
                    .filter_map(|serial| {
                        self.entries
                            .get(serial)
                            .map(|entry| (*serial, entry.key.clone()))
                    })
                    .collect();
                // Refresh recipients that scheduled work more than once are
                // evidence of a pointer-refresh loop; once may be legitimate.
                let refreshed = self
                    .flush_state
                    .refresh_work
                    .borrow()
                    .iter()
                    .filter(|(_, count)| **count >= 2)
                    .filter_map(|(serial, count)| {
                        self.entries
                            .get(serial)
                            .map(|entry| (*serial, entry.key.clone(), *count))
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
        let update = self
            .window
            .shared
            .deadlines
            .borrow()
            .first_key_value()
            .map(|((time, _), _)| *time);
        let timer = self
            .window
            .shared
            .timers
            .borrow()
            .first_key_value()
            .map(|((time, _), _)| *time);
        [
            update,
            timer,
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
        loop {
            let due = self
                .window
                .shared
                .timers
                .borrow()
                .first_key_value()
                .map(|(key, _)| *key);
            let Some(key) = due.filter(|(time, _)| *time <= now) else {
                break;
            };
            let node = self
                .window
                .shared
                .timers
                .borrow_mut()
                .remove(&key)
                .and_then(|weak| weak.upgrade());
            let Some(node) = node else {
                continue;
            };
            node.timer.set(None);
            if !node.mounted.get() || !node.visible.get() {
                continue;
            }
            let Some(entry) = self.entries.get_mut(&key.1) else {
                continue;
            };
            let result = {
                let _timing = self.shared.profiler.span(
                    crate::ProfileOperation::Timer,
                    Some(key.1),
                    &entry.key,
                );
                entry.component.timer_elapsed(&mut EventContext { node })
            };
            self.shared.record(
                crate::EventKind::Timer,
                Some(key.1),
                None,
                || match &result {
                    Ok(()) => crate::EventStatus::Succeeded,
                    Err(error) => crate::EventStatus::Failed(error.to_string()),
                },
            );
            result?;
        }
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
        if let Some(input) = self.shared.notification_input.borrow().as_ref() {
            input.error_from_current_input.set(None);
        }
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
            let _boundary = AnswerBoundary::new(self.shared.clone());
            self.flush_inner(now)
        };
        #[cfg(debug_assertions)]
        self.validate_failed_flush(&result);
        self.answer_after_flush(result)
    }

    /// Answers queued inspection requests after an outermost flush, whether it
    /// succeeded or not, so a reply describes the state the flush left behind
    /// and an inspector called in to diagnose a failing flush is not left
    /// waiting. A successful report then states the deadline as it stands
    /// after answering, since the requests it counted are gone.
    fn answer_after_flush(
        &mut self,
        result: Result<FlushReport, RuntimeError>,
    ) -> Result<FlushReport, RuntimeError> {
        let flush_error = result.as_ref().err();
        let shared = self.shared.clone();
        shared.answer_inspection(self, flush_error);
        result.map(|report| FlushReport {
            next_deadline: self.next_deadline(),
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
            if let Some(input) = self.shared.notification_input.borrow().as_ref() {
                input.error_from_current_input.set(Some(current_input));
            }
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
            || self.window.shared.requested_focus.borrow().is_some()
            || !self.shared.computations.borrow().is_empty()
            || self.shared.component_requests_pending()
            || self.drag_needs_service_in_window()
    }

    /// Promotes every deadline due by `now` to a paint invalidation.
    fn promote_due_deadlines(&self, now: Duration) {
        loop {
            let due = self
                .window
                .shared
                .deadlines
                .borrow()
                .first_key_value()
                .map(|(key, _)| *key);
            let Some(key) = due.filter(|(time, _)| *time <= now) else {
                break;
            };
            let weak = self.window.shared.deadlines.borrow_mut().remove(&key);
            if let Some(node) = weak.and_then(|weak| weak.upgrade()) {
                node.deadline.set(None);
                node.invalidate(Invalidation::Paint);
            }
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
        let focus_chain = self.ownership_chain(window.focused.get());
        let capture_chain = self.ownership_chain(window.capture.get());
        entry
            .children
            .iter()
            .filter_map(|serial| {
                let child = self.entries.get(serial)?;
                Some(ChildInfo {
                    detachable: child.node.detachable.borrow().clone(),
                    key: child.key.clone(),
                    label: child.label.clone(),
                    rich_label: child.rich_label.clone(),
                    id: WidgetId(child.node.clone()),
                    visible: child.node.visible.get(),
                    focus_within: focus_chain.contains(serial),
                    captures_pointer: capture_chain.contains(serial),
                })
            })
            .collect()
    }

    /// Reads the bound labels (`Element::with_label` with a binding) of the
    /// children `serials` with the parent's update context, storing the text
    /// in each child's metadata and in the context's child snapshot.
    ///
    /// Adds each changed child's previous label and rich label to `previous`,
    /// also when a later child's label fails to read; the caller restores them
    /// when the parent's update fails.
    fn resolve_child_labels(
        &mut self,
        serials: &[u64],
        cx: &mut UpdateContext,
        previous: &mut Vec<PreviousLabel>,
    ) -> Result<(), RuntimeError> {
        for serial in serials {
            let Some(entry) = self.entries.get(serial) else {
                continue;
            };
            let Some(source) = entry
                .label_source
                .clone()
                .filter(crate::TextSource::is_bound)
            else {
                continue;
            };
            let leading = entry.label_leading.clone();
            let content = source.read(cx)?;
            let label = content.plain_text();
            let rich_label = match leading {
                Some(icon) => Some(content.leading_icon(icon)),
                None if content.as_plain().is_some() => None,
                None => Some(content),
            };
            if let Some(entry) = self.entries.get_mut(serial)
                && (entry.label.as_deref() != Some(label.as_str())
                    || entry.rich_label != rich_label)
            {
                previous.push((
                    *serial,
                    entry.label.replace(label.clone()),
                    std::mem::replace(&mut entry.rich_label, rich_label.clone()),
                ));
            }
            if let Some(info) = cx
                .children
                .iter_mut()
                .find(|info| info.id.0.serial == *serial)
            {
                info.label = Some(label);
                info.rich_label = rich_label;
            }
        }
        Ok(())
    }

    /// Runs one queued component's update, returning whether it ran: an
    /// unmounted, hidden or no longer dirty component is skipped.
    fn update_component(&mut self, serial: u64) -> Result<bool, RuntimeError> {
        #[cfg(debug_assertions)]
        let promoted = self.surface_kind(serial).is_some() || self.stacked_child(serial);
        self.window.shared.pending.borrow_mut().remove(&serial);
        let children = self.child_snapshot(serial);
        let Some(entry) = self.entries.get_mut(&serial) else {
            return Ok(false);
        };
        if !entry.node.visible.get() {
            return Ok(false);
        }
        let Some(kind) = entry.node.dirty.take() else {
            return Ok(false);
        };
        entry.node.stop_deadline();
        entry.subscriptions.clear();
        entry.node.animated.set(false);
        let was_focusable = entry.component.focusable();
        let mut context = UpdateContext {
            children,
            node: entry.node.clone(),
            kind,
            subscriptions: Vec::new(),
            series: Vec::new(),
            deadline: None,
        };
        let mut child_serials = entry.children.clone();
        if entry.node.logical_parent().is_none() {
            // A root has no parent to read its own bound label.
            child_serials.push(serial);
        }
        // Bound child labels are read for this parent, so a change updates
        // it again and its children's metadata is current in its update.
        let mut previous = Vec::new();
        let resolved = self.resolve_child_labels(&child_serials, &mut context, &mut previous);
        let Some(entry) = self.entries.get_mut(&serial) else {
            return Ok(false);
        };
        entry.node.hover_reader.set(false);
        entry.node.focus_update_reader.set(false);
        entry.node.motion_reader.set(false);
        entry.node.viewport_update.set(false);
        let guard = EvaluationGuard::new(entry.node.clone(), kind);
        let result = {
            let _timing = self.shared.profiler.span(
                crate::ProfileOperation::Update,
                Some(serial),
                &entry.key,
            );
            match &resolved {
                Ok(()) => entry.component.update(&mut context),
                Err(error) => Err(error.clone()),
            }
        };
        if result.is_err() {
            self.note_failure(serial, FailurePhase::Update);
        }
        if result.is_err() {
            // A rejected update commits no child label it read: each one it
            // replaced gets back what it held before the update.
            for (child, label, rich_label) in previous {
                if let Some(child) = self.entries.get_mut(&child) {
                    child.label = label;
                    child.rich_label = rich_label;
                }
            }
        }
        let Some(entry) = self.entries.get_mut(&serial) else {
            return Ok(false);
        };
        self.shared.record(
            crate::EventKind::Update,
            Some(serial),
            None,
            || match &result {
                Ok(()) => crate::EventStatus::Succeeded,
                Err(error) => crate::EventStatus::Failed(error.to_string()),
            },
        );
        entry.subscriptions = std::mem::take(&mut context.subscriptions);
        if result.is_ok() {
            entry.series = std::mem::take(&mut context.series);
        } else {
            // A failed update may not have reached every series it reads. Those
            // of the last successful one stay active until the retry, or they
            // would discard what arrives.
            for series in &entry.series {
                let kind = crate::live_data::series::READ_KIND;
                entry
                    .subscriptions
                    .push(series.subscribe(&entry.node, kind));
            }
        }
        if result.is_ok() {
            entry.paint_dirty.set(true);
            if entry.component.opacity() != entry.last_opacity.get() {
                entry.node.window().scene_dirty.set(true);
            }
            #[cfg(debug_assertions)]
            {
                let previous = self.shared.phase.replace(Phase::Inspect);
                let _inspection_guard = InspectionGuard {
                    shared: self.shared.clone(),
                    previous,
                };
                let mut details = entry.component.inspect();
                if promoted {
                    details.validation.overlap = crate::OverlapPolicy::Allow;
                }
                // Geometry committed in another window, before a move's
                // destination lays the node out, is not this window's, as
                // the move's relocation already recorded.
                let committed = entry.node.committed_geometry();
                details.box_model.border_box =
                    committed.and_then(|_| entry.node.bounds.get().map(crate::Rect::values));
                details.validation.clip =
                    committed.and_then(|_| entry.node.clip.get().map(crate::Rect::values));
                let measured_height = entry.node.measured_height();
                self.validator.update(
                    serial,
                    crate::tooling::validation::development::NodeData {
                        measured_height,
                        measured_width: entry.node.measured_width(),
                        slot: entry.node.slot_extent(),
                        collection: entry.component.collection_extent(),
                        parent: entry.node.presentation_parent_serial(),
                        window: entry.node.window().serial,
                        key: entry.key.clone(),
                        visible: entry.node.visible.get(),
                        focused: self
                            .window
                            .focus
                            .as_ref()
                            .is_some_and(|id| id.0.serial == serial),
                        has_semantics: details.semantics.is_some(),
                        box_model: details.box_model,
                        hints: details.validation,
                    },
                );
            }
            if let Some(deadline) = context.deadline.filter(|_| entry.node.is_presented()) {
                entry.node.deadline.set(Some(deadline));
                self.window
                    .shared
                    .deadlines
                    .borrow_mut()
                    .insert((deadline, serial), Rc::downgrade(&entry.node));
            }
            entry
                .node
                .presentation_suspended
                .set(context.deadline.is_some() && !entry.node.is_presented());
            guard.succeeded.set(true);
        }
        drop(guard);
        result?;
        if was_focusable && !entry.component.focusable() {
            entry.node.lose_context();
            if !entry.node.input_cancelled.replace(true) {
                entry.component.cancel_input(&mut EventContext {
                    node: entry.node.clone(),
                });
            }
            if self
                .window
                .focus
                .as_ref()
                .is_some_and(|id| id.0.serial == serial)
            {
                entry.node.invalidate_focus_path();
                self.window.focus = None;
                self.window.shared.focused.set(None);
                self.window.shared.focus_node.borrow_mut().take();
                self.window.restore_focus = true;
                self.window.focus_fallback = Self::focus_fallback_of(&entry.node);
            }
        }
        self.refresh_child_visibility(serial);
        self.sync_view_scale(serial);
        Ok(true)
    }

    /// Applies the reparenting requests components made. On an error the
    /// unapplied requests stay queued ahead of any new ones.
    fn apply_requested_moves(&mut self) -> Result<(), RuntimeError> {
        let moves = std::mem::take(&mut *self.shared.requested_moves.borrow_mut());
        for (index, (child, parent, position)) in moves.iter().enumerate() {
            let (Some(child), Some(parent)) = (child.upgrade(), parent.upgrade()) else {
                continue;
            };
            if !child.mounted.get() || !parent.mounted.get() {
                continue;
            }
            if let Err(error) = self.reparent(&WidgetId(child), &WidgetId(parent), *position) {
                let mut queued = self.shared.requested_moves.borrow_mut();
                queued.splice(0..0, moves[index + 1..].to_vec());
                return Err(error);
            }
        }
        Ok(())
    }

    /// Reconciles the child descriptions components requested. On an error
    /// the unapplied requests stay queued ahead of any new ones.
    fn apply_requested_children(&mut self) -> Result<(), RuntimeError> {
        let requests = std::mem::take(&mut *self.shared.requested_children.borrow_mut());
        let mut requests = requests.into_iter();
        while let Some((owner, children)) = requests.next() {
            let Some(owner) = owner.upgrade() else {
                continue;
            };
            if !owner.mounted.get() {
                continue;
            }
            let mut trail = Vec::new();
            if let Err(error) =
                self.reconcile_children_traced(&WidgetId(owner.clone()), children, &mut trail)
            {
                trail.reverse();
                self.note_failure_at(owner.serial, FailurePhase::Reconcile, trail);
                let mut queued = self.shared.requested_children.borrow_mut();
                queued.splice(0..0, requests);
                return Err(error);
            }
            owner.children_current.set(true);
        }
        Ok(())
    }

    /// Delivers the text commands components requested to visible targets.
    /// On an error the undelivered commands stay queued ahead of any new ones.
    fn apply_requested_text_commands(&mut self) -> Result<(), RuntimeError> {
        let commands = std::mem::take(&mut *self.shared.requested_text_commands.borrow_mut());
        for (index, (target, command)) in commands.iter().enumerate() {
            let Some(node) = target.upgrade() else {
                continue;
            };
            if !node.mounted.get() || !node.visible.get() {
                continue;
            }
            if !self.entries.contains_key(&node.serial) {
                continue;
            }
            let result = if self.modal_allows_in_own_window(node.serial) {
                self.deliver_text_command(&node, *command)
            } else {
                Err(RuntimeError::ModalBlocked)
            };
            if let Err(error) = result {
                let mut queued = self.shared.requested_text_commands.borrow_mut();
                queued.splice(0..0, commands[index + 1..].to_vec());
                return Err(error);
            }
        }
        Ok(())
    }

    /// Unmounts the components whose removal was requested.
    fn apply_requested_removals(&mut self) -> Result<(), RuntimeError> {
        let removals = std::mem::take(&mut *self.shared.requested_removals.borrow_mut());
        for node in removals.into_values().filter_map(|node| node.upgrade()) {
            if node.mounted.get() {
                self.unmount(&WidgetId(node))?;
            }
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
                && self.window.surface_focus != self.window.shared.focused.get())
            || self.window.surfaces.iter().any(|surface| surface.departed)
        {
            self.sync_surfaces()?;
            self.window.surface_focus = self.window.shared.focused.get();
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

/// Marks an answering boundary while it runs; restored on unwinding too, so a
/// caught panic cannot leave every later flush silent.
pub(crate) struct AnswerBoundary {
    shared: Rc<Shared>,
}
impl AnswerBoundary {
    pub(crate) fn new(shared: Rc<Shared>) -> Self {
        shared.answer_depth.set(shared.answer_depth.get() + 1);
        Self { shared }
    }
}
impl Drop for AnswerBoundary {
    fn drop(&mut self) {
        self.shared
            .answer_depth
            .set(self.shared.answer_depth.get().saturating_sub(1));
    }
}

pub(super) struct InspectionGuard {
    pub(super) shared: Rc<Shared>,
    pub(super) previous: Phase,
}
impl Drop for InspectionGuard {
    fn drop(&mut self) {
        self.shared.phase.set(self.previous);
    }
}

struct EvaluationGuard {
    node: Rc<Node>,
    kind: Invalidation,
    succeeded: Cell<bool>,
}
impl EvaluationGuard {
    fn new(node: Rc<Node>, kind: Invalidation) -> Self {
        node.shared.phase.set(Phase::Update);
        Self {
            node,
            kind,
            succeeded: Cell::new(false),
        }
    }
}
impl Drop for EvaluationGuard {
    fn drop(&mut self) {
        self.node.shared.phase.set(Phase::Idle);
        if !self.succeeded.get() {
            self.node.invalidate(self.kind);
        }
    }
}
