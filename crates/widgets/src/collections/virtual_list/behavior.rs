//! The mounted list: updates, layout, input and painting.

use super::{
    Armed, Placement, RangeDrag, VirtualList,
    controller::{ListController, ListFollow, Notice, RevealRequest},
    drop::ListDropMark,
};
use crate::{
    ArrangeContext, ChangeOrigin, ColorRole, Component, ComponentDetails, Constraints, DragEvent,
    DragOutcome, DragPayload, DragPhase, DragPreview, DragRole, DrawError, DropResponse, Element,
    EventContext, InputOutcome, InspectValue, Invalidation, KeyCode, KeyEvent, KeyTransition,
    KeyboardState, Label, LayoutError, Length, ListDragItems, ListDrop, ListRevealReceipt,
    ListRevealStatus, MeasureContext, MetricRole, Orientation, Painter, Point, PointerButton,
    PointerEvent, PointerKind, Rect, RevealAlignment, RuntimeError, SemanticAction, SemanticRole,
    SemanticValue, Semantics, Shape, Signal, Size, UpdateContext,
    collections::{
        list_selection::Gesture,
        list_source::{ListSource, keyed_row},
    },
    shared::{manipulation::AUTOSCROLL_INTERVAL, scrollbar},
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// A served reveal can still report its row after navigation cancels its alignment.
pub(crate) struct PendingReveal {
    key: String,
    receipt: ListRevealReceipt,
    pub(crate) alignment: Cell<Option<RevealAlignment>>,
}

/// A list removed before mounting the requested row cancels the receipt.
#[derive(Default)]
pub(super) struct Revealing(pub(crate) Option<PendingReveal>);
impl Drop for Revealing {
    fn drop(&mut self) {
        if let Some(request) = self.0.take() {
            request.receipt.finish(ListRevealStatus::Cancelled);
        }
    }
}

/// The rows a list offers to content search: its current source and the
/// controller through which a hit for a row that is not mounted is revealed.
struct ListContent {
    items: ListSource,
    controller: Option<ListController>,
    revision: u64,
    mounted_current: bool,
}
impl crate::ContentRows for ListContent {
    fn len(&self) -> usize {
        self.items.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        self.items.key(index)
    }
    fn text(&self, index: usize) -> Option<String> {
        self.items.text(index)
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn mounted_rows_current(&self) -> bool {
        self.mounted_current
    }
    fn reveal(&self, key: &str) -> Result<ListRevealReceipt, RuntimeError> {
        // Only a list that has never been shown lacks a controller; a jump
        // shows the list before it reveals a row.
        self.controller
            .as_ref()
            .ok_or(RuntimeError::Hidden)?
            .reveal(key)
    }
}

/// The last request serial this list has read from its controller. A list
/// removed while a newer request is waiting, for example because it was
/// hidden and never updated again, cancels that request when no other list
/// has taken it, since no list attached later replays it.
#[derive(Default)]
pub(super) struct Unserved {
    pub(crate) seen: u64,
    pub(crate) source: Option<Signal<Option<RevealRequest>>>,
}
impl Drop for Unserved {
    fn drop(&mut self) {
        if let Some(Ok(Some(request))) = self.source.as_ref().map(Signal::get)
            && request.serial != self.seen
            && !request.claimed.get()
        {
            request.receipt.finish(ListRevealStatus::Cancelled);
        }
    }
}

impl Component for VirtualList {
    fn collection_extent(&self) -> Option<crate::CollectionExtent> {
        Some(self.extent_for_validation())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.apply_gate();
        match self.notices.get_mut().pop_front() {
            Some(Notice::Selection(Some(change))) => {
                if let Some(handler) = &mut self.on_selection {
                    handler(cx, &change)?;
                }
            }
            Some(Notice::MountedCount) => {
                if let (Some(state), Some(controller)) = (&self.scroll_state, &self.controller) {
                    state.count_pending.set(false);
                    controller.mounted.set_changed(state.mounted.get())?;
                }
            }
            Some(Notice::Scroll) => {
                if let (Some(state), Some(controller)) = (&self.scroll_state, &self.controller) {
                    state.pending.set(false);
                    if let Some(position) = state.last.get()
                        && !controller
                            .position
                            .get()?
                            .is_some_and(|last| last.same_view(position))
                    {
                        controller.position.set(Some(position))?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The source binding, axis, lanes, overscan, controller, selection and
        // owner options stay: they describe the retained rows and state.
        // Reporting items follows every description, also an owner's: it
        // changes only what inspection reads, from records kept either way.
        self.report = next.report;
        if self.owned_callbacks {
            // The owner adopted its new callbacks; a removal it recorded
            // discards undelivered changes, and a callback it gained needs an
            // update to see the selection it starts from.
            self.apply_gate();
            return (self.observes_selection() && self.selection_seen.is_none())
                .then_some(Invalidation::Paint);
        }
        let observed = self.on_selection.is_some();
        self.on_selection = next.on_selection;
        if self.on_selection.is_none() {
            self.discard_selection_changes();
        }
        // A new callback reports changes from the selection the update this
        // schedules sees.
        let mut update = !observed && self.on_selection.is_some();
        self.activate = next.activate;
        if self.row_press.is_some()
            && next.row_press.is_none()
            && self.selection.is_none()
            && !self.is_reorderable()
            && self.hovered_point.take().is_some()
        {
            update = true;
        }
        self.row_press = next.row_press;
        self.on_text = next.on_text;
        // The update re-reads whether the list is reorderable and cancels an
        // armed or active reorder that no longer is.
        update |= self.reorder.is_some() != next.reorder.is_some();
        self.reorder = next.reorder;
        self.placer = next.placer;
        self.drag_operations = next.drag_operations;
        if !self.reorder_permission.same_as(&next.reorder_permission) {
            self.reorder_permission = next.reorder_permission;
            update = true;
        }
        update.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.apply_gate();
        // Reordering needs both the callback and the permission; losing
        // either ends an armed or active reorder.
        let allowed = self.reorder_permission.read_paint(cx)? && self.reorder.is_some();
        if self.reorder_allowed && !allowed {
            if self.armed.is_some() || self.reordering {
                cx.cancel_input();
            } else if self.autoscroll != 0.0 {
                cx.cancel_timer();
            }
            self.armed = None;
            self.mark = None;
            self.autoscroll = 0.0;
        }
        self.reorder_allowed = allowed;
        // Reading focus subscribes the list to focus moving into, out of or
        // within it, so a row that loses focus stops being pinned promptly.
        let _ = cx.focus_within();
        self.focused = cx.focused();
        if let Some(column) = &self.marked_by {
            self.outline = cx.read_paint(column)?.is_none();
        }
        let items = cx.read(&self.items)?;
        let replaced = self.snapshot.as_ref() != Some(&items) || !self.rows_current;
        if let Some(range) = &mut self.ranges {
            range.update(cx)?;
            if self.range_drag.is_some() && (replaced || !self.focused) {
                self.range_drag = None;
                cx.cancel_input();
            }
        }
        self.rows_current = false;
        if replaced {
            // A position, and a key's slot, may now belong to another row:
            // no row keeps a rectangle placed for an earlier source.
            self.placed.get_mut().clear();
            self.placement.set(None);
            self.replacement_pending.set(true);
        }
        let mut follows = false;
        if let (Some(state), Some(controller)) = (&mut self.scroll_state, &self.controller) {
            self.notifier.get_or_insert_with(|| cx.notifier());
            let markers = cx.read_paint(&controller.markers)?;
            self.markers = (!markers.is_empty()).then_some(markers);
            let (serial, enabled) = cx.read(&controller.follow)?;
            if state.seen != Some(serial) {
                state.seen = Some(serial);
                state.awaiting_viewport.set(false);
                state.follow.set(if enabled {
                    ListFollow::Following
                } else {
                    ListFollow::Off
                });
                if enabled {
                    follows = true;
                    self.active_awaited.set(false);
                    // A parent layout error can leave placement pending even
                    // after the row's mount receipt has completed.
                    self.placement.set(None);
                    if let Some(request) = self.revealing.0.take() {
                        request.receipt.finish(ListRevealStatus::Superseded);
                    }
                }
                if serial != 0 {
                    state.origin.set(Some(ChangeOrigin::Application));
                    cx.request_layout();
                }
            }
        }
        // A replaced source, such as a filtered one, keeps the row at the top
        // of the viewport where it was, by key, rather than the numeric
        // offset, which would now show another row.
        let anchor = match (&self.snapshot, replaced) {
            (Some(previous), true) if !self.following() && self.offset.get() > 0.0 => {
                let axis = self.axis.borrow();
                let index = axis.line_at(self.offset.get()) * axis.lanes();
                previous
                    .key(index)
                    .map(|key| (key, self.offset.get() - axis.line_offset(index)))
            }
            _ => None,
        };
        {
            let mut axis = self.axis.borrow_mut();
            axis.set_count(items.len());
            // A position may now hold another row, so its measurement is stale.
            if replaced {
                axis.forget();
            }
        }
        if let Some((key, within)) = anchor
            && let Some(index) = items.index_of(&key)
        {
            let start = self.axis.borrow().line_offset(index);
            self.offset.set(start + within);
            cx.request_layout();
        }
        // Geometry and the anchor now describe this source, even if building
        // its rows later fails. Track row construction separately for search.
        self.snapshot = Some(items.clone());
        // A list without an application controller keeps its own, so content
        // search can reveal a row that is not mounted through the same
        // keyed request as an application would.
        if self.controller.is_none() {
            let controller = ListController::new(cx);
            self.reveal_seen = Unserved {
                seen: 0,
                source: Some(controller.reveal.clone()),
            };
            self.controller = Some(controller);
        }
        if let Some(selection) = self.selection.clone() {
            let active = cx.read_paint(&selection.active())?;
            self.selected = cx.read_paint(&selection.selected())?;
            if self.observes_selection() {
                self.notifier.get_or_insert_with(|| cx.notifier());
            }
            self.observe_selection(active.clone());
            // The position is resolved only when the key or the source changed,
            // since a source may answer `index_of` in linear time.
            if replaced || active != self.active {
                self.active_index = active.as_deref().and_then(|key| items.index_of(key));
                // An active item set from outside, by the application or an owner
                // such as a tree, is shown like one reached by the keyboard. One
                // the source does not have yet is shown when it arrives.
                let shows = active != self.active || self.active_awaited.get();
                // Following the end, requested for the same update, comes first.
                self.active_awaited
                    .set(shows && !follows && active.is_some() && self.active_index.is_none());
                if shows && let Some(index) = self.active_index {
                    let origin = selection.last_origin();
                    self.navigate(
                        self.axis().reveal(index, self.offset.get(), self.main()),
                        origin,
                    );
                    // Even an item that fits by the estimate may move out of
                    // view once the lines before it are measured.
                    self.settle(Placement::nearest(index, origin));
                    cx.request_layout();
                }
                self.active = active;
            }
        }
        if let Some(controller) = &self.controller
            && let Some(request) = cx.read(&controller.reveal)?
            && request.serial != self.reveal_seen.seen
        {
            self.reveal_seen.seen = request.serial;
            self.active_awaited.set(false);
            request.claimed.set(true);
            if let Some(older) = self.revealing.0.take() {
                older.receipt.finish(ListRevealStatus::Superseded);
            }
            if let Some(index) = items.index_of(&request.key) {
                self.placement.set(None);
                self.aim(Placement {
                    index,
                    alignment: request.alignment,
                    origin: ChangeOrigin::Reveal,
                });
                cx.request_layout();
                self.revealing.0 = Some(PendingReveal {
                    key: request.key,
                    receipt: request.receipt,
                    alignment: Cell::new(Some(request.alignment)),
                });
            } else {
                request.receipt.finish(ListRevealStatus::NotFound);
            }
        }
        // A reveal aimed with the earlier row height is aimed again.
        if self.extent_changed.take()
            && let Some(request) = &self.revealing.0
            && let Some(alignment) = request.alignment.get()
            && let Some(index) = items.index_of(&request.key)
        {
            self.aim(Placement {
                index,
                alignment,
                origin: ChangeOrigin::Reveal,
            });
            cx.request_layout();
        }
        // Resolve navigation against the prior viewport before following.
        // Compute the range here because navigation can invalidate the window
        // that prompted this update.
        if self.following() {
            let end = self.axis().maximum_offset(self.main());
            if self.offset.replace(end) != end || replaced {
                cx.request_layout();
            }
        }
        let (start, end) = self.wanted();
        let count = self.axis().count();
        let (start, end) = (start.min(count), end.min(count));
        // Items outside the range stay mounted while they own focus or a
        // gesture, or while the owner keeps them.
        let kept = match &self.keep {
            Some(key) => cx.read(key)?.and_then(|key| items.index_of(&key)),
            None => None,
        };
        let pinned = cx
            .children()
            .iter()
            .filter(|child| child.focus_within() || child.captures_pointer())
            .filter_map(|child| items.index_of(child.key()))
            .chain(kept);
        let mut wanted = Vec::new();
        for index in self.axis().mount_order(start..end, pinned) {
            wanted.push((index, items.key(index).ok_or(LayoutError::InvalidChild)?));
        }
        // A rejected request leaves the previous children mounted, so the
        // rows are requested again until the runtime adopts them, even when
        // the wanted rows are the ones requested last.
        if replaced || wanted != self.mounted || !cx.children_adopted() {
            let mut elements = Vec::with_capacity(wanted.len());
            for (index, key) in &wanted {
                let row = items.build(*index).ok_or(LayoutError::InvalidChild)?;
                elements.push(row.into_element(key.clone()));
            }
            // A row entering or leaving the requested rows keeps no record,
            // so a newly mounted row never inherits a rectangle. Records only
            // exist for rows requested before, so this keeps the rows that
            // stay requested, and with them their retained components.
            let staying: HashSet<&str> = wanted.iter().map(|(_, key)| key.as_str()).collect();
            self.placed
                .get_mut()
                .retain(|key, _| staying.contains(key.as_str()));
            cx.request_children(elements);
            self.mounted = wanted;
            cx.request_layout();
        } else if self.placement.get().is_some() && self.range != (start, end) {
            // Pinned rows can keep the mounted set unchanged across a range
            // change. Still finish the placement in this layout cycle.
            cx.request_layout();
        }
        self.range = (start, end);
        // A requested row completes its receipt once it is mounted and stays
        // wanted; mounting it schedules the next update, which finds it.
        if let Some(PendingReveal {
            key,
            receipt,
            alignment,
        }) = &self.revealing.0
        {
            let wanted = self.mounted.iter().any(|(_, wanted)| wanted == key);
            let index = items.index_of(key);
            if index.is_none() {
                receipt.finish(ListRevealStatus::NotFound);
                self.revealing.0 = None;
            } else if !wanted && self.main() > 0. {
                // A competing navigation displaced the target. Before first
                // layout the window is empty and the request still stands.
                receipt.finish(ListRevealStatus::Superseded);
                self.revealing.0 = None;
            } else if wanted
                && let Some(child) = cx.children().iter().find(|child| child.key() == key)
            {
                receipt.finish(ListRevealStatus::Mounted(child.id().clone()));
                if let Some(alignment) = alignment.get()
                    && (alignment != RevealAlignment::Nearest || self.axis().is_estimated())
                {
                    // The initial offset may have used estimates or an empty
                    // viewport. Finish placement with the adopted row's size.
                    self.placement.set(index.map(|index| Placement {
                        index,
                        alignment,
                        origin: ChangeOrigin::Reveal,
                    }));
                    cx.request_layout();
                }
                self.revealing.0 = None;
            }
        }
        self.rows_current = true;
        Ok(())
    }

    fn can_reveal(&self) -> bool {
        true
    }

    fn content_rows(&self) -> Option<Rc<dyn crate::ContentRows>> {
        // The legacy optional hook cannot report unavailable bound rows.
        // Runtime uses the fallible hook below and preserves those failures.
        self.try_content_rows().unwrap_or_default()
    }

    fn try_content_rows(&self) -> Result<Option<Rc<dyn crate::ContentRows>>, RuntimeError> {
        // Hidden lists do not update presentation, but searches need the current
        // source. The search retains this allocation, so its identity cannot be
        // reused while its cursor still references it.
        let items = self.items.get()?;
        let revision = Rc::as_ptr(&items.0).cast::<()>() as usize as u64;
        let mounted_current = self.rows_current && self.snapshot.as_ref() == Some(&items);
        Ok(Some(Rc::new(ListContent {
            items,
            controller: self.controller.clone(),
            revision,
            mounted_current,
        })))
    }

    fn descendant_tab_stops(&self) -> bool {
        self.item_stops
    }

    fn focusable(&self) -> bool {
        if self.selection.is_some() {
            self.axis().count() > 0
        } else {
            self.overflows()
        }
    }

    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.follow_row_height(cx)?;
        // The natural size of an unconstrained list; a long list is given a
        // viewport, so the rounding of a huge extent never places anything.
        let extent = self.axis().extent() as f32;
        Ok(if self.horizontal {
            Size::new(
                available.width().unwrap_or(extent),
                available.height().unwrap_or(0.0),
            )?
        } else {
            Size::new(
                available.width().unwrap_or(0.0),
                available.height().unwrap_or(extent),
            )?
        })
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.viewport.set(size);
        self.bar_extents
            .set(scrollbar::ScrollbarMetrics::read(cx.measurement()));
        self.follow_row_height(cx.measurement())?;
        if self.axis().is_estimated() {
            self.measure_lines(cx, size)?;
        }
        let placement = self.placement.take();
        if let Some(target) = placement {
            self.aim(target);
        }
        let axis = self.axis();
        let maximum = axis.maximum_offset(self.main());
        let next = if self.following() {
            maximum
        } else {
            axis.clamp_offset(self.offset.get(), self.main())
        };
        self.offset.set(next);
        if self.main() > 0.
            && let Some(state) = &self.scroll_state
            && state.awaiting_viewport.take()
            && next == maximum
        {
            state.follow.set(ListFollow::Following);
        }
        drop(axis);
        let shown = Rect::from_size(size);
        let mut placed = HashMap::with_capacity(cx.len());
        // Whether the children are the rows last requested, which they are
        // unless the runtime rejected that request.
        let mut adopted = cx.children_adopted();
        for child in 0..cx.len() {
            let key = cx.measurement().key(child)?;
            let Some(index) = self
                .mounted
                .iter()
                .find(|(_, mounted)| mounted == key)
                .map(|(index, _)| *index)
            else {
                // A row left mounted by a request the runtime rejected. It is
                // no longer wanted, so it is laid out where it shows nothing,
                // and the next update requests the rows again.
                adopted = false;
                cx.place_clipped(child, shown, Rect::from_size(Size::ZERO))?;
                continue;
            };
            let key = key.to_owned();
            let slot = self.slot(index)?;
            let visible = slot.intersection(shown);
            if !visible.is_empty() {
                placed.insert(key, visible);
            }
            // A fixed-extent list gives every line the same extent along its
            // axis, so an item that needs more is cut off: declaring the slot
            // lets development validation report it. An estimated list sizes
            // its lines from its items.
            if self.axis().is_estimated() {
                cx.place_clipped(child, slot, slot)?;
            } else {
                let axis = if self.horizontal {
                    Orientation::Horizontal
                } else {
                    Orientation::Vertical
                };
                cx.place_fixed_slot(child, slot, slot, axis)?;
            }
        }
        if adopted {
            self.replacement_pending.set(false);
        } else {
            cx.request_update();
        }
        // Rows the runtime adopted for a replaced source may still show the
        // previous one until a request for it succeeds.
        if self.replacement_pending.get() {
            placed.clear();
        }
        *self.placed.borrow_mut() = placed;
        if adopted {
            // Hidden rows stay mounted but are absent from the layout context.
            self.observe_layout(self.mounted.len());
        }
        let wanted = self.wanted();
        if wanted != self.range {
            // Newly mounted lines before the target can shift its position
            // again. The index is valid only for this source and navigation
            // clears it, including a later request to follow the end.
            if self.axis().is_estimated() {
                self.placement.set(placement);
            }
            cx.request_update();
        }
        // If the row height changed while a reveal is pending, schedule the
        // update that aims it again even when the mounted range did not change;
        // otherwise clear the flag so a later reveal does not see a stale one.
        if self.extent_changed.get() {
            if self.revealing.0.is_some() {
                cx.request_update();
            } else {
                self.extent_changed.set(false);
            }
        }
        Ok(())
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        if let Some(drag) = &mut self.range_drag {
            match event.kind() {
                PointerKind::Move => {
                    if drag.pointer.is_some()
                        || point.distance(drag.origin) >= crate::DRAG_THRESHOLD
                    {
                        drag.pointer = Some(point);
                        self.extend_drag(cx, point, false)?;
                    }
                    return Ok(InputOutcome::Handled);
                }
                PointerKind::Release(PointerButton::Primary) => {
                    let moved = drag.pointer.is_some()
                        || point.distance(drag.origin) >= crate::DRAG_THRESHOLD;
                    self.end_range_drag(cx);
                    if moved {
                        self.extend_drag(cx, point, false)?;
                    }
                    return Ok(InputOutcome::Handled);
                }
                _ => {}
            }
        }
        // The bar under the pointer shows that it can be dragged. Moving onto an
        // item that takes the pointer delivers `Leave` here, which clears it.
        if self.drag.is_none() && matches!(event.kind(), PointerKind::Move | PointerKind::Leave) {
            let over = event.kind() == PointerKind::Move
                && !event.is_outside()
                && cx.pointer_inside()
                && self.hit_test_foreground(point);
            self.set_bar_hover(cx, over);
            let row = if !over
                && event.kind() == PointerKind::Move
                && !event.is_outside()
                && cx.pointer_inside()
                && (self.selection.is_some() || self.row_press.is_some() || self.is_reorderable())
            {
                self.item_at(point).map(|_| point)
            } else {
                None
            };
            self.set_row_hover(cx, row);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if cx.pointer_inside() && !event.is_outside() =>
            {
                if self.overflows() {
                    let bar = self.bar()?;
                    if bar.track.contains(point) {
                        let grab = bar.grab(point);
                        cx.capture_pointer()?;
                        self.drag = Some(grab);
                        self.drag_to(cx, point)?;
                        return Ok(InputOutcome::Handled);
                    }
                }
                let item = self.item_at(point);
                let modifiers = cx.modifiers();
                // Pressing one of several selected items keeps them all, so they
                // can be dragged together; a plain release narrows it instead.
                let deferred = self.reorder.is_some()
                    && self.reorder_allowed
                    && !modifiers.shift
                    && !modifiers.control
                    && self.selected.len() > 1
                    && item
                        .and_then(|index| self.snapshot.as_ref()?.key(index))
                        .is_some_and(|key| self.selected.contains(&key));
                if self.reorder.is_some()
                    && self.reorder_allowed
                    && let Some(key) = item.and_then(|index| self.snapshot.as_ref()?.key(index))
                {
                    cx.capture_pointer()?;
                    self.armed = Some(Armed {
                        origin: event.position(),
                        key,
                        deferred,
                    });
                }
                if self.selection.is_some()
                    && let Some(index) = item
                {
                    cx.request_focus();
                    let mut extending = false;
                    if let Some(range) = &self.ranges
                        && !modifiers.control
                        && !modifiers.alt
                        && !modifiers.super_key
                    {
                        extending = modifiers.shift;
                        if range.select(index, Some(point.x()), extending)? {
                            cx.capture_pointer()?;
                            self.range_drag = Some(RangeDrag {
                                origin: point,
                                pointer: None,
                                scheduled: false,
                            });
                        }
                    }
                    if extending {
                        self.choose(
                            cx,
                            index,
                            Gesture::Move {
                                extend: false,
                                keep: true,
                            },
                        )?;
                    } else if !deferred {
                        self.choose(
                            cx,
                            index,
                            Gesture::Press {
                                extend: modifiers.shift,
                                toggle: modifiers.control,
                            },
                        )?;
                    }
                }
                if let Some(press) = &mut self.row_press
                    && let Some(index) = item
                    && let Some((_, key)) = self.mounted.iter().find(|(row, _)| *row == index)
                    && self
                        .placed
                        .borrow()
                        .get(key)
                        .is_some_and(|slot| slot.contains(point))
                {
                    press(cx, key)?;
                    return Ok(InputOutcome::Handled);
                }
                if (item.is_some() && self.selection.is_some()) || self.armed.is_some() {
                    return Ok(InputOutcome::Handled);
                }
            }
            PointerKind::Move if self.armed.is_some() => {
                if let Some(armed) = &self.armed
                    && event.position().distance(armed.origin) >= crate::DRAG_THRESHOLD
                {
                    // The pressed item by key; it may have moved or gone.
                    let index = self
                        .snapshot
                        .as_ref()
                        .and_then(|items| items.index_of(&armed.key));
                    self.armed = None;
                    let Some(index) = index else {
                        cx.release_pointer();
                        return Ok(InputOutcome::Handled);
                    };
                    let keys = self.dragged_keys(index);
                    let preview = match (keys.len(), self.snapshot.as_ref()) {
                        (1, Some(items)) => keyed_row(items, index)
                            .map_or_else(DragPreview::none, DragPreview::element),
                        (count, _) => DragPreview::element(Element::new(
                            "items",
                            Label::new(
                                cx.strings()
                                    .format(crate::UiMessage::DragItemCount { count }),
                            ),
                        )),
                    };
                    if !keys.is_empty() {
                        cx.start_drag(
                            DragPayload::new(ListDragItems::new(keys)),
                            self.drag_operations,
                            preview,
                        )?;
                        self.reordering = true;
                    }
                }
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) if self.armed.is_some() => {
                if let Some(armed) = self.armed.take() {
                    cx.release_pointer();
                    if armed.deferred
                        && let Some(index) = self
                            .snapshot
                            .as_ref()
                            .and_then(|items| items.index_of(&armed.key))
                    {
                        self.choose(
                            cx,
                            index,
                            Gesture::Press {
                                extend: false,
                                toggle: false,
                            },
                        )?;
                    }
                }
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Move if self.drag.is_some() => {
                self.drag_to(cx, point)?;
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.drag_to(cx, point)?;
                self.drag = None;
                cx.release_pointer();
                let over =
                    !event.is_outside() && cx.pointer_inside() && self.hit_test_foreground(point);
                self.set_bar_hover(cx, over);
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Scroll(delta) => {
                // A wheel with one axis still scrolls a horizontal list.
                let amount = if self.horizontal && delta.x() != 0.0 {
                    delta.x()
                } else {
                    delta.y()
                };
                if self.scroll(
                    cx,
                    self.offset.get() + f64::from(amount),
                    ChangeOrigin::User,
                )? {
                    return Ok(InputOutcome::Handled);
                }
            }
            _ => {}
        }
        Ok(InputOutcome::Ignored)
    }

    fn text_input(&mut self, cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        match &mut self.on_text {
            Some(handler) => handler(cx, text),
            None => Ok(()),
        }
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !matches!(
            event.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.range_drag.is_some() {
            self.end_range_drag(cx);
            // The owner handles Escape after any header or scrollbar gesture.
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.drag.take().is_some() {
            // The drag's emphasis ends; as on release, the bar stays emphasized
            // only if the stationary pointer is still over it.
            cx.release_pointer();
            let over = cx
                .pointer_position()
                .filter(|_| cx.pointer_inside())
                .and_then(|point| cx.to_local(point))
                .is_some_and(|point| self.hit_test_foreground(point));
            self.set_bar_hover(cx, over);
            cx.invalidate(Invalidation::Paint);
            return Ok(InputOutcome::Handled);
        }
        if self.selection.is_some() {
            let pressed = event.transition == KeyTransition::Pressed;
            let (forward, backward) = if self.horizontal {
                (KeyCode::ArrowRight, KeyCode::ArrowLeft)
            } else {
                (KeyCode::ArrowDown, KeyCode::ArrowUp)
            };
            let modifiers = keys.chord_modifiers(event);
            // The keyboard equivalent of dragging the active item one place.
            if self.reorder.is_some()
                && self.reorder_allowed
                && crate::shared::keys::alt_only(modifiers)
                && (control == forward || control == backward)
            {
                self.move_by_key(cx, control == forward)?;
                return Ok(InputOutcome::Handled);
            }
            match (control, self.active_index) {
                // Allow unmodified Space and Ctrl+Space (non-contiguous toggle
                // while holding Control during keyboard navigation), leaving
                // Shift/Alt/Super chords to command bindings.
                (KeyCode::Space, Some(index))
                    if pressed && !(modifiers.shift || modifiers.alt || modifiers.super_key) =>
                {
                    self.choose(cx, index, Gesture::Toggle)?;
                    return Ok(InputOutcome::Handled);
                }
                (KeyCode::Enter, Some(_))
                    if pressed && modifiers == crate::Modifiers::default() =>
                {
                    if let (Some(activate), Some(key)) = (&mut self.activate, &self.active) {
                        activate(cx, key)?;
                        return Ok(InputOutcome::Handled);
                    }
                    return Ok(InputOutcome::Ignored);
                }
                _ => {}
            }
            // Shift extends and Control keeps; Alt along the list belongs to
            // reordering, which falls through here only when denied. Other
            // chords are left to command bindings.
            let reorder_key = self.reorder.is_some()
                && (control == forward || control == backward)
                && crate::shared::keys::alt_only(modifiers);
            if modifiers.super_key || (modifiers.alt && !reorder_key) {
                return Ok(InputOutcome::Ignored);
            }
            let Some(index) = self.destination(control) else {
                return Ok(InputOutcome::Ignored);
            };
            let mut extending = false;
            if let Some(range) = &self.ranges
                && !modifiers.control
            {
                extending = modifiers.shift;
                range.select(index, None, extending)?;
            }
            self.choose(
                cx,
                index,
                Gesture::Move {
                    extend: modifiers.shift && !extending,
                    keep: modifiers.control || extending,
                },
            )?;
            return Ok(InputOutcome::Handled);
        }
        // Modified scrolling chords are left to command bindings.
        if cx.modifiers() != crate::Modifiers::default() {
            return Ok(InputOutcome::Ignored);
        }
        let old = self.offset.get();
        let page = f64::from(self.main() * scrollbar::PAGE_STEP_FRACTION);
        let step = f64::from(self.axis().item_extent());
        let (forward, backward) = if self.horizontal {
            (KeyCode::ArrowRight, KeyCode::ArrowLeft)
        } else {
            (KeyCode::ArrowDown, KeyCode::ArrowUp)
        };
        let next = if control == forward {
            old + step
        } else if control == backward {
            old - step
        } else {
            match control {
                KeyCode::PageDown => old + page,
                KeyCode::PageUp => old - page,
                KeyCode::Home => 0.0,
                KeyCode::End => self.axis().extent(),
                _ => return Ok(InputOutcome::Ignored),
            }
        };
        let moved = self.scroll(cx, next, ChangeOrigin::User)?;
        if moved
            && control == KeyCode::End
            && let Some(last) = self.axis().count().checked_sub(1)
        {
            // The far end is an estimate until its lines are measured.
            self.settle(Placement {
                index: last,
                alignment: RevealAlignment::End,
                origin: ChangeOrigin::User,
            });
        }
        Ok(if moved {
            InputOutcome::Handled
        } else {
            InputOutcome::Ignored
        })
    }

    fn reveal(&mut self, cx: &mut EventContext, rect: Rect) -> Result<bool, RuntimeError> {
        // Compared in local pixels, where the scroll offset is measured.
        let (Some(size), Some(rect)) = (cx.size(), cx.to_local_rect(rect)) else {
            return Ok(false);
        };
        let (start, extent, target, length) = if self.horizontal {
            (0.0, size.width(), rect.x(), rect.width())
        } else {
            (0.0, size.height(), rect.y(), rect.height())
        };
        let delta = scrollbar::reveal_delta(start, extent, target, length);
        self.scroll(
            cx,
            self.offset.get() + f64::from(delta),
            ChangeOrigin::Reveal,
        )
    }

    fn hit_test_foreground(&self, point: Point) -> bool {
        self.overflows() && self.bar().is_ok_and(|bar| bar.track.contains(point))
    }

    fn input_reset(&mut self) {
        self.range_drag = None;
        self.drag = None;
        self.armed = None;
        self.bar_hover = false;
        self.hovered_point = None;
        // Hiding ends a drop indication without a `Leave`. A pending
        // autoscroll tick then finds nothing to do and stops.
        self.mark = None;
        self.autoscroll = 0.0;
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.set_bar_hover(cx, false);
            self.set_row_hover(cx, None);
        }
    }

    fn drag_event(
        &mut self,
        cx: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        let Some(items) = event.payload().downcast_ref::<ListDragItems>() else {
            return Ok(DropResponse::Rejected);
        };
        if !self.reorder_allowed || self.reorder.is_none() || event.phase() == DragPhase::Leave {
            self.end_drop_indication(cx);
            return Ok(DropResponse::Rejected);
        }
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(DropResponse::Rejected);
        };
        // A list above the target scrolls at its edges and marks nothing.
        let candidate = event.role() == DragRole::Candidate;
        let placement = candidate
            .then(|| self.placement_at(items.keys(), point))
            .flatten();
        if event.phase() == DragPhase::Drop {
            self.end_drop_indication(cx);
            let Some(placement) = placement else {
                return Ok(DropResponse::Forbidden);
            };
            let position = placement.position;
            let internal = *event.source() == cx.id();
            let Some(reorder) = &mut self.reorder else {
                return Ok(DropResponse::Rejected);
            };
            let performed = reorder(
                cx,
                &ListDrop {
                    items: items.keys(),
                    position,
                    operation: event.preferred(),
                    internal,
                },
            )?;
            return Ok(if performed {
                DropResponse::Accepted(event.preferred())
            } else {
                DropResponse::Rejected
            });
        }
        let mark = placement.as_ref().map(|placement| placement.mark);
        if self.mark != mark {
            self.mark = mark;
            cx.invalidate(Invalidation::Paint);
        }
        let speed = self.autoscroll_at(point);
        if speed != 0.0 && self.autoscroll == 0.0 {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else if speed == 0.0 && self.autoscroll != 0.0 {
            cx.cancel_timer();
        }
        self.autoscroll = speed;
        Ok(if candidate && placement.is_none() {
            DropResponse::Forbidden
        } else {
            DropResponse::Accepted(event.preferred())
        })
    }

    fn drag_finished(&mut self, cx: &mut EventContext, _: DragOutcome) -> Result<(), RuntimeError> {
        self.reordering = false;
        self.armed = None;
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }

    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some(point) = self.range_drag.as_ref().and_then(|d| d.pointer) {
            return self.extend_drag(cx, point, true);
        }
        if self.autoscroll == 0.0 || !cx.drag_active() {
            self.autoscroll = 0.0;
            return Ok(());
        }
        // The rows move under a still pointer, so the runtime resolves the drag
        // again after this layout and the insertion line follows.
        if self.scroll(
            cx,
            self.offset.get() + f64::from(self.autoscroll),
            ChangeOrigin::User,
        )? {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else {
            self.autoscroll = 0.0;
        }
        Ok(())
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if self.ranges.is_none()
            && self.selected.is_empty()
            && self.hovered_point.is_none()
            && self.markers.is_none()
        {
            return Ok(());
        }
        let bounds = Rect::from_size(painter.size());
        let hovered_index = self.hovered_point.and_then(|point| self.item_at(point));
        let thickness = 2. * painter.metric(MetricRole::FocusWidth);
        for (index, key) in &self.mounted {
            let selected = self.selected.contains(key);
            let hovered = hovered_index == Some(*index);
            let marker = self.markers.as_ref().and_then(|markers| markers.get(key));
            if self.ranges.is_none() && !selected && !hovered && marker.is_none() {
                continue;
            }
            let slot = self.slot(*index)?;
            if selected || hovered {
                painter.fill_rect(
                    slot.intersection(bounds),
                    painter.color(if selected && self.focused {
                        ColorRole::SelectionFocused
                    } else if selected {
                        ColorRole::Selection
                    } else {
                        ColorRole::SurfaceHover
                    }),
                );
            }
            if let Some(range) = &self.ranges {
                range.paint(painter, *index, slot.intersection(bounds))?;
            }
            // Paint below children so an editor or a table cell always has
            // its whole focus outline, even at the edge of the viewport.
            if let Some(role) = marker {
                let [x, y, w, h] = slot.values();
                let stripe = if self.horizontal {
                    Rect::new(x, y, w, thickness.min(h))?
                } else {
                    Rect::new(x, y, thickness.min(w), h)?
                }
                .intersection(bounds);
                if !stripe.is_empty() {
                    painter.fill_rect(stripe, painter.color(*role));
                }
            }
        }
        Ok(())
    }

    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        // While a drop is indicated, it takes precedence over focus.
        if self.focused
            && self.outline
            && self.mark.is_none()
            && let Some(index) = self.active_index
            && let Some((_, key)) = self.mounted.iter().find(|(mounted, _)| *mounted == index)
        {
            let slot = self.slot(index)?.intersection(Rect::from_size(size));
            if slot.is_empty() {
            } else if !self.selected.contains(key) {
                painter.focus_ring(slot, Shape::RECTANGLE)?;
            } else {
                // The focused fill differs from the resting one mostly in hue
                // and cannot tell which of several selected rows the keyboard
                // acts on; one band in the row's text color shows both.
                let width = Length::new(painter.metric(MetricRole::FocusWidth))?;
                painter.stroke_shape(
                    slot,
                    Shape::RECTANGLE,
                    width,
                    painter.color(ColorRole::OnSelection),
                )?;
            }
        }
        if let Some(ListDropMark::Into(index)) = self.mark {
            let slot = self.slot(index)?.intersection(Rect::from_size(size));
            if !slot.is_empty() {
                let width = Length::new(painter.metric(MetricRole::FocusWidth))?;
                painter.stroke_shape(
                    slot,
                    Shape::RECTANGLE,
                    width,
                    painter.color(ColorRole::Primary),
                )?;
            }
        }
        if let Some(ListDropMark::Line { boundary, indent }) = self.mark
            && let Some(line) =
                self.insertion_line(boundary, painter.metric(MetricRole::FocusWidth))
        {
            // An indent moves the start of a line across a single vertical
            // lane, which is where an owner such as a tree nests its items.
            let line = if indent > 0.0 && !self.horizontal && self.axis().lanes() == 1 {
                let [x, y, w, h] = line.values();
                let indent = indent.min(w);
                Rect::new(x + indent, y, w - indent, h)?
            } else {
                line
            };
            // Kept inside the list so the first and last boundaries stay visible.
            let [x, y, w, h] = line.values();
            let line = Rect::new(
                x.clamp(0.0, (size.width() - w).max(0.0)),
                y.clamp(0.0, (size.height() - h).max(0.0)),
                w,
                h,
            )?;
            painter.fill_rect(line, painter.color(ColorRole::Primary));
        }
        if self.overflows() {
            let bar = self.bar()?;
            let active = self.bar_hover || self.drag.is_some();
            bar.paint(painter, active);
        }
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let count = self.axis().count();
        details
            .properties
            .insert("rows".into(), InspectValue::Number(count as f64));
        details.properties.insert(
            "mounted".into(),
            InspectValue::Number(self.mounted.len() as f64),
        );
        details.properties.insert(
            "range_start".into(),
            InspectValue::Number(self.range.0 as f64),
        );
        details.properties.insert(
            "range_end".into(),
            InspectValue::Number(self.range.1 as f64),
        );
        details.properties.insert(
            if self.horizontal {
                "scroll_x"
            } else {
                "scroll_y"
            }
            .into(),
            InspectValue::Number(self.offset.get()),
        );
        details.properties.insert(
            "lanes".into(),
            InspectValue::Number(self.axis().lanes() as f64),
        );
        details.properties.insert(
            "reorderable".into(),
            InspectValue::Bool(self.reorder.is_some() && self.reorder_allowed),
        );
        match self.mark {
            Some(ListDropMark::Line { boundary, .. }) => {
                details.properties.insert(
                    "drop_boundary".into(),
                    InspectValue::Number(boundary as f64),
                );
            }
            Some(ListDropMark::Into(index)) => {
                details
                    .properties
                    .insert("drop_into".into(), InspectValue::Number(index as f64));
            }
            None => {}
        }
        details.validation.interactive = self.focusable();
        // Only part of a long collection is mounted, so the count is reported
        // here rather than left to be counted from the children. The rows are
        // enumerated as items only for a list that opted in, since that asks
        // the source about every row on each inspection.
        // A reorderable list names the action, not the gesture: its items move
        // by drag and, with a selection, by Alt with an arrow.
        let mut semantics = Semantics::new(self.report.unwrap_or(SemanticRole::List))
            .enabled_actions(
                (self.reorder.is_some() && self.reorder_allowed && count > 0)
                    .then_some(SemanticAction::Move),
            );
        if self.report.is_some() {
            semantics = semantics.items(self.reported_items());
        }
        details.semantics = Some(if self.selection.is_some() {
            semantics
                .value(SemanticValue::Choice {
                    selected: self.active_index,
                    count,
                    label: None,
                    group: None,
                })
                .enabled_actions((count > 0).then_some(SemanticAction::Select))
                .enabled_actions(self.overflows().then_some(SemanticAction::Scroll))
        } else {
            semantics
                .value(SemanticValue::Number {
                    value: count as f64,
                    minimum: Some(0.0),
                    maximum: None,
                })
                .enabled_actions(self.overflows().then_some(SemanticAction::Scroll))
        });
        details
    }
}
