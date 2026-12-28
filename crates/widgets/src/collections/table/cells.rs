//! Mounted cells and rows.

use super::columns_state::Shared;
use crate::shared::{chrome::active_outline, keys::plain_or_shift, support::centered};
use crate::{
    ArrangeContext, Component, ComponentDetails, Constraints, DrawError, Element, EventContext,
    InputOutcome, Invalidation, KeyCode, KeyEvent, KeyTransition, KeyboardState, MeasureContext,
    MetricRole, Painter, PointerButton, PointerEvent, PointerKind, Rect, RuntimeError,
    SemanticRole, Semantics, Size, UpdateContext, shared::scrollbar,
};
use std::rc::Rc;

/// The key of the wrapper around application content keyed like the
/// editor's host.
pub(super) const CONTENT_KEY: &str = "content";

/// A cell's application content keyed like the editor's host, under a key
/// of the table's own, so the content's key stays free.
pub(super) struct CellContent(pub(super) Option<Element>);
impl Component for CellContent {
    fn take_children(&mut self) -> Vec<Element> {
        self.0.take().into_iter().collect()
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        place_content(cx, size)
    }
    fn inspect(&self) -> ComponentDetails {
        // The innermost table component around the content gives the row's
        // fixed height, so development validation names the content once.
        fixed_height()
    }
}

/// Gives what a component around a cell's content holds, if anything, all of
/// `size`.
pub(super) fn place_content(cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    if cx.is_empty() {
        return Ok(());
    }
    cx.refresh_forwarded(0)?;
    cx.place(0, Rect::from_size(size))
}

/// Inspection details with only [`ValidationHints::fixed_height`](crate::ValidationHints::fixed_height):
/// a cell's content must fit the row's height.
pub(crate) fn fixed_height() -> ComponentDetails {
    let mut details = ComponentDetails::default();
    details.validation.fixed_height = true;
    details
}

/// One cell: the application's content inset by ControlPaddingX and clipped to
/// its column, centered vertically in the row.
pub(super) struct TableCell {
    pub(crate) content: Option<Element>,
    /// Whether the content is wrapped by the table, in the editor's host or
    /// in [`CellContent`], which then reports the row's fixed height in this
    /// cell's place.
    pub(crate) wrapped: bool,
    /// The column's key, whose current title names the cell.
    pub(crate) column: String,
    pub(crate) shared: Rc<Shared>,
}
impl Component for TableCell {
    fn take_children(&mut self) -> Vec<Element> {
        self.content.take().into_iter().collect()
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // An edit beginning or ending changes the cell's child; the update
        // this schedules makes development validation read the hint again.
        (std::mem::replace(&mut self.wrapped, next.wrapped) != next.wrapped)
            .then_some(Invalidation::Paint)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let padding = 2.0 * cx.metric(MetricRole::ControlPaddingX);
        // An empty cell is its padding alone.
        if cx.is_empty() {
            return Ok(Size::new(padding, 0.0)?);
        }
        let content = cx.measure(
            0,
            Constraints::new(
                available.width().map(|width| (width - padding).max(0.0)),
                available.height(),
            )?,
        )?;
        Ok(Size::new(content.width() + padding, content.height())?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if cx.is_empty() {
            return Ok(());
        }
        let padding = cx
            .measurement()
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let width = size.width() - 2.0 * padding;
        let content = cx.measure(0, Constraints::new(Some(width), Some(size.height()))?)?;
        let height = content.height().min(size.height());
        cx.place(
            0,
            Rect::new(padding, centered(size.height(), height), width, height)?,
        )
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        // With the body as the one Tab stop, Escape that resting content F2
        // entered leaves unhandled returns to the body.
        let editing = &self.shared.editing;
        if !editing.cell_stops.get()
            && keys.control_key(event) == KeyCode::Escape
            && event.transition == KeyTransition::Pressed
            && keys.chord_modifiers(event) == crate::Modifiers::default()
            && let Some(body) = &*editing.body.borrow()
        {
            cx.request_focus_for(body)?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        // A cell is named by its column, as a reader names it; what it holds is
        // its content's to describe. The title is looked up, so a bound title
        // renames mounted cells too.
        let columns = self.shared.columns.borrow();
        let title = columns
            .iter()
            .find(|column| column.key == self.column)
            .map_or("", |column| column.title.as_str());
        let mut details = ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Cell).name(title)),
            ..ComponentDetails::default()
        };
        details.validation.fixed_height = !self.wrapped;
        details
    }
}

