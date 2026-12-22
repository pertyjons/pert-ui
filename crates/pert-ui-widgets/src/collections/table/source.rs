//! The rows and cells a table shows.

use crate::Element;
use std::rc::Rc;

/// The rows of a [`Table`](crate::Table), addressed by position and stable key, with one cell
/// per row and column.
///
/// For a small collection, [`DataSource::table_rows`](crate::DataSource::table_rows) builds a source directly.
/// The rules of [`ListItems`](crate::ListItems) apply: keys are row identity, no two rows share one,
/// and the table never iterates every row. `cell` returns the content for one row
/// and column under a key of the application's choosing: the table wraps it in
/// a cell keyed by the column, so the content is at `<table>/<row key>/<column
/// key>/<content key>` ([`Table`](crate::Table#addresses-and-tests)). Content
/// may be keyed like its column, which
/// [`Runtime::find_descendant`](crate::Runtime::find_descendant) below the row
/// then refuses as ambiguous, while the full address resolves it.
/// A row exists when `key` answers for its index; its cells may be missing.
/// The order of rows is the application's: the table never sorts them.
/// An implementation is `'static`, as [`TableSource::new`] requires: it owns its
/// rows or shares them through an `Rc`, never borrowing from a local or a
/// component (see [`Component::content_rows`](crate::Component::content_rows)).
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be used as table rows",
    label = "`{Self}` does not implement `TableItems`",
    note = "replace `TableSource::new(...)` with `DataSource::new(items).table_rows(key, cell)` for a small collection or implement `TableItems` (`len`, `key`, `cell`) for a custom source"
)]
pub trait TableItems {
    /// Number of rows.
    fn len(&self) -> usize;
    /// Whether there are no rows.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Stable key of the row at `index`, or `None` past the end.
    fn key(&self, index: usize) -> Option<String>;
    /// The content of row `index` in the column with key `column`, or `None`
    /// for an empty cell, which the table draws as its padding alone. It is
    /// addressed by its own key below the cell, at `<table>/<row key>/<column
    /// key>/<content key>`.
    ///
    /// Like [`ListItems::build`](crate::ListItems::build), it is called again for every mounted row
    /// each time the table describes its rows, on a source replacement and
    /// when a scroll or resize changes which rows are mounted, and it gets no
    /// state owner. A display control in a cell therefore takes the record's
    /// value itself, such as
    /// [`ProgressBar::new(record.status)`](crate::ProgressBar::new); a
    /// checkbox, toggle or editable label takes it through its controlled
    /// form, such as [`Checkbox::controlled`](crate::Checkbox::controlled);
    /// another editing control binds a signal per row or from a retained cell
    /// component, with the costs `build` describes. Text in an [editable](crate::TableColumn::editable)
    /// column is edited by the table's own editor instead.
    fn cell(&self, index: usize, column: &str) -> Option<Element>;
    /// Position of the row with `key`. The default scans every position.
    fn index_of(&self, key: &str) -> Option<usize> {
        (0..self.len()).find(|&index| self.key(index).as_deref() == Some(key))
    }
    /// Searchable text of row `index` in the column with key `column`, or
    /// `None` for a cell that offers none (the default).
    ///
    /// The table joins the text of a row's cells, in column order and
    /// separated by a space, skipping cells with no or empty text, into the row's
    /// [`ListItems::text`](crate::ListItems::text), which content search reads for rows that are
    /// not mounted. The rules of `ListItems::text` apply: deterministic, free
    /// of side effects and I/O, and answered from data the source holds.
    fn text(&self, index: usize, column: &str) -> Option<String> {
        let _ = (index, column);
        None
    }
    /// Whether the cell of row `index` in the [editable](crate::TableColumn::editable)
    /// column with key `column` can be edited now; true by default. The table
    /// asks when an edit would begin and when Tab or Enter looks for the
    /// next cell to edit. A later change to eligibility does not end
    /// an open edit. Answer from data the source holds, without side effects, as for
    /// [`Self::text`].
    fn editable(&self, index: usize, column: &str) -> bool {
        let _ = (index, column);
        true
    }
}

/// A shared, replaceable set of table rows, equal only to itself.
/// Use [`DataSource::table_rows`](crate::DataSource::table_rows) for records held in memory.
#[derive(Clone)]
pub struct TableSource(pub(crate) Rc<dyn TableItems>);
impl TableSource {
    /// Wraps a row set.
    pub fn new(items: impl TableItems + 'static) -> Self {
        Self(Rc::new(items))
    }
}
impl core::fmt::Debug for TableSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TableSource")
            .field("len", &self.0.len())
            .finish()
    }
}
