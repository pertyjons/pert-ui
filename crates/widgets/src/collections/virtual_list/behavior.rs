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
    KeyboardState, Label, LayoutError, ListDragItems, ListDrop, ListRevealReceipt,
    ListRevealStatus, MeasureContext, MetricRole, Painter, Point, PointerButton, PointerEvent,
    PointerKind, Rect, RevealAlignment, RuntimeError, SemanticAction, SemanticRole, SemanticValue,
    Semantics, Signal, Size, UpdateContext,
    collections::{
        list_selection::Gesture,
        list_source::{ListSource, keyed_row},
    },
    shared::{
        axis::Axis,
        chrome::{active_outline, outline},
        hover::rested,
        keys::{alt_only, plain_or_shift},
        scrollbar,
        thumb_drag::{ThumbInput, bar_at},
    },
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

impl VirtualList {
    /// Ends an armed or active reorder once the callback or the permission,
    /// as last read, is gone: reordering needs both.
    fn revoke_reorder(&mut self, cx: &mut UpdateContext) {
        if self.is_reorderable() {
            return;
        }
        self.mark = None;
        if self.armed.take().is_some() | std::mem::take(&mut self.reordering) {
            self.drag_scroll.reset();
            cx.cancel_input();
        } else if self.range_drag.is_none() {
            // A drag from elsewhere scrolls no list it cannot drop in.
            self.drag_scroll.stop_in_update(cx);
        }
    }

    /// Reads the controller's markers and its request to follow the end or
    /// stop. Returns whether following was requested for this update.
    fn read_controller(&mut self, cx: &mut UpdateContext) -> Result<bool, RuntimeError> {
        let (Some(state), Some(controller)) = (&mut self.scroll_state, &self.controller) else {
            return Ok(false);
        };
        let markers = cx.read_paint(&controller.markers)?;
        self.markers = (!markers.is_empty()).then_some(markers);
        let (serial, enabled) = cx.read(&controller.follow)?;
        if state.seen == Some(serial) {
            return Ok(false);
        }
        state.seen = Some(serial);
        state.awaiting_viewport.set(false);
        state.follow.set(if enabled {
            ListFollow::Following
        } else {
            ListFollow::Off
        });
        if serial != 0 {
            state.origin.set(Some(ChangeOrigin::Application));
            cx.request_layout();
        }
        if enabled {
            self.active_awaited.set(false);
            // A parent layout error can leave placement pending even
            // after the row's mount receipt has completed.
            self.placement.set(None);
            self.end_reveal(ListRevealStatus::Superseded);
        }
        Ok(enabled)
    }

    /// Has the geometry describe `items`, even if building its rows later
    /// fails; whether the rows were built is tracked separately for search.
    fn adopt_source(&mut self, cx: &mut UpdateContext, items: &ListSource, replaced: bool) {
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
        let axis = self.axis.get_mut();
        axis.set_count(items.len());
        // A position may now hold another row, so its measurement is stale.
        if replaced {
            axis.forget();
        }
        if let Some((key, within)) = anchor
            && let Some(index) = items.index_of(&key)
        {
            self.offset.set(axis.line_offset(index) + within);
            cx.request_layout();
        }
        self.snapshot = Some(items.clone());
    }

    /// Reads the selection, and shows an active item that changed. `follows`
    /// says that following the end was requested for the same update.
    fn read_selection(
        &mut self,
        cx: &mut UpdateContext,
        items: &ListSource,
        replaced: bool,
        follows: bool,
    ) -> Result<(), RuntimeError> {
        let Some(selection) = self.selection.clone() else {
            return Ok(());
        };
        let active = cx.read_paint(&selection.active())?;
        self.selected = cx.read_paint(&selection.selected())?;
        self.observe_selection(active.clone());
        // The position is resolved only when the key or the source changed,
        // since a source may answer `index_of` in linear time.
        let changed = active != self.active;
        if !replaced && !changed {
            return Ok(());
        }
        self.active_index = active.as_deref().and_then(|key| items.index_of(key));
        // An active item set from outside, by the application or an owner
        // such as a tree, is shown like one reached by the keyboard. One
        // the source does not have yet is shown when it arrives.
        let shows = changed || self.active_awaited.get();
        // Following the end, requested for the same update, comes first.
        self.active_awaited
            .set(shows && !follows && active.is_some() && self.active_index.is_none());
        if shows && let Some(index) = self.active_index {
            let origin = selection.last_origin();
            let offset = self.axis().reveal(index, self.offset.get(), self.main());
            self.navigate(offset, origin);
            // Even an item that fits by the estimate may move out of
            // view once the lines before it are measured.
            self.settle(Placement::nearest(index, origin));
            cx.request_layout();
        }
        self.active = active;
        Ok(())
    }

