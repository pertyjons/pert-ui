//! Rectangles in display order, independent of row commands.
use super::controller::TableController;
use crate::collections::virtual_list::RangeInteraction;
use crate::{ColorRole, DrawError, Painter, ReadSignal, Rect, RuntimeError, UpdateContext};

/// One corner of a [`TableCellRange`] in the displayed order at selection time.
/// Use the keys for identity. Indices are zero-based and include frozen columns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableCellPosition {
    /// Stable row key from the table source.
    pub row: String,
    /// Stable column key.
    pub column: String,
    /// Position among rows that passed the filter.
    pub row_index: usize,
    /// Position after any column moves.
    pub column_index: usize,
}

/// Inclusive rectangle created with [cell range selection](crate::Table::cell_ranges).
/// The end can be above or to the left of the anchor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableCellRange {
    /// Fixed corner while extending the selection.
    pub anchor: TableCellPosition,
    /// Corner most recently reached by the gesture.
    pub end: TableCellPosition,
}

impl TableController {
    /// Observes the most recent rectangle in a table using [`Table::cell_ranges`](crate::Table::cell_ranges).
    /// Initially absent. Navigation publishes the two corners, including for a
    /// single cell, without enumerating the selected cells. Publishing rows
    /// again (including filtering, reordering and editor changes) clears it.
    /// The controller retains it across unmount. Programmatic active-row and
    /// active-column changes do not create ranges. The next extension starts
    /// from that active cell if it differs from the previous end.
    #[must_use]
    pub fn cell_range(&self) -> ReadSignal<Option<TableCellRange>> {
        self.0.shared.range.read_only()
    }

    // Horizontal movement stays on the same row. Avoid searching a large
    // source again on each key repeat. Republishing invalidates this cache.
    pub(super) fn range_row(&self, key: &str) -> Result<Option<usize>, RuntimeError> {
        if let Some(range) = self.0.shared.range.get()?
            && range.end.row == key
        {
            return Ok(Some(range.end.row_index));
        }
        Ok(self.0.items.get()?.index_of(key))
    }

    pub(super) fn select_cell(
        &self,
        row_index: usize,
        column_index: usize,
        extend: bool,
    ) -> Result<(), RuntimeError> {
        let shared = &self.0.shared;
        let items = self.0.items.get()?;
        let Some(row) = items.key(row_index) else {
            return Ok(());
        };
        let column = shared.columns.borrow()[column_index].key.clone();
        let end = TableCellPosition {
            row,
            column,
            row_index,
            column_index,
        };
        let anchor = if extend {
            let active = shared.selection.active().get()?;
            let current = shared.active_column.get()?;
            if let Some(old) = shared.range.get()?
                && Some(&old.end.row) == active.as_ref()
                && Some(&old.end.column) == current.as_ref()
            {
                old.anchor
            } else if let Some(row) = active
                && let Some(row_index) = items.index_of(&row)
            {
                let column = current.unwrap_or_else(|| end.column.clone());
                let column_index = shared.column_index(&column).unwrap_or(column_index);
                TableCellPosition {
                    row,
                    column,
                    row_index,
                    column_index,
                }
            } else {
                end.clone()
            }
        } else {
            end.clone()
        };
        shared.active_column.set_changed(Some(end.column.clone()))?;
        shared
            .range
            .set_changed(Some(TableCellRange { anchor, end }))?;
        Ok(())
    }
}

pub(super) struct Ranges {
    pub(super) state: TableController,
    pub(super) shown: Option<TableCellRange>,
}
impl RangeInteraction for Ranges {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = cx.read_paint(&self.state.cell_range())?;
        cx.read_paint(&self.state.0.shared.revision)?;
        Ok(())
    }
    fn select(&self, index: usize, x: Option<f32>, extend: bool) -> Result<bool, RuntimeError> {
        let shared = &self.state.0.shared;
        let column = if let Some(x) = x {
            match shared.column_at(x) {
                Some(column) => column,
                // The pointer can pass the content edge, even after clamping
                // to the viewport when adding the scroll offset rounds up.
                None if extend && shared.content_x(x) >= shared.total.get() => {
                    shared.columns.borrow().len() - 1
                }
                None => return Ok(false),
            }
        } else if let Some(key) = shared.active_column.get()? {
            let Some(column) = shared.column_index(&key) else {
                return Ok(false);
            };
            column
        } else if extend {
            0
        } else {
            shared.range.set_changed(None)?;
            return Ok(false);
        };
        self.state.select_cell(index, column, extend)?;
        Ok(true)
    }
    fn across_step(&self, x: f32) -> f32 {
        self.state.0.shared.autoscroll_at(x)
    }
    fn scroll_across(&self, delta: f32) -> Result<bool, RuntimeError> {
        let shared = &self.state.0.shared;
        shared.scroll_to(shared.offset.get() + delta)
    }
    fn paint(&self, painter: &mut Painter, index: usize, slot: Rect) -> Result<(), DrawError> {
        let Some(TableCellRange { anchor, end }) = &self.shown else {
            return Ok(());
        };
        if index < anchor.row_index.min(end.row_index)
            || index > anchor.row_index.max(end.row_index)
        {
            return Ok(());
        }
        let shared = &self.state.0.shared;
        let resolved = shared.resolved.borrow();
        let first = anchor.column_index.min(end.column_index);
        let last = anchor.column_index.max(end.column_index);
        let tint = painter.color(ColorRole::Primary).scale_alpha(0.22)?;
        for column in first..=last {
            let Some(&(start, width)) = resolved.get(column) else {
                continue;
            };
            let rect = Rect::new(
                shared.screen_x(column, start),
                slot.y(),
                width,
                slot.height(),
            )?
            .intersection(shared.pane(column, painter.size().height())?);
            if !rect.is_empty() {
                painter.fill_rect(rect, tint);
            }
        }
        Ok(())
    }
}
