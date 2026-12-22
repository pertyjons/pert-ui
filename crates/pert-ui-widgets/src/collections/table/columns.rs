//! Column and sort descriptions.

use crate::{LayoutError, Length, RichText, SortDirection, TextSource};

/// Where a successful Enter completion takes a cell edit.
/// See [`Table::enter_advance`](crate::Table::enter_advance) for ordering and boundary behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnterAdvance {
    /// Close the editor and focus the body on the edited cell (default).
    #[default]
    Stay,
    /// Edit the next eligible row in the same column.
    NextRow,
    /// Edit the previous eligible row in the same column.
    PreviousRow,
    /// Edit the next eligible cell in Tab order.
    NextCell,
    /// Edit the previous eligible cell in Shift+Tab order.
    PreviousCell,
}

/// One column of a [`Table`](crate::Table): identity, title, width and what its header offers.
///
/// A column is one weighted share of the width by default, never narrower than
/// 40 logical pixels. It is neither resizable, sortable nor movable until asked.
///
/// Two columns are equal when every setting is equal and their titles come
/// from equal fixed text or the same binding (see [`TextSource::same_as`]);
/// the text last read from a binding is not compared.
#[derive(Clone, Debug)]
#[must_use]
pub struct TableColumn {
    pub(crate) key: String,
    /// Where the title comes from.
    pub(crate) source: TextSource,
    /// The title shown now: the fixed text, or the binding's last read.
    pub(crate) content: RichText,
    /// `content` as plain text, for names and inspection.
    pub(crate) title: String,
    pub(crate) width: ColumnWidth,
    pub(crate) minimum: f32,
    pub(crate) resizable: bool,
    pub(crate) sortable: bool,
    pub(crate) movable: bool,
    pub(crate) editable: bool,
}
impl PartialEq for TableColumn {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.source.same_as(&other.source)
            && self.width == other.width
            && self.minimum == other.minimum
            && self.resizable == other.resizable
            && self.sortable == other.sortable
            && self.movable == other.movable
            && self.editable == other.editable
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ColumnWidth {
    Fixed(f32),
    Flex(f32),
}
impl TableColumn {
    /// The narrowest a column can be laid out or dragged, in logical pixels.
    ///
    /// Column positions saturate at the largest finite `f32`, so a column that
    /// starts there, after columns whose widths add up to it, has no room
    /// left and is laid out with a width of 0. Only such a saturated column
    /// is narrower than this minimum.
    pub const MIN_WIDTH: f32 = 40.0;