/// One row: its cells placed at the table's resolved columns.
pub(super) struct TableRow {
    pub(crate) cells: Vec<Element>,
    pub(crate) key: String,
    pub(crate) shared: Rc<Shared>,
    /// The active cell's column index while this is the active row.
    pub(crate) active: Option<usize>,
    /// Whether this row is selected, which decides how its active cell is marked.
    pub(crate) selected: bool,
    /// Primary presses on this row's cells, for a double-click that begins
    /// an edit, and the column of the last one.
    pub(crate) clicks: crate::ClickCounter,
    pub(crate) clicked: Option<String>,
}
impl Component for TableRow {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.cells)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // A column change leaves the row's own allocation alone, so this read is
        // what makes the row arrange its cells again.
        cx.read(&self.shared.revision)?;
        let row = cx.read_paint(&self.shared.selection.active())?;
        let column = cx.read_paint(&self.shared.active_column)?;
        let is_active = row.as_deref() == Some(self.key.as_str());
        self.selected = cx
            .read_paint(&self.shared.selection.selected())?
            .contains(&self.key);
        self.active = is_active
            .then_some(column)
            .flatten()
            .and_then(|key| self.shared.column_index(&key));
        if is_active {
            // F2 moves focus into the active cell's resting content.
            *self.shared.editing.active_cells.borrow_mut() = cx
                .children()
                .iter()
                .map(|child| (child.key().to_owned(), child.id().clone()))
                .collect();
        }
        Ok(())
    }
    fn measure(
        &self,
        _: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            available.width().unwrap_or(0.0),
            available.height().unwrap_or(0.0),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        for child in 0..cx.len() {
            // By key rather than position: the cells are in the order the row
            // was built in, which a column move changes before the row is
            // built again.
            let column = self.shared.column_index(cx.measurement().key(child)?);
            let area = match column {
                Some(column) => self.shared.cell(column, 0.0, size.height())?,
                None => None,
            };
            match area {
                Some(area) => cx.place_clipped(child, area.cell, area.visible())?,
                None => {
                    let nothing = Rect::new(0.0, 0.0, 0.0, size.height())?;
                    cx.place_clipped(child, nothing, nothing)?;
                }
            }
        }
        Ok(())
    }
    fn reveal_through(
        &mut self,
        cx: &mut EventContext,
        key: &str,
        rect: Rect,
    ) -> Result<bool, RuntimeError> {
        let shared = &self.shared;
        let split = shared.split.get();
        if split == 0.
            || shared
                .column_index(key)
                .is_none_or(|i| i < shared.frozen.get())
        {
            return Ok(false);
        }
        let Some(rect) = cx.to_local_rect(rect) else {
            return Ok(false);
        };
        let dx = scrollbar::reveal_delta(split, shared.width.get() - split, rect.x(), rect.width());
        let moved = shared.scroll_to(shared.offset.get() + dx)?;
        if moved {
            cx.invalidate(Invalidation::Layout);
        }
        Ok(moved)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        // A press names the cell's column and is then left unhandled, so the list
        // still makes this row active and selects it. The second press of an
        // unmodified double-click on one cell also asks the table to edit it.
        if event.kind() == PointerKind::Press(PointerButton::Primary)
            && let Some(point) = cx.to_local(event.position())
        {
            let column = self.shared.column_at(point.x());
            if let Some(column) = column {
                let key = self.shared.columns.borrow()[column].key.clone();
                // Range gestures need the previous column until the body
                // resolves both coordinates, including on Shift-click.
                if !self.shared.range_enabled.get() || !plain_or_shift(cx.modifiers()) {
                    self.shared.active_column.set(Some(key.clone()))?;
                }
                let unmodified = cx.modifiers() == crate::Modifiers::default();
                if !unmodified || self.clicked.as_deref() != Some(key.as_str()) {
                    self.clicks.reset();
                }
                let count = self.clicks.press_event(cx, event);
                self.clicked = unmodified.then_some(key.clone());
                if unmodified && count == Some(2) {
                    self.shared.editing.request(
                        self.key.clone(),
                        key,
                        crate::EditorStart::CaretAtEnd,
                    );
                }
            }
        }
        Ok(InputOutcome::Ignored)
    }
    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let height = painter.size().height();
        let area = match self.active {
            Some(column) => self.shared.cell(column, 0.0, height)?,
            None => None,
        };
        match area {
            Some(area) => active_outline(painter, area.visible(), self.selected),
            None => Ok(()),
        }
    }
}
