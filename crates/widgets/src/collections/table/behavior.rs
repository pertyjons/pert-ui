//! The mounted table: updates, layout, input and painting.

use super::{
    ColumnResize, DraggedColumn, HeaderGesture, HeaderTarget, Table,
    columns::{ColumnWidth, TableColumn},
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
    SemanticValue, Semantics, Size, SortDirection, TextLayout, TextSource, TextStyle,
    UpdateContext, WorkspaceValue,
    shared::{
        axis::Axis,
        caption::{fit_line, report_fits},
        hover::rested,
        keys::{alt_only, plain_or_shift},
        scrollbar,
        support::centered,
        thumb_drag::{ThumbInput, bar_at},
    },
};
use std::collections::BTreeMap;

impl Table {
    /// The widths a workspace entry gives, by the columns' positions now.
    fn restored_widths(
        &self,
        widths: &BTreeMap<String, WorkspaceValue>,
    ) -> Result<Vec<(usize, f32)>, crate::RestoreRejection> {
        use crate::RestoreRejection;
        let shared = self.shared();
        let mut restored = Vec::with_capacity(widths.len());
        for (key, value) in widths {
            let index = shared
                .column_index(key)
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
            restored.push((index, stored as f32));
        }
        Ok(restored)
    }
    /// Gives the columns the widths and order of an accepted workspace entry.
    /// Returns whether the order changed.
    fn apply_restored(&self, widths: Vec<(usize, f32)>, order: &[String]) -> bool {
        let shared = self.shared();
        let mut columns = shared.columns.borrow_mut();
        // A column the entry gives no width was not sized by the user when
        // it was captured, so it returns to the width the application gave
        // it, and capturing again reproduces the entry. A column the entry
        // does give a width counts as user sized, including one an older
        // capture recorded only because the application had fixed it.
        for column in columns.iter_mut() {
            let mut described = shared.described_widths.iter();
            if let Some((_, width)) = described.find(|(key, _)| *key == column.key) {
                column.width = *width;
            }
        }
        let mut user_sized = shared.user_sized.borrow_mut();
        user_sized.clear();
        for (index, width) in widths {
            columns[index].width = ColumnWidth::Fixed(width);
            user_sized.insert(columns[index].key.clone());
        }
        let reordered = columns.iter().map(|column| &column.key).ne(order);
        if reordered {
            let mut previous = std::mem::take(&mut *columns);
            for key in order {
                if let Some(at) = previous.iter().position(|column| column.key == *key) {
                    columns.push(previous.remove(at));
                }
            }
        }
        reordered
    }
    /// Reads the bound titles, which subscribes the table to them.
    fn read_bound_titles(&self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let shared = self.shared();
        let bound: Vec<(String, TextSource)> = shared
            .columns
            .borrow()
            .iter()
            .filter(|column| column.source.is_bound())
            .map(|column| (column.key.clone(), column.source.clone()))
            .collect();
        let mut retitled = false;
        for (key, source) in bound {
            let content = source.read(cx)?;
            let mut columns = shared.columns.borrow_mut();
            if let Some(column) = columns.iter_mut().find(|column| column.key == key) {
                retitled |= column.set_title(content);
            }
        }
        if retitled {
            cx.request_layout();
        }
        Ok(())
    }
    /// Ends what the permissions, as last read, no longer allow.
    fn revoke_gestures(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let revoked = match &self.gesture {
            Some(HeaderGesture::Resize(resize)) if !self.resize_access.mode().is_available() => {
                self.undo_resize(cx, resize)?;
                true
            }
            // A sortable title may still sort after movement is denied.
            Some(HeaderGesture::Title(key, _)) if !self.reorder_access.mode().is_available() => {
                self.column(key).is_none_or(|column| !column.sortable)
            }
            _ => self.dragging.is_some() && !self.reorder_access.mode().is_available(),
        };
        if revoked {
            self.end_gesture();
            self.dragging = None;
            self.drop_x = None;
            self.drag_scroll.reset();
            cx.cancel_input();
        }
        Ok(())
    }
    fn undo_resize(
        &self,
        cx: &mut UpdateContext,
        resize: &ColumnResize,
    ) -> Result<(), RuntimeError> {
        let shared = self.shared();
        let revision = shared.revision.get()?;
        let (width, user_sized) = resize.original;
        let mut changed = false;
        if let Some(index) = shared.column_index(&resize.key) {
            let column = &mut shared.columns.borrow_mut()[index];
            changed = std::mem::replace(&mut column.width, width) != width;
        }
        let mut preferences = shared.user_sized.borrow_mut();
        changed |= if user_sized {
            preferences.insert(resize.key.clone())
        } else {
            preferences.remove(&resize.key)
        };
        if changed {
            // The revision is library-owned; notify dependent cells without
            // invoking application code during update.
            shared.revision.publish_lifecycle(revision.wrapping_add(1));
            cx.request_layout();
        }
        Ok(())
    }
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
    /// Paints a column's title and, on the sorted column, its mark into the
    /// header's `cell`.
    fn paint_title(
        &self,
        painter: &mut Painter,
        column: &TableColumn,
        title: Option<&TextLayout>,
        cell: Rect,
    ) -> Result<(), DrawError> {
        let (start, width, header) = (cell.x(), cell.width(), cell.height());
        if let Some(title) = title {
            let (left, right) = self.title_span(&column.key, width, painter);
            let (left, right) = (start + left, start + right);
            painter.with_clip(Rect::new(left, 0.0, right - left, header)?, |painter| {
                title.paint(
                    painter,
                    Point::new(left, centered(header, title.size().height()))?,
                    painter.color(ColorRole::OnSurface),
                )
            })?;
        }
        let Some(sort) = self.sort.as_ref().filter(|sort| sort.column == column.key) else {
            return Ok(());
        };
        let mark = match sort.direction {
            SortDirection::Ascending => Icon::ChevronUp,
            SortDirection::Descending => Icon::ChevronDown,
        };
        let padding = painter.metric(MetricRole::ControlPaddingX);
        let icon = painter.metric(MetricRole::IconSize);
        painter.icon(
            mark,
            Rect::new(
                start + (width - icon - padding / 2.0).max(0.0),
                centered(header, icon),
                icon.min(width),
                icon.min(header),
            )?,
            painter.color(ColorRole::Primary),
        )?;
        Ok(())
    }
    /// A press on `target` of the header, whose end decides what it does.
    fn press_header(
        &mut self,
        cx: &mut EventContext,
        target: HeaderTarget,
        x: f32,
        position: Point,
    ) -> Result<(), RuntimeError> {
        cx.capture_pointer()?;
        self.state.focus_body(cx)?;
        let shared = self.shared();
        let gesture = match target {
            HeaderTarget::Title(index) => {
                HeaderGesture::Title(shared.columns.borrow()[index].key.clone(), position)
            }
            HeaderTarget::Edge(index) => {
                let column = &shared.columns.borrow()[index];
                HeaderGesture::Resize(ColumnResize {
                    key: column.key.clone(),
                    width: shared.resolved.borrow()[index].1,
                    pressed: x,
                    original: (
                        column.width,
                        shared.user_sized.borrow().contains(&column.key),
                    ),
                })
            }
        };
        self.start_gesture(gesture);
        Ok(())
    }
    /// The release of a header gesture at `point`: a resize ends there, and a
    /// title sorts when it is released over itself.
    fn release_header(
        &mut self,
        cx: &mut EventContext,
        gesture: HeaderGesture,
        point: Point,
    ) -> Result<(), RuntimeError> {
        let key = match gesture {
            HeaderGesture::Resize(resize) => return self.resize(cx, &resize, point.x()),
            HeaderGesture::Title(key, _) => key,
        };
        let shared = self.shared();
        let over_title =
            self.in_header(point) && shared.column_at(point.x()) == shared.column_index(&key);
        if !over_title || !self.column(&key).is_some_and(|column| column.sortable) {
            return Ok(());
        }
        let direction = match &self.sort {
            Some(sort) if sort.column == key => sort.direction.reversed(),
            _ => SortDirection::Ascending,
        };
        self.request_sort(cx, key, direction)
    }
    /// Alt with Up or Down, the keyboard equivalent of pressing the active
    /// cell's title: asks for that direction. A repeat asks nothing again.
    fn sort_key(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
        down: bool,
    ) -> Result<InputOutcome, RuntimeError> {
        if !alt_only(keys.chord_modifiers(event)) {
            return Ok(InputOutcome::Ignored);
        }
        let active = self.shared().active_column.get()?;
        let column = active.and_then(|key| self.column(&key));
        let Some(column) = column.filter(|column| column.sortable) else {
            return Ok(InputOutcome::Ignored);
        };
        if event.transition == KeyTransition::Pressed {
            let direction = if down {
                SortDirection::Descending
            } else {
                SortDirection::Ascending
            };
            self.request_sort(cx, column.key, direction)?;
        }
        Ok(InputOutcome::Handled)
    }
}
impl Component for Table {
    fn workspace_state(&self) -> Result<Option<crate::ViewState>, crate::WorkspaceError> {
        let columns = self.shared().columns.borrow();
        let user_sized = self.shared().user_sized.borrow();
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
                    WorkspaceValue::number(f64::from(width))
                        .map(|value| (column.key().to_owned(), value)),
                ),
                ColumnWidth::Flex(_) => None,
            })
            .collect::<Result<Vec<_>, _>>()?;
        let state = crate::ViewState::new("table")?.with("widths", WorkspaceValue::map(widths)?)?;
        // The order is recorded only once the user moved a column, so a table
        // as the application described it captures as it always did.
        let order: Vec<_> = columns.iter().map(|column| column.key.clone()).collect();
        if order == self.shared().described {
            return Ok(Some(state));
        }
        let positions = order
            .into_iter()
            .enumerate()
            .map(|(index, key)| (key, WorkspaceValue::integer(index as i64)));
        Ok(Some(state.with("order", WorkspaceValue::map(positions)?)?))
    }
    fn restore_workspace_state(
        &mut self,
        state: &crate::ViewState,
    ) -> Result<Invalidation, crate::RestoreRejection> {
        use crate::RestoreRejection;
        state.expect_only(&["widths", "order"])?;
        if self.gesturing() || self.dragging.is_some() {
            return Err(RestoreRejection::Busy);
        }
        // Resolve everything before writing anything: a rejected entry must
        // leave the table exactly as it was, not half resized.
        let widths = state.map("widths")?;
        let order = self.restored_order(state)?;
        let widths = self.restored_widths(widths)?;
        let shared = self.shared();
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
        let reordered = self.apply_restored(widths, &order);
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
                    shared: self.shared().clone(),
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
        *self.shared().editing.editor.borrow_mut() = next.cell_editor;
        // A new edit-end callback receives the ends not yet delivered; none
        // removes the callback and discards them.
        self.on_edit_end = None;
        self.shared().editing.ends.describe(next.on_edit_end);
        // The update this schedules reads the new restrictions and cancels a
        // gesture they deny.
        let update = self.resize_access.reconcile(next.resize_access)
            | self.reorder_access.reconcile(next.reorder_access);
        update.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let shared = self.shared().clone();
        shared.range_enabled.set(self.cell_ranges);
        if self.frozen_columns > 0 || self.cell_ranges {
            // A descendant reveal can scroll from the row itself.
            cx.read_paint(&shared.revision)?;
        }
        let editing = &shared.editing;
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
        if editing
            .broken(&*cx.read_paint(&self.state.0.items)?)
            .is_some()
        {
            editing.request_delivery();
        }
        self.read_bound_titles(cx)?;
        self.resize_access.read(cx)?;
        self.reorder_access.read(cx)?;
        self.revoke_gestures(cx)?;
        // A controller width write changes the columns' extents, which only
        // an arrangement applies to the header and the rows.
        let relayout = cx.read(&shared.relayout)?;
        if relayout != self.relayout {
            self.relayout = relayout;
            cx.request_layout();
        }
        let sort = cx.read_paint(&self.state.sort())?;
        let sorted = sort.as_ref().map(|sort| &sort.column);
        if sorted != self.sort.as_ref().map(|sort| &sort.column) {
            // The sort mark takes its place from the title beside it.
            cx.request_layout();
        }
        self.sort = sort;
        self.rows.set(cx.read_paint(&self.state.0.items)?.len());
        Ok(())
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        match self.header_target(point)? {
            HeaderTarget::Edge(_) => Some(CursorIcon::ResizeHorizontal),
            // Only a title that can be dragged offers to be.
            HeaderTarget::Title(column) => self
                .can_move(&self.shared().columns.borrow()[column])
                .then_some(CursorIcon::Move),
        }
    }
    fn can_reveal(&self) -> bool {
        self.overflows()
    }
    fn reveal(&mut self, cx: &mut EventContext, rect: Rect) -> Result<bool, RuntimeError> {
        let Some((dx, _)) = scrollbar::reveal_deltas(cx, rect) else {
            return Ok(false);
        };
        // With overlapping columns the row resolves the target by column key.
        if self.shared().frozen.get() > 0 {
            return Ok(false);
        }
        self.scroll(cx, self.shared().offset.get() + dx)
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
        let shared = self.shared();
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
                let (title, shown) = fit_line(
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
        let border = painter.metric(MetricRole::BorderWidth);
        let shared = self.shared();
        let columns = shared.columns.borrow();
        let titles = self.titles.borrow();
        let header_hover = self
            .header_hover
            .and_then(|point| self.header_target(point));
        for (index, column) in columns.iter().enumerate() {
            let Some(area) = shared.cell(index, 0.0, header)? else {
                continue;
            };
            let (start, width) = (area.cell.x(), area.cell.width());
            let (pane, visible) = (area.pane, area.visible());
            if visible.is_empty() {
                continue;
            }
            if header_hover == Some(HeaderTarget::Title(index)) {
                painter.fill_rect(visible, painter.color(ColorRole::SurfaceHover));
            }
            if header_hover == Some(HeaderTarget::Edge(index)) {
                let grip = self.grip.get().min(width);
                painter.fill_rect(
                    Rect::new(start + width - grip / 2.0, 0.0, grip, header)?.intersection(pane),
                    painter.color(ColorRole::ResizeHandleHover),
                );
            }
            let title = titles.get(index).and_then(Option::as_ref);
            painter.with_clip(visible, |painter| {
                self.paint_title(painter, column, title, area.cell)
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
        match self.thumb.pointer(cx, event, self.bar()?)? {
            ThumbInput::Unused => {}
            used => {
                if event.kind() == PointerKind::Press(PointerButton::Primary) {
                    // Escape then reaches the gesture by bubbling from the
                    // body, wherever the focus was before.
                    self.state.focus_body(cx)?;
                }
                if let ThumbInput::Scroll((), offset) = used {
                    self.scroll(cx, offset as f32)?;
                }
                return Ok(InputOutcome::Handled);
            }
        }
        if let Some(rested) = rested(cx, event) {
            let hover = rested.filter(|point| self.header_target(*point).is_some());
            self.set_header_hover(cx, hover);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if !event.is_outside()
                    && let Some(target) = self.header_target(point) =>
            {
                self.press_header(cx, target, point.x(), event.position())?;
                return Ok(InputOutcome::Handled);
            }
            // A movable title becomes a drag once the press has moved far
            // enough; the distance is in window pixels, since it describes the
            // hand.
            PointerKind::Move
                if !cx.drag_active()
                    && let Some(HeaderGesture::Title(key, origin)) = &self.gesture
                    && event.position().distance(*origin) >= DRAG_THRESHOLD
                    && let Some(column) = self.column(key)
                    && self.can_move(&column) =>
            {
                self.end_gesture();
                cx.start_drag(
                    DragPayload::new(DraggedColumn(column.key.clone())),
                    DropOperations::MOVE,
                    DragPreview::element(Element::new("column", Label::new(column.content))),
                )?;
                self.dragging = Some(column.key);
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Move => {
                if let Some(HeaderGesture::Resize(resize)) = &self.gesture {
                    self.resize(cx, resize, point.x())?;
                    return Ok(InputOutcome::Handled);
                }
            }
            PointerKind::Scroll(delta)
                if delta.x() != 0.0
                    && self.scroll(cx, self.shared().offset.get() + delta.x())? =>
            {
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) => {
                let Some(gesture) = self.end_gesture() else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.release_pointer();
                self.release_header(cx, gesture, point)?;
                return Ok(InputOutcome::Handled);
            }
            _ => {}
        }
        Ok(InputOutcome::Ignored)
    }
    fn input_reset(&mut self) {
        self.end_gesture();
        self.thumb.drop_held();
        self.drop_x = None;
        self.drag_scroll.reset();
    }
    fn drag_event(
        &mut self,
        cx: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        // Only this table's own column drag concerns it.
        if !self.reorder_access.mode().is_available()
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
        let step = self.shared().autoscroll_at(point.x());
        self.drag_scroll.aim(cx, step)?;
        Ok(DropResponse::Accepted(DropOperation::Move))
    }
    fn drag_finished(&mut self, cx: &mut EventContext, _: DragOutcome) -> Result<(), RuntimeError> {
        self.dragging = None;
        self.end_drop_indication(cx);
        Ok(())
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // The columns move under a still pointer; the line is derived from
        // them at paint, so it follows.
        if let Some(step) = self.drag_scroll.due(cx.drag_active())
            && self.scroll(cx, self.shared().offset.get() + step)?
        {
            self.drag_scroll.repeat(cx, step)?;
        }
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.thumb.leave(cx);
            self.set_header_hover(cx, None);
        }
    }
    fn hit_test_foreground(&self, point: Point) -> bool {
        self.bar().is_ok_and(|bar| bar_at(bar, point).is_some())
    }
    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        if let Some((_, boundary)) = self.drop_boundary() {
            let shared = self.shared();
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
        self.thumb.paint(painter, self.bar()?);
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.state.deliver_edits(cx, self.enter_advance)
    }
    fn visibility_changed(&mut self, visible: bool) {
        // No edit survives hiding; the plain cell returns at the next delivery.
        if !visible {
            self.shared().editing.close_quietly(true);
        }
    }
    fn unmounted(&mut self) {
        // The controller may outlive the table and serve another one, which
        // brings its own options; the callback goes, so a capture of the
        // controller in it cannot keep the controller alive.
        let editing = &self.shared().editing;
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
    // The body is the Tab stop. With one lane it leaves the cross arrows
    // unhandled, and they arrive here to move the active cell.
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
        let escape = control == KeyCode::Escape && event.transition == KeyTransition::Pressed;
        if escape && self.gesturing() {
            // A resized column keeps the width it has; a pressed title neither
            // sorts nor becomes a drag.
            if !self.thumb.end(cx, self.bar()?) {
                self.end_gesture();
                cx.release_pointer();
            }
            return Ok(InputOutcome::Handled);
        }
        if escape && self.cell_ranges && self.shared().range.set_changed(None)? {
            return Ok(InputOutcome::Handled);
        }
        if let Some(down) = Axis::Vertical.arrow(control) {
            return self.sort_key(cx, event, keys, down);
        }
        let Some(right) = Axis::Horizontal.arrow(control) else {
            return Ok(InputOutcome::Ignored);
        };
        if !event.transition.is_down() {
            return Ok(InputOutcome::Ignored);
        }
        // The keyboard equivalent of dragging the active cell's column.
        let modifiers = keys.chord_modifiers(event);
        if alt_only(modifiers) {
            if !self.reorder_access.mode().is_available() {
                return Ok(InputOutcome::Ignored);
            }
            self.move_active_column(cx, right)?;
            return Ok(InputOutcome::Handled);
        }
        // Shift extends a range. Other chords are left to command bindings.
        let extend = modifiers.shift;
        if !plain_or_shift(modifiers) || (extend && !self.cell_ranges) {
            return Ok(InputOutcome::Ignored);
        }
        self.move_column(cx, right, extend)?;
        Ok(InputOutcome::Handled)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        let shared = self.shared();
        let columns = shared.columns.borrow();
        details
            .properties
            .insert("columns".into(), InspectValue::Number(columns.len() as f64));
        report_fits(&self.shortened.borrow(), &mut details);
        details.properties.insert(
            "resize_allowed".into(),
            InspectValue::Bool(self.resize_access.mode().is_available()),
        );
        details.properties.insert(
            "reorder_allowed".into(),
            InspectValue::Bool(self.reorder_access.mode().is_available()),
        );
        details
            .properties
            .insert("scroll_x".into(), InspectValue::from(shared.offset.get()));
        if let Some((_, boundary)) = self.drop_boundary() {
            details.properties.insert(
                "drop_boundary".into(),
                InspectValue::Number(boundary as f64),
            );
        }
        if let Ok(Some(column)) = shared.active_column.get() {
            details
                .properties
                .insert("active_column".into(), InspectValue::Text(column));
        }
        details.properties.insert(
            "column_widths".into(),
            InspectValue::List(
                shared
                    .resolved
                    .borrow()
                    .iter()
                    .map(|(_, width)| InspectValue::from(*width))
                    .collect(),
            ),
        );
        details.properties.insert(
            "frozen_columns".into(),
            InspectValue::Number(shared.frozen.get() as f64),
        );
        // The headers are rows of this one component, so they are items; the
        // selected one is the sorted column. The rows are the body's to describe,
        // and the body, which has no label of its own, takes the table's name.
        // Each title's rectangle is the one painting fills and `column_at`
        // finds it in.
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
                    let actions = [
                        (column.sortable, SemanticAction::Select),
                        (self.can_move(column), SemanticAction::Move),
                        (self.can_resize(column), SemanticAction::Resize),
                    ];
                    let item = actions
                        .into_iter()
                        .filter(|(offered, _)| *offered)
                        .fold(item, |item, (_, action)| item.action(action));
                    match shared.cell(index, 0.0, header) {
                        Ok(Some(area)) => item.local_bounds(area.visible()),
                        _ => item,
                    }
                }))
                .enabled_actions(self.overflows().then_some(SemanticAction::Scroll)),
        );
        details
    }
}