    /// Creates a column with one share of the width left by fixed columns. The
    /// key identifies the column to [`TableItems::cell`](crate::TableItems::cell) and in [`TableSort`];
    /// the title is what the header shows.
    ///
    /// The title is a [`TextSource`]: fixed plain or rich text, or a binding
    /// the header follows, such as a translated title. The mounted [`Table`](crate::Table)
    /// reads a binding in its update and lays the header out again when it
    /// changes; until that first read a bound title is empty. Its plain text
    /// names the column's header item and its cells.
    pub fn new(key: impl Into<String>, title: impl Into<TextSource>) -> Self {
        let source = title.into();
        let content = source.fixed().cloned().unwrap_or_default();
        Self {
            key: key.into(),
            title: content.plain_text(),
            content,
            source,
            width: ColumnWidth::Flex(1.0),
            minimum: Self::MIN_WIDTH,
            resizable: false,
            sortable: false,
            movable: false,
            editable: false,
        }
    }
    /// Uses a fixed width, never below [`TableColumn::MIN_WIDTH`]: a smaller
    /// width is raised to that layout minimum rather than rejected.
    pub fn width(mut self, width: Length) -> Self {
        self.width = ColumnWidth::Fixed(width.get().max(self.minimum));
        self
    }
    /// Uses a weighted share of the width left by fixed columns.
    ///
    /// # Errors
    /// Returns [`LayoutError::InvalidWeight`] for a weight that is not finite
    /// and positive.
    pub fn flex(mut self, weight: f32) -> Result<Self, LayoutError> {
        if !weight.is_finite() || weight <= 0.0 {
            return Err(LayoutError::InvalidWeight);
        }
        self.width = ColumnWidth::Flex(weight);
        Ok(self)
    }
    /// Whether the user may drag the column's trailing edge in the header
    /// (default false). A dragged column becomes fixed at the width it was
    /// given.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
    /// Whether a press on the header requests sorting by this column (default
    /// false).
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }
    /// Whether the user may drag the column's title to another place, or move
    /// it with Alt and Left or Right while its cell is active (default false);
    /// see [`Table`](crate::Table).
    ///
    /// A column moves only among the movable columns next to it, so a column
    /// that is not movable keeps its place: making every column but the first
    /// movable keeps the first where it is.
    pub fn movable(mut self, movable: bool) -> Self {
        self.movable = movable;
        self
    }
    /// Whether the table edits this column's cells in place with its
    /// [`Table::cell_editor`](crate::Table::cell_editor). Default false. A cell of an editable column
    /// is edited only when [`TableItems::editable`](crate::TableItems::editable) also allows it.
    pub fn editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }
    /// The column's key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
    /// The plain text of the header title as shown now: the fixed title, or
    /// the last text the mounted table read from a bound title (empty before
    /// the first read).
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
    /// Shows `content` as the title; returns whether it changed.
    pub(crate) fn set_title(&mut self, content: RichText) -> bool {
        if self.content == content {
            return false;
        }
        self.title = content.plain_text();
        self.content = content;
        true
    }
    /// The fixed width in logical pixels, never below
    /// [`TableColumn::MIN_WIDTH`], or `None` for a weighted column. This is
    /// the width the application gave with [`TableColumn::width`], or the
    /// width the user dragged a resized column to, which fixes it.
    #[must_use]
    pub const fn fixed_width(&self) -> Option<f32> {
        match self.width {
            ColumnWidth::Fixed(width) => Some(width),
            ColumnWidth::Flex(_) => None,
        }
    }
    /// The weight of the column's share of the width left by fixed columns,
    /// or `None` for a fixed column.
    #[must_use]
    pub const fn flex_weight(&self) -> Option<f32> {
        match self.width {
            ColumnWidth::Fixed(_) => None,
            ColumnWidth::Flex(weight) => Some(weight),
        }
    }
    /// Whether this column offers header resizing; see [`TableColumn::resizable`].
    /// [`Table::resize_permission`](crate::Table::resize_permission) can further restrict this capability.
    #[must_use]
    pub const fn is_resizable(&self) -> bool {
        self.resizable
    }
    /// Whether a press on the title requests sorting; see
    /// [`TableColumn::sortable`].
    #[must_use]
    pub const fn is_sortable(&self) -> bool {
        self.sortable
    }
    /// Whether this column offers movement; see [`TableColumn::movable`].
    /// [`Table::reorder_permission`](crate::Table::reorder_permission) can further restrict this capability.
    #[must_use]
    pub const fn is_movable(&self) -> bool {
        self.movable
    }
    /// Whether the table edits this column's cells in place; see
    /// [`TableColumn::editable`].
    #[must_use]
    pub const fn is_editable(&self) -> bool {
        self.editable
    }
}

/// The column a table is sorted by, as the header shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableSort {
    /// The sorted column's key.
    pub column: String,
    /// The direction.
    pub direction: SortDirection,
}

impl TableSort {
    /// Applies this direction to an ascending comparison for [`Self::column`].
    ///
    /// Equal records stay equal. A stable sort preserves their input order
    /// in both directions. Put an identity comparison inside `apply` to
    /// reverse it too, or chain it afterwards to keep it ascending.
    /// The application chooses the column comparison and publishes the rows.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{SortDirection, TableSort};
    /// let sort = TableSort { column: "price".into(), direction: SortDirection::Descending };
    /// let mut rows = [(2, 1), (5, 3), (2, 4)];
    /// rows.sort_by(|a, b| sort.apply(a.0.cmp(&b.0)));
    /// assert_eq!(rows, [(5, 3), (2, 1), (2, 4)]);
    /// rows.sort_by(|a, b| sort.apply(a.0.cmp(&b.0).then(a.1.cmp(&b.1))));
    /// assert_eq!(rows, [(5, 3), (2, 4), (2, 1)]);
    /// ```
    #[must_use]
    pub const fn apply(&self, ascending: std::cmp::Ordering) -> std::cmp::Ordering {
        self.direction.apply(ascending)
    }
}
