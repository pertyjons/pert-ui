//! The mounted table: updates, layout, input and painting.

use super::{
    DraggedColumn, HeaderGesture, Table,
    columns::ColumnWidth,
    editing::{self, EditEndReporter},
    ranges,
};
use crate::{
    ArrangeContext, ColorRole, Component, ComponentDetails, Constraints, CursorIcon,
    DRAG_THRESHOLD, DragEvent, DragOutcome, DragPayload, DragPhase, DragPreview, DragRole,
    DrawError, DropOperation, DropOperations, DropResponse, Element, EventContext, Icon,
    InputOutcome, InspectValue, Invalidation, KeyCode, KeyEvent, KeyTransition, KeyboardState,
    Label, LayoutError, MeasureContext, MetricRole, MetricSource, Painter, Point, PointerButton,
    PointerEvent, PointerKind, Rect, RuntimeError, SemanticAction, SemanticItem, SemanticRole,
    SemanticValue, Semantics, Size, SortDirection, TextSource, TextStyle, UpdateContext,
    shared::{manipulation::AUTOSCROLL_INTERVAL, scrollbar},
};

impl Table {
    /// Where the title of column `key` starts and ends inside its header,
    /// `width` wide: after the padding, and before the sort mark if it has one.
    fn title_span(&self, key: &str, width: f32, metrics: &impl MetricSource) -> (f32, f32) {
        let padding = metrics.metric(MetricRole::ControlPaddingX);
        let sorted = self.sort.as_ref().is_some_and(|sort| sort.column == key);
        let right = if sorted {
            (width - metrics.metric(MetricRole::IconSize) - padding / 2.0).max(0.0)
                - metrics.metric(MetricRole::IconGap)
        } else {
            width - padding
        };
        (padding, right.max(padding))
    }
}
impl Component for Table {
    fn workspace_state(&self) -> Result<Option<crate::ViewState>, crate::WorkspaceError> {
        let columns = self.state.0.shared.columns.borrow();
        let user_sized = self.state.0.shared.user_sized.borrow();
        // Only a column the user sized, by dragging or through a restored
        // entry, carries a width. A flexible column is a share of whatever
        // width the table has, so persisting its measured extent would freeze
        // one window size into the document, and a width the application
        // described stays the application's to change in a later version.
        let widths: Vec<_> = columns
            .iter()
            .filter(|column| user_sized.contains(&column.key))
            .filter_map(|column| match column.width {
                ColumnWidth::Fixed(width) => Some(
                    crate::WorkspaceValue::number(f64::from(width))
                        .map(|value| (column.key().to_owned(), value)),
                ),
                ColumnWidth::Flex(_) => None,
            })
            .collect::<Result<Vec<_>, _>>()?;
        let state =
            crate::ViewState::new("table")?.with("widths", crate::WorkspaceValue::map(widths)?)?;
        // The order is recorded only once the user moved a column, so a table
        // as the application described it captures as it always did.
        let order: Vec<_> = columns.iter().map(|column| column.key.clone()).collect();
        if order == self.state.0.shared.described {
            return Ok(Some(state));
        }
        let positions = order
            .into_iter()
            .enumerate()
            .map(|(index, key)| (key, crate::WorkspaceValue::integer(index as i64)));
        Ok(Some(
            state.with("order", crate::WorkspaceValue::map(positions)?)?,
        ))
    }
    fn restore_workspace_state(
        &mut self,
        state: &crate::ViewState,
    ) -> Result<Invalidation, crate::RestoreRejection> {
        use crate::RestoreRejection;
        state.expect_only(&["widths", "order"])?;
        if self.gesture.is_some() || self.dragging.is_some() {
            return Err(RestoreRejection::Busy);
        }
        let widths = state.map("widths")?;
        let shared = &self.state.0.shared;
        let order = self.restored_order(state)?;
        // Resolve everything before writing anything: a rejected entry must
        // leave the table exactly as it was, not half resized.
        let mut resolved = Vec::with_capacity(widths.len());
        for (key, value) in widths {
            let index = shared
                .columns
                .borrow()
                .iter()
                .position(|column| column.key() == key)
                .ok_or_else(|| RestoreRejection::Unresolved(key.clone()))?;
            let stored = value
                .as_number()
                .ok_or_else(|| RestoreRejection::Value("widths".to_owned()))?;
            // Capture never writes a width below the column's minimum, so a
            // smaller one is not this table's data: rejected, never raised.
            // The stored number is checked before narrowing, which could
            // round a width just below the minimum up to it, and one beyond
            // the largest `f32` is out of range too.
            let minimum = f64::from(shared.columns.borrow()[index].minimum);
            if !stored.is_finite() || stored < minimum || stored > f64::from(f32::MAX) {
                return Err(RestoreRejection::OutOfRange(key.clone()));
            }
            let width = stored as f32;
            resolved.push((index, width));
        }
        // This public trait hook can also be called outside Runtime's restore
        // entry point. Reject closed runtimes and forbidden write phases before
        // changing controller state, including when no order change is needed.
        shared
            .revision
            .check_writable()
            .map_err(RestoreRejection::Runtime)?;
        let revision = shared.revision.get().map_err(RestoreRejection::Runtime)?;
        let previous_columns = shared.columns.borrow().clone();
        let previous_user_sized = shared.user_sized.borrow().clone();
        // Keep the old row source alive through both publication writes. Its
        // destructor must not run between publishing rows and their counts.
        let previous_rows = self
            .state
            .0
            .items
            .get()
            .map_err(RestoreRejection::Runtime)?;
        shared
            .revision
            .set(revision.wrapping_add(1))
            .map_err(RestoreRejection::Runtime)?;
        let reordered = {
            let mut columns = shared.columns.borrow_mut();
            // A column the entry gives no width was not sized by the user when
            // it was captured, so it returns to the width the application gave
            // it, and capturing again reproduces the entry. A column the entry
            // does give a width counts as user sized, including one an older
            // capture recorded only because the application had fixed it.
            for column in columns.iter_mut() {
                if let Some((_, width)) = shared
                    .described_widths
                    .iter()
                    .find(|(key, _)| *key == column.key)
                {
                    column.width = *width;
                }
            }
            let mut user_sized = shared.user_sized.borrow_mut();
            user_sized.clear();
            for (index, width) in resolved {
                columns[index].width = ColumnWidth::Fixed(width);
                user_sized.insert(columns[index].key.clone());
            }
            drop(user_sized);
            let current: Vec<_> = columns.iter().map(|column| column.key.clone()).collect();
            let reordered = order != current;
            if reordered {
                let mut previous = std::mem::take(&mut *columns);
                for key in &order {
                    if let Some(at) = previous.iter().position(|column| column.key == *key) {
                        columns.push(previous.remove(at));
                    }
                }
            }
            reordered
        };
        // Row text and filter matchers are required to be side-effect free;
        // publishing ListSource and FilterCounts compares no application values.
        // Preserve the columns if publication is nevertheless rejected. The
        // revision above only invalidates rows; it carries no persisted state.
        if reordered && let Err(error) = self.state.republish() {
            *shared.columns.borrow_mut() = previous_columns;
            *shared.user_sized.borrow_mut() = previous_user_sized;
            return Err(RestoreRejection::Runtime(error));
        }
        // Only now that the restore cannot fail: the resolved columns follow
        // the new order at once, as after a move, so nothing pairs `columns`
        // and `resolved` by index across the reorder, while a rejected restore
        // above keeps the resolved columns and the offset `resolve` clamps.
        shared.resolve(shared.width.get());
        drop(previous_rows);
        Ok(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        // The body stays the first child; the reporter that delivers edit
        // ends follows it.
        let Some(mut body) = self.body.take() else {
            return Vec::new();
        };
        if self.cell_ranges {
            body.ranges = Some(Box::new(ranges::Ranges {
                state: self.state.clone(),
                shown: None,
            }));
        }
        vec![
            Element::new("body", body).structural(),
            Element::new(
                editing::REPORTER_KEY,
                EditEndReporter {
                    shared: self.state.0.shared.clone(),
                },
            )
            .structural(),
        ]
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The controller, row height and body stay. The callbacks follow the
        // description: the body's forward to the cells replaced here, and a
        // removed selection callback discards the body's undelivered changes.
        let on_selection = next.on_selection.borrow_mut().take();
        self.observe_selection.set(on_selection.is_some());
        *self.on_selection.borrow_mut() = on_selection;
        *self.row_press.borrow_mut() = next.row_press.borrow_mut().take();
        *self.activate.borrow_mut() = next.activate.borrow_mut().take();
        self.on_sort = next.on_sort;
        self.enter_advance = next.enter_advance;
        // Edits that begin from now on build their editor with the new
        // callback; an open edit keeps the editor it built. A first
        // description's callback not yet installed is replaced too.
        self.cell_editor = None;
        *self.state.0.shared.editing.editor.borrow_mut() = next.cell_editor;
        // A new edit-end callback receives the ends not yet delivered; none
        // removes the callback and discards them.
        self.on_edit_end = None;
        self.state.0.shared.editing.ends.describe(next.on_edit_end);
        // The update this schedules reads the new restrictions and cancels a
        // gesture they deny.
        let mut update = false;
        if !self.resize_permission.same_as(&next.resize_permission) {
            self.resize_permission = next.resize_permission;
            update = true;
        }
        if !self.reorder_permission.same_as(&next.reorder_permission) {
            self.reorder_permission = next.reorder_permission;
            update = true;
        }
        update.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.state.0.shared.range_enabled.set(self.cell_ranges);
        if self.frozen_columns > 0 || self.cell_ranges {
            // A descendant reveal can scroll from the row itself.
            cx.read_paint(&self.state.0.shared.revision)?;
        }
        let editing = &self.state.0.shared.editing;
        // The mounted description's editing options; a redescription
        // installs its editor callback itself.
        if let Some(editor) = self.cell_editor.take() {
            *editing.editor.borrow_mut() = Some(editor);
        }
        if let Some(ended) = self.on_edit_end.take() {
            editing.ends.describe(Some(ended));
        }
        editing.cell_stops.set(self.cell_stops);
        if editing.notifier.borrow().is_none() {
            *editing.notifier.borrow_mut() = Some(cx.notifier());
        }
        *editing.body.borrow_mut() = cx.children().first().map(|child| child.id().clone());
        // An edit whose row left the rows, or whose editor failed, closes at
        // the next delivery, where the rows can be published again.
        if editing.row_gone(&*cx.read_paint(&self.state.0.items)?)
            && let Some(notifier) = &*editing.notifier.borrow()
        {
            notifier.request();
        }
        // Bound titles are read here, which subscribes the table to them.
        let bound: Vec<(String, TextSource)> = self
            .state
            .0
            .shared
            .columns
            .borrow()
            .iter()
            .filter(|column| column.source.is_bound())
            .map(|column| (column.key.clone(), column.source.clone()))
            .collect();
        let mut retitled = false;
        for (key, source) in bound {
            let content = source.read(cx)?;
            if let Some(column) = self
                .state
                .0
                .shared
                .columns
                .borrow_mut()
                .iter_mut()
                .find(|column| column.key == key)
            {
                retitled |= column.set_title(content);
            }
        }
        if retitled {
            cx.request_layout();
        }
        let resize_allowed = self.resize_permission.read_paint(cx)?;
        let reorder_allowed = self.reorder_permission.read_paint(cx)?;
        if self.resize_allowed
            && !resize_allowed
            && matches!(self.gesture, Some(HeaderGesture::Resize(..)))
        {
            let revision = self.state.0.shared.revision.get()?;
            if let Some((key, width, user_sized)) = self.resize_original.take() {
                let shared = &self.state.0.shared;
                let mut changed = false;
                if let Some(column) = shared
                    .columns
                    .borrow_mut()
                    .iter_mut()
                    .find(|c| c.key == key)
                {
                    changed = column.width != width;
                    column.width = width;
                }
                let mut preferences = shared.user_sized.borrow_mut();
                changed |= if user_sized {
                    preferences.insert(key)
                } else {
                    preferences.remove(&key)
                };
                drop(preferences);
                if changed {
                    // The revision is library-owned; notify dependent cells
                    // without invoking application code during update.
                    shared.revision.publish_lifecycle(revision.wrapping_add(1));
                    cx.request_layout();
                }
            }
            self.gesture = None;
            self.state.0.shared.resizing.set(false);
            cx.cancel_input();
        }
        // A title press may still sort after movement is denied. Only an
        // exclusively movable title loses its armed press; a started drag is
        // always cancelled, including one from a sortable column.
        let movement_only_press = self.reorder_allowed
            && !reorder_allowed
            && match &self.gesture {
                Some(HeaderGesture::Title(key, _)) => self
                    .state
                    .0
                    .shared
                    .columns
                    .borrow()
                    .iter()
                    .find(|column| column.key == *key)
                    .is_none_or(|column| !column.sortable),
                _ => false,
            };
        if self.reorder_allowed
            && !reorder_allowed
            && (self.dragging.is_some() || movement_only_press)
        {
            self.gesture = None;
            self.dragging = None;
            self.drop_x = None;
            self.autoscroll = 0.0;
            cx.cancel_input();
        }
        self.resize_allowed = resize_allowed;
        self.reorder_allowed = reorder_allowed;
        // A controller width write changes the columns' extents, which only
        // an arrangement applies to the header and the rows.
        let relayout = cx.read(&self.state.0.shared.relayout)?;
        if relayout != self.relayout {
            self.relayout = relayout;
            cx.request_layout();
        }
        self.body_id = cx.children().first().map(|child| child.id().clone());
        let sort = cx.read_paint(&self.state.sort())?;
        let column =
            |sort: &Option<crate::TableSort>| sort.as_ref().map(|sort| sort.column.clone());
        if column(&self.sort) != column(&sort) {
            // The sort mark takes its place from the title beside it.
            cx.request_layout();
        }
        self.sort = sort;
        self.rows.set(cx.read_paint(&self.state.0.items)?.len());
        Ok(())
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        (point.y() < self.header.get()).then_some(())?;
        if self.edge_at(point.x(), self.grip.get()).is_some() {
            return Some(CursorIcon::ResizeHorizontal);
        }
        // Only a title that can be dragged offers to be.
        let column = self.column_at(point.x())?;
        (self.reorder_allowed && self.state.0.shared.columns.borrow()[column].movable)
            .then_some(CursorIcon::Move)
    }
    fn can_reveal(&self) -> bool {
        self.state.0.shared.maximum_offset() > 0.0
    }
    fn reveal(&mut self, cx: &mut EventContext, rect: Rect) -> Result<bool, RuntimeError> {
        let (Some(size), Some(rect)) = (cx.size(), cx.to_local_rect(rect)) else {
            return Ok(false);
        };
        // With overlapping columns the row resolves the target by column key.
        if self.state.0.shared.frozen.get() > 0 {
            return Ok(false);
        }
        let dx = scrollbar::reveal_delta(0.0, size.width(), rect.x(), rect.width());
        if dx == 0.0 {
            return Ok(false);
        }
        let shared = &self.state.0.shared;
        let moved = shared.scroll_to(shared.offset.get() + dx)?;
        if moved {
            cx.invalidate(Invalidation::Paint);
        }
        Ok(moved)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let header = cx.metric(MetricRole::ControlHeight);
        self.follow_row_height(self.row.resolve(cx));
        let body = cx.measure(
            0,
            Constraints::new(
                available.width(),
                available.height().map(|height| (height - header).max(0.0)),
            )?,
        )?;
        Ok(Size::new(body.width(), body.height() + header)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        // The body, then the edit-end reporter, which has no extent.
        if cx.len() != 2 {
            return Err(LayoutError::InvalidChild.into());
        }
        self.follow_row_height(self.row.resolve(cx.measurement()));
        cx.place(1, Rect::new(0.0, 0.0, 0.0, 0.0)?)?;
        let header = cx
            .measurement()
            .metric(MetricRole::ControlHeight)
            .min(size.height());
        self.header.set(header);
        self.size.set(size);
        self.bar_extents
            .set(scrollbar::ScrollbarMetrics::read(cx.measurement()));
        let shared = &self.state.0.shared;
        shared.requested.set(self.frozen_columns);
        shared.resolve(size.width());
        self.grip
            .set(cx.measurement().metric(MetricRole::ResizeWidth));
        let resolved = shared.resolved.borrow();
        let mut shortened = Vec::new();
        *self.titles.borrow_mut() = shared
            .columns
            .borrow()
            .iter()
            .enumerate()
            .map(|(index, column)| {
                if column.title.is_empty() {
                    return Ok(None);
                }
                let m = cx.measurement();
                let width = resolved.get(index).map_or(0.0, |(_, width)| *width);
                let (left, right) = self.title_span(&column.key, width, m);
                let (title, shown) = crate::shared::caption::fit_line(
                    m,
                    &column.content,
                    None,
                    None,
                    right - left,
                    TextStyle::Body,
                )?;
                shortened.extend(shown);
                Ok(Some(title))
            })
            .collect::<Result<_, RuntimeError>>()?;
        drop(resolved);
        self.shortened.replace(shortened);
        cx.place(
            0,
            Rect::new(0.0, header, size.width(), size.height() - header)?,
        )
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let header = self.header.get();
        painter.fill_rect(
            Rect::new(0.0, 0.0, size.width(), header)?,
            painter.color(ColorRole::Surface),
        );
        let padding = painter.metric(MetricRole::ControlPaddingX);
        let icon = painter.metric(MetricRole::IconSize);
        let border = painter.metric(MetricRole::BorderWidth);
        let columns = self.state.0.shared.columns.borrow();
        let resolved = self.state.0.shared.resolved.borrow();
        let titles = self.titles.borrow();
        let shared = &self.state.0.shared;
        let header_hover = self
            .header_hover
            .and_then(|point| self.header_target(point));
        for (index, (start, width)) in resolved.iter().copied().enumerate() {
            let start = shared.screen_x(index, start);
            let pane = shared.pane(index, header)?;
            let Some(column) = Rect::new(start, 0.0, width, header)
                .ok()
                .map(|rect| rect.intersection(pane))
                .filter(|rect| !rect.is_empty())
            else {
                continue;
            };
            if header_hover == Some((index, false)) {
                painter.fill_rect(column, painter.color(ColorRole::SurfaceHover));
            }
            if header_hover == Some((index, true)) {
                let grip = self.grip.get().min(width);
                painter.fill_rect(
                    Rect::new(start + width - grip / 2.0, 0.0, grip, header)?.intersection(pane),
                    painter.color(ColorRole::ResizeHandleHover),
                );
            }
            let sorted = self
                .sort
                .as_ref()
                .filter(|sort| sort.column == columns[index].key);
            painter.with_clip(column, |painter| -> Result<(), DrawError> {
                if let Some(Some(title)) = titles.get(index) {
                    let (left, right) = self.title_span(&columns[index].key, width, painter);
                    let (left, right) = (start + left, start + right);
                    painter.with_clip(Rect::new(left, 0.0, right - left, header)?, |painter| {
                        title.paint(
                            painter,
                            crate::Point::new(
                                left,
                                ((header - title.size().height()) / 2.0).max(0.0),
                            )?,
                            painter.color(ColorRole::OnSurface),
                        )
                    })?;
                }
                if let Some(sort) = sorted {
                    painter.icon(
                        match sort.direction {
                            SortDirection::Ascending => Icon::ChevronUp,
                            SortDirection::Descending => Icon::ChevronDown,
                        },
                        Rect::new(
                            start + (width - icon - padding / 2.0).max(0.0),
                            ((header - icon) / 2.0).max(0.0),
                            icon.min(width),
                            icon.min(header),
                        )?,
                        painter.color(ColorRole::Primary),
                    )?;
                }
                Ok(())
            })?;
            // A divider must not cross the frozen boundary.
            painter.fill_line(
                Rect::new(start + width - border, 0.0, border, header)?.intersection(pane),
                painter.color(ColorRole::Divider),
            );
        }
        painter.fill_line(
            Rect::new(
                0.0,
                (header - border).max(0.0),
                size.width(),
                border.min(header),
            )?,
            painter.color(ColorRole::Divider),
        );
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
        // The bar under the pointer shows that it can be dragged. Moving onto a
        // cell that takes the pointer delivers `Leave` here, which clears it.
        if !matches!(self.gesture, Some(HeaderGesture::Scroll(_)))
            && matches!(event.kind(), PointerKind::Move | PointerKind::Leave)
        {
            let over = event.kind() == PointerKind::Move
                && !event.is_outside()
                && cx.pointer_inside()
                && self.hit_test_foreground(point);
            self.set_bar_hover(cx, over);
            let header_hover = if event.kind() == PointerKind::Move
                && !event.is_outside()
                && cx.pointer_inside()
            {
                self.header_target(point).map(|_| point)
            } else {
                None
            };
            self.set_header_hover(cx, header_hover);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if !event.is_outside()
                    && self.overflows()
                    && self.bar().is_ok_and(|bar| bar.track.contains(point)) =>
            {
                let grab = self.bar()?.grab(point);
                cx.capture_pointer()?;
                self.focus_body(cx)?;
                self.gesture = Some(HeaderGesture::Scroll(grab));
                self.drag_bar(cx, point, grab)?;
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Press(PointerButton::Primary)
                if point.y() >= 0.0 && point.y() < self.header.get() && !event.is_outside() =>
            {
                if let Some(column) = self.edge_at(point.x(), self.grip.get()) {
                    let width = self.state.0.shared.resolved.borrow()[column].1;
                    let key = self.state.0.shared.columns.borrow()[column].key.clone();
                    cx.capture_pointer()?;
                    self.focus_body(cx)?;
                    let original = self.state.0.shared.columns.borrow()[column].width;
                    let user_sized = self.state.0.shared.user_sized.borrow().contains(&key);
                    self.resize_original = Some((key.clone(), original, user_sized));
                    self.gesture = Some(HeaderGesture::Resize(key, width, point.x()));
                    self.state.0.shared.resizing.set(true);
                    return Ok(InputOutcome::Handled);
                }
                if let Some(column) = self.column_at(point.x())
                    && (self.state.0.shared.columns.borrow()[column].sortable
                        || self.reorder_allowed
                            && self.state.0.shared.columns.borrow()[column].movable)
                {
                    let key = self.state.0.shared.columns.borrow()[column].key.clone();
                    cx.capture_pointer()?;
                    self.focus_body(cx)?;
                    self.gesture = Some(HeaderGesture::Title(key, event.position()));
                    return Ok(InputOutcome::Handled);
                }
            }
            // A movable title becomes a drag once the press has moved far
            // enough; the distance is in window pixels, since it describes the
            // hand.
            PointerKind::Move
                if !cx.drag_active()
                    && let Some(HeaderGesture::Title(key, origin)) = &self.gesture
                    && event.position().distance(*origin) >= DRAG_THRESHOLD
                    && let Some(column) = self.state.0.shared.column_index(key)
                    && self.reorder_allowed
                    && self.state.0.shared.movable_run(column).is_some() =>
            {
                let column = self.state.0.shared.columns.borrow()[column].clone();
                self.gesture = None;
                cx.start_drag(
                    DragPayload::new(DraggedColumn(column.key.clone())),
                    DropOperations::MOVE,
                    DragPreview::element(Element::new("column", Label::new(column.content))),
                )?;
                self.dragging = Some(column.key);
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Move => match &self.gesture {
                Some(HeaderGesture::Resize(key, width, pressed)) => {
                    if let Some(column) = self.state.0.shared.column_index(key) {
                        self.resize(cx, column, *width + point.x() - *pressed)?;
                    }
                    return Ok(InputOutcome::Handled);
                }
                Some(HeaderGesture::Scroll(grab)) => {
                    self.drag_bar(cx, point, *grab)?;
                    return Ok(InputOutcome::Handled);
                }
                _ => {}
            },
            PointerKind::Scroll(delta)
                if delta.x() != 0.0
                    && self.scroll(cx, self.state.0.shared.offset.get() + delta.x())? =>
            {
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) => {
                self.resize_original = None;
                self.state.0.shared.resizing.set(false);
                match self.gesture.take() {
                    Some(HeaderGesture::Resize(key, width, pressed)) => {
                        if let Some(column) = self.state.0.shared.column_index(&key) {
                            self.resize(cx, column, width + point.x() - pressed)?;
                        }
                        cx.release_pointer();
                        return Ok(InputOutcome::Handled);
                    }
                    Some(HeaderGesture::Scroll(grab)) => {
                        self.drag_bar(cx, point, grab)?;
                        cx.release_pointer();
                        let over = !event.is_outside()
                            && cx.pointer_inside()
                            && self.hit_test_foreground(point);
                        self.set_bar_hover(cx, over);
                        cx.invalidate(Invalidation::Paint);
                        return Ok(InputOutcome::Handled);
                    }
                    Some(HeaderGesture::Title(key, _)) => {
                        cx.release_pointer();
                        let Some(column) = self.state.0.shared.column_index(&key) else {
                            return Ok(InputOutcome::Handled);
                        };
                        if self.state.0.shared.columns.borrow()[column].sortable
                            && point.y() >= 0.0
                            && point.y() < self.header.get()
                            && self.column_at(point.x()) == Some(column)
                        {
                            let key = self.state.0.shared.columns.borrow()[column].key.clone();
                            let direction = match &self.sort {
                                Some(sort) if sort.column == key => sort.direction.reversed(),
                                _ => SortDirection::Ascending,
                            };
                            self.request_sort(cx, key, direction)?;
                        }
                        return Ok(InputOutcome::Handled);
                    }
                    None => {}
                }
            }
            _ => {}
        }
        Ok(InputOutcome::Ignored)
    }
    fn input_reset(&mut self) {
        self.gesture = None;
        self.state.0.shared.resizing.set(false);
        self.resize_original = None;
        self.bar_hover = false;
        self.header_hover = None;
        self.drop_x = None;
        // A pending autoscroll tick finds nothing to do and stops.
        self.autoscroll = 0.0;
    }
    fn drag_event(
        &mut self,
        cx: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        // Only this table's own column drag concerns it.
        if !self.reorder_allowed
            || event.role() != DragRole::Candidate
            || event.source() != &cx.id()
            || event
                .payload()
                .downcast_ref::<DraggedColumn>()
                .is_none_or(|column| self.dragging.as_ref() != Some(&column.0))
        {
            return Ok(DropResponse::Rejected);
        }
        let Some(point) = cx
            .to_local(event.position())
            .filter(|_| event.phase() != DragPhase::Leave)
        else {
            self.end_drop_indication(cx);
            return Ok(DropResponse::Rejected);
        };
        if self.drop_x.replace(point.x()) != Some(point.x()) {
            cx.invalidate(Invalidation::Paint);
        }
        if event.phase() == DragPhase::Drop {
            let boundary = self.drop_boundary();
            self.end_drop_indication(cx);
            // A column that is gone, or no longer movable, is refused rather
            // than reported as moved. A drop beside itself moves nothing and
            // is still a completed drop.
            let Some((column, boundary)) = boundary else {
                return Ok(DropResponse::Rejected);
            };
            self.move_column_to(cx, column, boundary)?;
            return Ok(DropResponse::Accepted(DropOperation::Move));
        }
        let speed = self.state.0.shared.autoscroll_at(point.x());
        if speed != 0.0 && self.autoscroll == 0.0 {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else if speed == 0.0 && self.autoscroll != 0.0 {
            cx.cancel_timer();
        }
        self.autoscroll = speed;
        Ok(DropResponse::Accepted(DropOperation::Move))
    }
    fn drag_finished(&mut self, cx: &mut EventContext, _: DragOutcome) -> Result<(), RuntimeError> {
        self.dragging = None;
        self.end_drop_indication(cx);
        Ok(())
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if self.autoscroll == 0.0 || !cx.drag_active() {
            self.autoscroll = 0.0;
            return Ok(());
        }
        // The columns move under a still pointer; the line is derived from
        // them at paint, so it follows.
        if self.scroll(cx, self.state.0.shared.offset.get() + self.autoscroll)? {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else {
            self.autoscroll = 0.0;
        }
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.set_bar_hover(cx, false);
            self.set_header_hover(cx, None);
        }
    }
    fn hit_test_foreground(&self, point: Point) -> bool {
        self.overflows() && self.bar().is_ok_and(|bar| bar.track.contains(point))
    }
    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        if let Some((_, boundary)) = self.drop_boundary() {
            let shared = &self.state.0.shared;
            let resolved = shared.resolved.borrow();
            let edge = match resolved.get(boundary) {
                Some((start, _)) => Some(*start),
                None => resolved.last().map(|(start, width)| start + width),
            };
            if let Some(edge) = edge {
                let thickness = painter.metric(MetricRole::FocusWidth);
                // Kept inside the table so the first and last boundaries show.
                let edge = if boundary <= shared.frozen.get() && shared.frozen.get() > 0 {
                    edge
                } else {
                    (edge - shared.offset.get()).max(shared.split.get())
                };
                let x = (edge - thickness / 2.0).clamp(0.0, (size.width() - thickness).max(0.0));
                painter.fill_rect(
                    Rect::new(x, 0.0, thickness.min(size.width()), size.height())?,
                    painter.color(ColorRole::Primary),
                );
            }
        }
        if self.overflows() {
            let bar = self.bar()?;
            let active = self.bar_hover || matches!(self.gesture, Some(HeaderGesture::Scroll(_)));
            bar.paint(painter, active);
        }
        Ok(())
    }
    // The body is the Tab stop. With one lane it leaves the cross arrows
    // unhandled, and they arrive here to move the active cell.
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.state.deliver_edits(cx, self.enter_advance)
    }
    fn visibility_changed(&mut self, visible: bool) {
        // No edit survives hiding; the plain cell returns at the next delivery.
        if !visible {
            self.state.0.shared.editing.close_quietly(true);
        }
    }
    fn unmounted(&mut self) {
        // The controller may outlive the table and serve another one, which
        // brings its own options; the callback goes, so a capture of the
        // controller in it cannot keep the controller alive.
        let editing = &self.state.0.shared.editing;
        editing.close_quietly(false);
        editing.ends.clear();
        editing.stale.set(false);
        let editor = editing.editor.borrow_mut().take();
        drop(editor);
        editing.cell_stops.set(true);
        editing.pending.borrow_mut().take();
        editing.active_cells.borrow_mut().clear();
        *editing.notifier.borrow_mut() = None;
        *editing.body.borrow_mut() = None;
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(event);
        if let Some(outcome) = self.edit_key(cx, event, control, keys)? {
            return Ok(outcome);
        }
        // Escape ends a header gesture, which the runtime's own Escape handling
        // does not reach: the pointer capture is this component's while the
        // focus, and so the context Escape cancels, is the body's.
        if control == KeyCode::Escape
            && event.transition == KeyTransition::Pressed
            && let Some(gesture) = self.gesture.take()
        {
            // A resized column keeps the width it has; a pressed title neither
            // sorts nor becomes a drag.
            self.resize_original = None;
            self.state.0.shared.resizing.set(false);
            cx.release_pointer();
            if matches!(gesture, HeaderGesture::Scroll(_)) {
                // The drag's emphasis ends; as on release, the bar stays
                // emphasized only if the stationary pointer is still over it.
                let over = cx
                    .pointer_position()
                    .filter(|_| cx.pointer_inside())
                    .and_then(|point| cx.to_local(point))
                    .is_some_and(|point| self.hit_test_foreground(point));
                self.set_bar_hover(cx, over);
                cx.invalidate(Invalidation::Paint);
            }
            return Ok(InputOutcome::Handled);
        }
        if self.cell_ranges
            && control == KeyCode::Escape
            && event.transition == KeyTransition::Pressed
            && self.state.0.shared.range.set_changed(None)?
        {
            return Ok(InputOutcome::Handled);
        }
        // The keyboard equivalent of pressing the active cell's title: Alt
        // with Up or Down asks for that direction. A repeat asks nothing again.
        let direction = match control {
            KeyCode::ArrowUp => Some(SortDirection::Ascending),
            KeyCode::ArrowDown => Some(SortDirection::Descending),
            _ => None,
        };
        if let Some(direction) = direction {
            if !crate::shared::keys::alt_only(keys.chord_modifiers(event)) {
                return Ok(InputOutcome::Ignored);
            }
            let Some(key) = self.state.0.shared.active_column.get()? else {
                return Ok(InputOutcome::Ignored);
            };
            let sortable = self
                .state
                .0
                .shared
                .column_index(&key)
                .is_some_and(|column| self.state.0.shared.columns.borrow()[column].sortable);
            if !sortable {
                return Ok(InputOutcome::Ignored);
            }
            if event.transition == KeyTransition::Pressed {
                self.request_sort(cx, key, direction)?;
            }
            return Ok(InputOutcome::Handled);
        }
        let right = match control {
            KeyCode::ArrowRight => true,
            KeyCode::ArrowLeft => false,
            _ => return Ok(InputOutcome::Ignored),
        };
        if !matches!(
            event.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return Ok(InputOutcome::Ignored);
        }
        // The keyboard equivalent of dragging the active cell's column.
        if crate::shared::keys::alt_only(keys.chord_modifiers(event)) {
            if !self.reorder_allowed {
                return Ok(InputOutcome::Ignored);
            }
            self.move_active_column(cx, right)?;
            return Ok(InputOutcome::Handled);
        }
        // Other modified chords are left to command bindings.
        let modifiers = keys.chord_modifiers(event);
        let extend = self.cell_ranges
            && modifiers
                == (crate::Modifiers {
                    shift: true,
                    ..Default::default()
                });
        if !extend && modifiers != crate::Modifiers::default() {
            return Ok(InputOutcome::Ignored);
        }
        self.move_column(cx, right, extend)?;
        Ok(InputOutcome::Handled)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let columns = self.state.0.shared.columns.borrow();
        details
            .properties
            .insert("columns".into(), InspectValue::Number(columns.len() as f64));
        crate::shared::caption::report_fits(&self.shortened.borrow(), &mut details);
        details.properties.insert(
            "resize_allowed".into(),
            InspectValue::Bool(self.resize_allowed),
        );
        details.properties.insert(
            "reorder_allowed".into(),
            InspectValue::Bool(self.reorder_allowed),
        );
        details.properties.insert(
            "scroll_x".into(),
            InspectValue::Number(f64::from(self.state.0.shared.offset.get())),
        );
        if let Some((_, boundary)) = self.drop_boundary() {
            details.properties.insert(
                "drop_boundary".into(),
                InspectValue::Number(boundary as f64),
            );
        }
        if let Ok(Some(column)) = self.state.0.shared.active_column.get() {
            details
                .properties
                .insert("active_column".into(), InspectValue::Text(column));
        }
        details.properties.insert(
            "column_widths".into(),
            InspectValue::List(
                self.state
                    .0
                    .shared
                    .resolved
                    .borrow()
                    .iter()
                    .map(|(_, width)| InspectValue::Number(f64::from(*width)))
                    .collect(),
            ),
        );
        // The headers are rows of this one component, so they are items; the
        // selected one is the sorted column. The rows are the body's to describe,
        // and the body, which has no label of its own, takes the table's name.
        // Each title's rectangle is the one painting fills and `column_at`
        // finds it in.
        let resolved = self.state.0.shared.resolved.borrow();
        let shared = &self.state.0.shared;
        details.properties.insert(
            "frozen_columns".into(),
            InspectValue::Number(shared.frozen.get() as f64),
        );
        let header = self.header.get();
        details.semantics = Some(
            Semantics::new(SemanticRole::Table)
                .names_children()
                .value(SemanticValue::Number {
                    value: self.rows.get() as f64,
                    minimum: Some(0.0),
                    maximum: None,
                })
                .items(columns.iter().enumerate().map(|(index, column)| {
                    let item = SemanticItem::new(column.title.as_str()).selected(
                        self.sort
                            .as_ref()
                            .is_some_and(|sort| sort.column == column.key),
                    );
                    let item = if column.sortable {
                        item.action(SemanticAction::Select)
                    } else {
                        item
                    };
                    let item = if self.reorder_allowed && column.movable {
                        item.action(SemanticAction::Move)
                    } else {
                        item
                    };
                    let item = if self.resize_allowed && column.resizable {
                        item.action(SemanticAction::Resize)
                    } else {
                        item
                    };
                    match resolved.get(index).and_then(|(start, width)| {
                        let rect =
                            Rect::new(shared.screen_x(index, *start), 0., *width, header).ok()?;
                        Some(if shared.frozen.get() > 0 {
                            rect.intersection(shared.pane(index, header).ok()?)
                        } else {
                            rect
                        })
                    }) {
                        Some(rect) => item.local_bounds(rect),
                        None => item,
                    }
                }))
                .enabled_actions(self.overflows().then_some(SemanticAction::Scroll)),
        );
        details
    }
}
