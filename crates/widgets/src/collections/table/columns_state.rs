//! Column order, widths and the horizontal scroll position.

use super::{
    columns::{ColumnWidth, TableColumn},
    editing::Editing,
    ranges::TableCellRange,
};
use crate::{ListSelection, Rect, RuntimeError, Signal};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
};

/// What the header, the rows and the state share: the columns and where the last
/// arrangement put them. It holds no reference back to the state.
pub(crate) struct Shared {
    pub(crate) columns: RefCell<Vec<TableColumn>>,
    /// `(x, width)` per column from the table's last arrangement.
    pub(crate) resolved: RefCell<Vec<(f32, f32)>>,
    // The mounted table requests a prefix. A narrow viewport can temporarily
    // release trailing positions so scrolling always has room.
    pub(crate) requested: Cell<usize>,
    pub(crate) frozen: Cell<usize>,
    pub(crate) split: Cell<f32>,
    /// Bumped when a column or the horizontal offset changes, so mounted rows
    /// arrange their cells again although their own allocation did not change.
    pub(crate) revision: Signal<u64>,
    /// How far the columns are scrolled to the left, shared by header and rows.
    pub(crate) offset: Cell<f32>,
    /// The width of all columns and of the table, from the last arrangement.
    pub(crate) total: Cell<f32>,
    pub(crate) width: Cell<f32>,
    /// The column of the active cell; the active row is the selection's.
    pub(crate) active_column: Signal<Option<String>>,
    pub(crate) range: Signal<Option<TableCellRange>>,
    pub(crate) range_enabled: Cell<bool>,
    pub(crate) selection: ListSelection,
    /// The column keys in the order the application gave them, which a
    /// captured workspace records a move against.
    pub(crate) described: Vec<String>,
    /// Each column's width as the application gave it, which restoring a
    /// workspace entry returns a column to when the entry lists no width.
    pub(crate) described_widths: Vec<(String, ColumnWidth)>,
    /// The keys of the columns the user sized: by dragging an edge, or by a
    /// restored workspace entry that gave them a width. Only these widths are
    /// captured, so a width the application described with
    /// [`TableColumn::width`] stays the application's to change in a later
    /// version rather than being frozen into a saved workspace.
    pub(crate) user_sized: RefCell<BTreeSet<String>>,
    /// Whether a header edge is being dragged, so a controller width write
    /// cannot take the column from under the gesture.
    pub(crate) resizing: Cell<bool>,
    /// Bumped by controller writes that change the columns' extents, which the
    /// table answers by arranging again; the rows follow `revision`.
    pub(crate) relayout: Signal<u64>,
    /// The open cell edit and what the table needs to run it.
    pub(crate) editing: Editing,
}
/// Where a column's cell is drawn in a header or row.
pub(crate) struct CellArea {
    pub(crate) cell: Rect,
    /// The part of the header or row the column shows in: the frozen columns
    /// or the scrolling ones.
    pub(crate) pane: Rect,
}
impl CellArea {
    pub(crate) fn visible(&self) -> Rect {
        self.cell.intersection(self.pane)
    }
}
impl Shared {
    /// Has the rows arrange their cells again after a change of the columns'
    /// geometry.
    pub(crate) fn columns_changed(&self) -> Result<(), RuntimeError> {
        let revision = self.revision.get()?;
        self.revision.set(revision.wrapping_add(1))
    }
    // Fixed columns take their width, the rest share what is left by weight, and
    // nothing goes below its minimum; an overfull table overflows to the right.
    // Starts and the total add up in f64 and saturate at the largest finite
    // f32, so extreme valid widths keep every offset and scroll range finite.
    // A column that starts at that saturated position ends there too, with a
    // width of 0: the one case below the minimum, which `MIN_WIDTH` documents.
    pub(crate) fn resolve(&self, width: f32) {
        let columns = self.columns.borrow();
        let fixed: f64 = columns
            .iter()
            .map(|column| match column.width {
                ColumnWidth::Fixed(width) => f64::from(width),
                ColumnWidth::Flex(_) => 0.0,
            })
            .sum();
        let weights: f64 = columns
            .iter()
            .map(|column| match column.width {
                ColumnWidth::Fixed(_) => 0.0,
                ColumnWidth::Flex(weight) => f64::from(weight),
            })
            .sum();
        let spare = (f64::from(width) - fixed).max(0.0);
        let largest = f64::from(f32::MAX);
        let mut x = 0.0_f64;
        *self.resolved.borrow_mut() = columns
            .iter()
            .map(|column| {
                let start = x.min(largest) as f32;
                let width = match column.width {
                    ColumnWidth::Fixed(width) => width,
                    ColumnWidth::Flex(weight) => (spare * f64::from(weight) / weights) as f32,
                }
                .max(column.minimum)
                // The column ends at the largest finite position at most.
                .min(f32::MAX - start);
                x += f64::from(width);
                (start, width)
            })
            .collect();
        self.total.set(x.min(largest) as f32);
        self.width.set(width);
        let resolved = self.resolved.borrow();
        let limit = self.requested.get().min(resolved.len().saturating_sub(1));
        let count = resolved
            .iter()
            .skip(1)
            .take(limit)
            .take_while(|(start, _)| width - start >= TableColumn::MIN_WIDTH)
            .count();
        self.frozen.set(count);
        self.split.set(resolved.get(count).map_or(0., |c| c.0));
        self.offset
            .set(self.offset.get().clamp(0.0, self.maximum_offset()));
    }
    // Geometry common to headers, row cells, focus and pointer input.
    pub(crate) fn screen_x(&self, index: usize, start: f32) -> f32 {
        if index < self.frozen.get() {
            start
        } else {
            start - self.offset.get()
        }
    }
    /// The cell of the column at `index` in a header or row that starts at `y`
    /// and is `height` tall; `None` for a column not laid out yet.
    pub(crate) fn cell(
        &self,
        index: usize,
        y: f32,
        height: f32,
    ) -> Result<Option<CellArea>, crate::GeometryError> {
        let Some((start, width)) = self.resolved.borrow().get(index).copied() else {
            return Ok(None);
        };
        let split = self.split.get();
        let pane = if index < self.frozen.get() {
            Rect::new(0., y, split, height)
        } else {
            Rect::new(split, y, self.width.get() - split, height)
        }?;
        let cell = Rect::new(self.screen_x(index, start), y, width, height)?;
        Ok(Some(CellArea { cell, pane }))
    }
    pub(crate) fn content_x(&self, x: f32) -> f32 {
        if x < self.split.get() {
            x
        } else {
            x + self.offset.get()
        }
    }
    pub(crate) fn column_at(&self, x: f32) -> Option<usize> {
        let x = self.content_x(x);
        self.resolved
            .borrow()
            .iter()
            .position(|(start, width)| x >= *start && x < start + width)
    }
    pub(crate) fn autoscroll_at(&self, x: f32) -> f32 {
        let split = self.split.get();
        if self.maximum_offset() == 0. || (split > 0. && x < split) {
            return 0.;
        }
        crate::shared::manipulation::edge_step(x - split, self.width.get() - split)
    }
    pub(crate) fn maximum_offset(&self) -> f32 {
        (self.total.get() - self.width.get()).max(0.0)
    }
    // Scrolls the columns; returns whether the offset changed.
    pub(crate) fn scroll_to(&self, offset: f32) -> Result<bool, RuntimeError> {
        let next = offset.clamp(0.0, self.maximum_offset());
        if self.offset.replace(next) == next {
            return Ok(false);
        }
        self.columns_changed()?;
        Ok(true)
    }
    // The least scroll that brings a column fully into view.
    pub(crate) fn reveal_column(&self, column: usize) -> Result<bool, RuntimeError> {
        let Some((start, width)) = self.resolved.borrow().get(column).copied() else {
            return Ok(false);
        };
        if column < self.frozen.get() {
            return Ok(false);
        }
        let split = self.split.get();
        let start = start - split;
        let (offset, view) = (self.offset.get(), self.width.get() - split);
        let next = if start < offset || width > view {
            start
        } else if start + width > offset + view {
            start + width - view
        } else {
            offset
        };
        self.scroll_to(next)
    }
    /// The position of the active column among the current ones.
    pub(crate) fn active_index(&self) -> Result<Option<usize>, RuntimeError> {
        let active = self.active_column.get()?;
        Ok(active.and_then(|key| self.column_index(&key)))
    }
    pub(crate) fn column_index(&self, key: &str) -> Option<usize> {
        self.columns
            .borrow()
            .iter()
            .position(|column| column.key == key)
    }
    // The first and last index of the movable columns adjacent to `column`,
    // which are the places it can move among; `None` for a column that is not
    // movable.
    pub(crate) fn movable_run(&self, column: usize) -> Option<(usize, usize)> {
        let columns = self.columns.borrow();
        if !columns.get(column)?.movable {
            return None;
        }
        let first = columns[..column]
            .iter()
            .rposition(|other| !other.movable)
            .map_or(0, |fixed| fixed + 1);
        let last = columns[column..]
            .iter()
            .position(|other| !other.movable)
            .map_or(columns.len() - 1, |fixed| column + fixed - 1);
        Some((first, last))
    }
    // The column boundary within `column`'s run nearest a content position:
    // `n` is before column `n`, one past the run is after its last column.
    pub(crate) fn boundary_near(&self, column: usize, x: f32) -> Option<usize> {
        let (first, last) = self.movable_run(column)?;
        let resolved = self.resolved.borrow();
        let edge = |boundary: usize| match resolved.get(boundary) {
            Some((start, _)) if boundary <= last => Some(*start),
            _ => resolved.get(last).map(|(start, width)| start + width),
        };
        (first..=last + 1)
            .filter_map(|boundary| Some((boundary, (edge(boundary)? - x).abs())))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(boundary, _)| boundary)
    }
    // Moves a column to a boundary of its run and lays the columns out again at
    // the last width. Returns whether the order changed.
    pub(crate) fn move_to(&self, column: usize, boundary: usize) -> Result<bool, RuntimeError> {
        let Some((first, last)) = self.movable_run(column) else {
            return Ok(false);
        };
        if !(first..=last + 1).contains(&boundary) || boundary == column || boundary == column + 1 {
            return Ok(false);
        }
        {
            let mut columns = self.columns.borrow_mut();
            let moved = columns.remove(column);
            columns.insert(boundary - usize::from(column < boundary), moved);
        }
        self.resolve(self.width.get());
        self.columns_changed()?;
        Ok(true)
    }
}