    /// Takes a new reveal request, and aims a pending one again when the row
    /// height it was aimed with changed.
    fn read_reveal(
        &mut self,
        cx: &mut UpdateContext,
        items: &ListSource,
    ) -> Result<(), RuntimeError> {
        if let Some(controller) = &self.controller
            && let Some(request) = cx.read(&controller.reveal)?
            && request.serial != self.reveal_seen.seen
        {
            self.reveal_seen.seen = request.serial;
            self.active_awaited.set(false);
            request.claimed.set(true);
            self.end_reveal(ListRevealStatus::Superseded);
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
        Ok(())
    }

    /// Requests the rows in and around the viewport, and those pinned outside
    /// it, when they differ from the ones requested last.
    fn mount_rows(
        &mut self,
        cx: &mut UpdateContext,
        items: &ListSource,
        replaced: bool,
    ) -> Result<(), RuntimeError> {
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
        Ok(())
    }

    /// Completes the receipt of a requested row once it is mounted and stays
    /// wanted; mounting it schedules the next update, which finds it.
    fn finish_reveal(&mut self, cx: &mut UpdateContext, items: &ListSource) {
        let Some(pending) = &self.revealing.0 else {
            return;
        };
        let Some(index) = items.index_of(&pending.key) else {
            self.end_reveal(ListRevealStatus::NotFound);
            return;
        };
        if !self.mounted.iter().any(|(_, key)| *key == pending.key) {
            // A competing navigation displaced the target. Before first
            // layout the window is empty and the request still stands.
            if self.main() > 0. {
                self.end_reveal(ListRevealStatus::Superseded);
            }
            return;
        }
        let mut children = cx.children().iter();
        let Some(child) = children.find(|child| child.key() == pending.key) else {
            return;
        };
        let (child, alignment) = (child.id().clone(), pending.alignment.get());
        self.end_reveal(ListRevealStatus::Mounted(child));
        if let Some(alignment) = alignment
            && (alignment != RevealAlignment::Nearest || self.axis().is_estimated())
        {
            // The initial offset may have used estimates or an empty
            // viewport. Finish placement with the adopted row's size.
            self.placement.set(Some(Placement {
                index,
                alignment,
                origin: ChangeOrigin::Reveal,
            }));
            cx.request_layout();
        }
    }

    /// Ends the pending reveal, if any, with what became of it.
    fn end_reveal(&mut self, status: ListRevealStatus) {
        if let Some(pending) = self.revealing.0.take() {
            pending.receipt.finish(status);
        }
    }

    /// Places every child. Returns the part each row shows in the viewport and
    /// whether the children are the rows last requested, which they are unless
    /// the runtime rejected that request.
    fn place_rows(
        &self,
        cx: &mut ArrangeContext<'_>,
        size: Size,
    ) -> Result<(HashMap<String, Rect>, bool), RuntimeError> {
        let shown = Rect::from_size(size);
        let mut placed = HashMap::with_capacity(cx.len());
        let mut adopted = cx.children_adopted();
        for child in 0..cx.len() {
            let key = cx.measurement().key(child)?;
            let Some(index) = self.mounted_index(key) else {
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
                cx.place_fixed_slot(child, slot, slot, self.direction.into())?;
            }
        }
        Ok((placed, adopted))
    }

    /// A primary press at `point`, which is `position` in the window: arms a
    /// reorder, selects the row and reports the press.
    fn press_row(
        &mut self,
        cx: &mut EventContext,
        position: Point,
        point: Point,
    ) -> Result<InputOutcome, RuntimeError> {
        self.find.end();
        let item = self.item_at(point);
        let key = item
            .filter(|_| self.is_reorderable())
            .and_then(|index| self.key_at(index));
        let modifiers = cx.modifiers();
        // Pressing one of several selected items keeps them all, so they
        // can be dragged together; a plain release narrows it instead.
        let deferred = !modifiers.shift
            && !modifiers.control
            && self.selected.len() > 1
            && key.as_ref().is_some_and(|key| self.selected.contains(key));
        if let Some(key) = key {
            cx.capture_pointer()?;
            self.armed = Some(Armed {
                origin: position,
                key,
                deferred,
            });
        }
        let selected = item.filter(|_| self.selection.is_some());
        if let Some(index) = selected {
            self.select_pressed(cx, index, point, deferred)?;
        }
        let placed = item
            .filter(|_| self.row_press.is_some())
            .and_then(|index| self.mounted_key(index))
            .filter(|key| {
                let placed = self.placed.borrow();
                placed.get(*key).is_some_and(|slot| slot.contains(point))
            })
            .map(str::to_owned);
        if let (Some(press), Some(key)) = (&mut self.row_press, placed) {
            press(cx, &key)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(if selected.is_some() || self.armed.is_some() {
            InputOutcome::Handled
        } else {
            InputOutcome::Ignored
        })
    }

    /// Selects the pressed item, unless that is `deferred` to the release.
    /// With cell ranges a press also starts or extends one.
    fn select_pressed(
        &mut self,
        cx: &mut EventContext,
        index: usize,
        point: Point,
        deferred: bool,
    ) -> Result<(), RuntimeError> {
        cx.request_focus();
        let modifiers = cx.modifiers();
        let mut extending = false;
        if let Some(range) = &self.ranges
            && plain_or_shift(modifiers)
        {
            extending = modifiers.shift;
            if range.select(index, Some(point.x()), extending)? {
                cx.capture_pointer()?;
                self.range_drag = Some(RangeDrag {
                    origin: point,
                    pointer: None,
                });
            }
        }
        let gesture = if extending {
            Gesture::Move {
                extend: false,
                keep: true,
            }
        } else if deferred {
            return Ok(());
        } else {
            Gesture::Press {
                extend: modifiers.shift,
                toggle: modifiers.control,
            }
        };
        self.choose(cx, index, gesture)
    }

    /// Turns the armed press into a drag of its item, or of the selection the
    /// item belongs to.
    fn drag_armed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // The pressed item by key; it may have moved or gone.
        let armed = self.armed.take();
        let Some(index) = armed.and_then(|armed| self.index_of(&armed.key)) else {
            cx.release_pointer();
            return Ok(());
        };
        let keys = self.dragged_keys(index);
        if keys.is_empty() {
            return Ok(());
        }
        let preview = match (keys.len(), self.snapshot.as_ref()) {
            (1, Some(items)) => {
                keyed_row(items, index).map_or_else(DragPreview::none, DragPreview::element)
            }
            (count, _) => DragPreview::element(Element::new(
                "items",
                Label::new(
                    cx.strings()
                        .format(crate::UiMessage::DragItemCount { count }),
                ),
            )),
        };
        cx.start_drag(
            DragPayload::new(ListDragItems::new(keys)),
            self.drag_operations,
            preview,
        )?;
        self.reordering = true;
        Ok(())
    }

    /// A key that went down on a list with a selection.
    fn selection_key(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
        control: KeyCode,
    ) -> Result<InputOutcome, RuntimeError> {
        let pressed = event.transition == KeyTransition::Pressed;
        let modifiers = keys.chord_modifiers(event);
        // The keyboard equivalent of dragging the active item one place.
        // Without permission it moves the active item instead.
        let reorders = self
            .direction
            .arrow(control)
            .filter(|_| self.reorder.is_some() && alt_only(modifiers));
        if let Some(forward) = reorders.filter(|_| self.is_reorderable()) {
            self.move_by_key(cx, forward)?;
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
            (KeyCode::Enter, Some(_)) if pressed && modifiers == crate::Modifiers::default() => {
                if let (Some(activate), Some(key)) = (&mut self.activate, &self.active) {
                    activate(cx, key)?;
                    return Ok(InputOutcome::Handled);
                }
                return Ok(InputOutcome::Ignored);
            }
            _ => {}
        }
        // Shift extends and Control keeps. Other chords are left to command
        // bindings.
        if modifiers.super_key || (modifiers.alt && reorders.is_none()) {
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
        Ok(InputOutcome::Handled)
    }

    /// An unmodified key that went down on a list without a selection, which
    /// scrolls it.
    fn scroll_key(
        &mut self,
        cx: &mut EventContext,
        control: KeyCode,
    ) -> Result<InputOutcome, RuntimeError> {
        let old = self.offset.get();
        let page = f64::from(self.main() * scrollbar::PAGE_STEP_FRACTION);
        let step = f64::from(self.axis().item_extent());
        let next = match (control, self.direction.arrow(control)) {
            (_, Some(true)) => old + step,
            (_, Some(false)) => old - step,
            (KeyCode::PageDown, _) => old + page,
            (KeyCode::PageUp, _) => old - page,
            (KeyCode::Home, _) => 0.0,
            (KeyCode::End, _) => self.axis().extent(),
            _ => return Ok(InputOutcome::Ignored),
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
}

impl Component for VirtualList {
    fn collection_extent(&self) -> Option<crate::CollectionExtent> {
        Some(self.extent_for_validation())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.apply_gate();
        match self.notices.get_mut().take() {
            Some(Notice::Selection(change)) => {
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
            None => {}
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
        // The update cancels an armed or active reorder that is no longer
        // allowed, and the highlight of rows that no longer answer a press.
        update |= self.row_press.is_some() != next.row_press.is_some()
            || self.reorder.is_some() != next.reorder.is_some();
        self.row_press = next.row_press;
        self.on_text = next.on_text;
        self.find.offered = next.find.offered;
        if !self.find.offered {
            self.find.end();
        }
        self.reorder = next.reorder;
        self.placer = next.placer;
        self.drag_operations = next.drag_operations;
        update |= self.reorder_access.reconcile(next.reorder_access);
        update.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.apply_gate();
        self.notices.get_mut().connect(|| cx.notifier());
        self.reorder_access.read(cx)?;
        self.revoke_reorder(cx);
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
                self.drag_scroll.reset();
                cx.cancel_input();
            }
        }
        self.rows_current = false;
        if replaced {
            // A position, and a key's slot, may now belong to another row:
            // no row keeps a rectangle placed for an earlier source.
            self.placed.get_mut().clear();
            self.placement.set(None);
            self.search.take();
            self.replacement_pending.set(true);
        }
        let follows = self.read_controller(cx)?;
        self.adopt_source(cx, &items, replaced);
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
        self.read_selection(cx, &items, replaced, follows)?;
        // A source that still has the active row is the same rows, updated.
        if !self.focused || (replaced && self.active_index.is_none()) {
            self.find.end();
        }
        self.read_reveal(cx, &items)?;
        // Resolve navigation against the prior viewport before following.
        // Compute the range here because navigation can invalidate the window
        // that prompted this update.
        if self.following() {
            let end = self.axis().maximum_offset(self.main());
            if self.offset.replace(end) != end || replaced {
                cx.request_layout();
            }
        }
        self.mount_rows(cx, &items, replaced)?;
        self.finish_reveal(cx, &items);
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
        let along = self.direction.bound(available).unwrap_or(extent);
        let across = self.direction.other().bound(available).unwrap_or(0.0);
        Ok(self.direction.size(along, across)?)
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
        let (mut placed, adopted) = self.place_rows(cx, size)?;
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
        let wanted = if self.axis().is_estimated() {
            self.note_search()
        } else {
            self.wanted()
        };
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
        if let Some(drag) = &mut self.range_drag
            && matches!(
                event.kind(),
                PointerKind::Move | PointerKind::Release(PointerButton::Primary)
            )
        {
            let moved =
                drag.pointer.is_some() || point.distance(drag.origin) >= crate::DRAG_THRESHOLD;
            drag.pointer = moved.then_some(point);
            if event.kind() != PointerKind::Move {
                self.end_range_drag(cx);
                if moved {
                    self.extend_range(point)?;
                }
            } else if moved {
                self.drag_range(cx, point)?;
            }
            return Ok(InputOutcome::Handled);
        }
        match self.thumb.pointer(cx, event, self.bar()?)? {
            ThumbInput::Unused => {}
            ThumbInput::Held => return Ok(InputOutcome::Handled),
            ThumbInput::Scroll((), offset) => {
                self.scroll(cx, offset, ChangeOrigin::User)?;
                return Ok(InputOutcome::Handled);
            }
        }
        if let Some(rested) = rested(cx, event) {
            let row = rested
                .filter(|_| !self.thumb.is_active(()))
                .filter(|point| self.item_at(*point).is_some());
            self.set_row_hover(cx, row);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if cx.pointer_inside() && !event.is_outside() =>
            {
                return self.press_row(cx, event.position(), point);
            }
            PointerKind::Move if let Some(armed) = &self.armed => {
                if event.position().distance(armed.origin) >= crate::DRAG_THRESHOLD {
                    self.drag_armed(cx)?;
                }
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) => {
                let Some(armed) = self.armed.take() else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.release_pointer();
                if armed.deferred
                    && let Some(index) = self.index_of(&armed.key)
                {
                    let gesture = Gesture::Press {
                        extend: false,
                        toggle: false,
                    };
                    self.choose(cx, index, gesture)?;
                }
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Scroll(delta) => {
                // A wheel with one axis still scrolls a horizontal list.
                let amount = if self.direction == Axis::Horizontal && delta.x() != 0.0 {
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
            None => self.find_typed(cx, text),
        }
    }

    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if !event.transition.is_down() {
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.range_drag.is_some() {
            self.end_range_drag(cx);
            // The owner handles Escape after any header or scrollbar gesture.
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.thumb.end(cx, self.bar()?) {
            return Ok(InputOutcome::Handled);
        }
        if self.selection.is_some() {
            if control == KeyCode::Space
                && self.on_text.is_none()
                && self.find.is_running(cx.now())
                && plain_or_shift(keys.chord_modifiers(event))
            {
                // A handled key delivers no text, and one left to the
                // application's commands might.
                if event.transition == KeyTransition::Pressed {
                    self.find_typed(cx, " ")?;
                }
                return Ok(InputOutcome::Handled);
            }
            let outcome = self.selection_key(cx, event, keys, control)?;
            if outcome == InputOutcome::Handled {
                self.find.end();
            }
            return Ok(outcome);
        }
        // Modified scrolling chords are left to command bindings.
        if cx.modifiers() != crate::Modifiers::default() {
            return Ok(InputOutcome::Ignored);
        }
        self.scroll_key(cx, control)
    }

    fn reveal(&mut self, cx: &mut EventContext, rect: Rect) -> Result<bool, RuntimeError> {
        let Some((dx, dy)) = scrollbar::reveal_deltas(cx, rect) else {
            return Ok(false);
        };
        let (delta, _) = self.direction.order(dx, dy);
        self.scroll(
            cx,
            self.offset.get() + f64::from(delta),
            ChangeOrigin::Reveal,
        )
    }

    fn hit_test_foreground(&self, point: Point) -> bool {
        self.bar().is_ok_and(|bar| bar_at(bar, point).is_some())
    }

    fn input_reset(&mut self) {
        self.range_drag = None;
        self.thumb.drop_held();
        self.armed = None;
        // Hiding ends a drop indication without a `Leave`.
        self.mark = None;
        self.drag_scroll.reset();
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.thumb.leave(cx);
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
        if !self.is_reorderable() || event.phase() == DragPhase::Leave {
            self.end_drop_indication(cx);
            return Ok(DropResponse::Rejected);
        }
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(DropResponse::Rejected);
        };
        // A list above the target scrolls at its edges and marks nothing.
        let candidate = event.role() == DragRole::Candidate;
        let placement = if candidate {
            self.placement_at(items.keys(), point)
        } else {
            None
        };
        if event.phase() == DragPhase::Drop {
            self.end_drop_indication(cx);
            let Some(placement) = placement else {
                return Ok(DropResponse::Forbidden);
            };
            let drop = ListDrop {
                items: items.keys(),
                position: placement.position,
                operation: event.preferred(),
                internal: *event.source() == cx.id(),
            };
            return Ok(if self.drop_items(cx, &drop)? {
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
        self.drag_scroll.aim(cx, (self.autoscroll_at(point), 0.0))?;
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
        let range_end = self.range_drag.as_ref().and_then(|drag| drag.pointer);
        let dragging = range_end.is_some() || cx.drag_active();
        let Some(step) = self.drag_scroll.due(dragging) else {
            return Ok(());
        };
        let (along, across) = step;
        let across = match &self.ranges {
            Some(range) if across != 0.0 => range.scroll_across(across)?,
            _ => false,
        };
        // The rows move under a still pointer, so the runtime resolves the drag
        // again after this layout and the insertion line follows.
        let offset = self.offset.get() + f64::from(along);
        let along = self.scroll(cx, offset, ChangeOrigin::User)?;
        if across || along {
            self.drag_scroll.repeat(cx, step)?;
        }
        match range_end {
            Some(point) => self.extend_range(point),
            None => Ok(()),
        }
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let hovered_point = self.hovered_point.filter(|_| self.rows_answer());
        if self.ranges.is_none()
            && self.selected.is_empty()
            && hovered_point.is_none()
            && self.markers.is_none()
        {
            return Ok(());
        }
        let bounds = Rect::from_size(painter.size());
        let hovered_index = hovered_point.and_then(|point| self.item_at(point));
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
                let (start, extent) = self.direction.span(slot);
                let (edge, lane) = self.direction.other().span(slot);
                let stripe = self
                    .direction
                    .rect((start, edge), (extent, thickness.min(lane)))?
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
        let visible = |index: usize| -> Result<Rect, DrawError> {
            Ok(self.slot(index)?.intersection(Rect::from_size(size)))
        };
        // While a drop is indicated, it takes precedence over focus.
        if self.focused
            && self.outline
            && self.mark.is_none()
            && let Some(index) = self.active_index
            && let Some(key) = self.mounted_key(index)
        {
            active_outline(painter, visible(index)?, self.selected.contains(key))?;
        }
        if let Some(ListDropMark::Into(index)) = self.mark {
            outline(painter, visible(index)?, ColorRole::Primary)?;
        }
        if let Some(ListDropMark::Line { boundary, indent }) = self.mark
            && let Some(line) =
                self.insertion_line(boundary, painter.metric(MetricRole::FocusWidth))
        {
            // An indent moves the start of a line across a single vertical
            // lane, which is where an owner such as a tree nests its items.
            let line =
                if indent > 0.0 && self.direction == Axis::Vertical && self.axis().lanes() == 1 {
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
        self.thumb.paint(painter, self.bar()?);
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
            self.direction.order("scroll_x", "scroll_y").0.into(),
            InspectValue::Number(self.offset.get()),
        );
        details.properties.insert(
            "lanes".into(),
            InspectValue::Number(self.axis().lanes() as f64),
        );
        details.properties.insert(
            "reorderable".into(),
            InspectValue::Bool(self.is_reorderable()),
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
            .enabled_actions((self.is_reorderable() && count > 0).then_some(SemanticAction::Move));
        if self.report.is_some() {
            semantics = semantics.items(self.reported_items());
        }
        semantics = if self.selection.is_some() {
            semantics
                .value(SemanticValue::Choice {
                    selected: self.active_index,
                    count,
                    label: None,
                    group: None,
                })
                .enabled_actions((count > 0).then_some(SemanticAction::Select))
        } else {
            semantics.value(SemanticValue::Number {
                value: count as f64,
                minimum: Some(0.0),
                maximum: None,
            })
        };
        details.semantics =
            Some(semantics.enabled_actions(self.overflows().then_some(SemanticAction::Scroll)));
        details
    }
}
