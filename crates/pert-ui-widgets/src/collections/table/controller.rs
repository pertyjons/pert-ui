//! Table state an application reads and changes.

use super::{
    cells::{CONTENT_KEY, CellContent, TableCell, TableRow},
    columns::{ColumnWidth, TableColumn, TableSort},
    columns_state::Shared,
    editing::{self, Editing},
    source::TableSource,
};
use crate::{
    Element, LayoutError, Length, ListItems, ListSelection, ListSource, ReadSignal, RuntimeError,
    Signal, collections::virtual_list::ListController,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};

pub(super) struct Rows {
    source: TableSource,
    shared: Rc<Shared>,
}
impl ListItems for Rows {
    fn len(&self) -> usize {
        self.source.0.len()
    }
    fn text(&self, index: usize) -> Option<String> {
        let texts: Vec<String> = self
            .shared
            .columns
            .borrow()
            .iter()
            .filter_map(|column| self.source.0.text(index, &column.key))
            .filter(|text| !text.is_empty())
            .collect();
        (!texts.is_empty()).then(|| texts.join(" "))
    }
    fn key(&self, index: usize) -> Option<String> {
        self.source.0.key(index)
    }
    fn build(&self, index: usize) -> Option<crate::RowItem> {
        let key = self.source.0.key(index)?;
        // Cells follow the current column order, which a move changes.
        let cells = self
            .shared
            .columns
            .borrow()
            .iter()
            .map(|column| {
                // The edited cell holds the editor's host instead. Content
                // keyed like the host sits in a wrapper of the table's, so
                // the two never meet under one key.
                let host = Editing::host(&self.shared, &key, &column.key);
                let wrapped = host.is_some();
                let mut content_wrapped = false;
                let content = host.or_else(|| {
                    self.source.0.cell(index, &column.key).map(|content| {
                        if content.key() == editing::HOST_KEY {
                            content_wrapped = true;
                            Element::new(CONTENT_KEY, CellContent(Some(content))).structural()
                        } else {
                            content
                        }
                    })
                });
                Element::new(
                    column.key.clone(),
                    TableCell {
                        content,
                        wrapped: wrapped || content_wrapped,
                        column: column.key.clone(),
                        shared: self.shared.clone(),
                    },
                )
            })
            .collect();
        Some(
            TableRow {
                cells,
                key: self.source.0.key(index)?,
                shared: self.shared.clone(),
                active: None,
                selected: false,
                clicks: crate::ClickCounter::new(),
                clicked: None,
            }
            .into(),
        )
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        self.source.0.index_of(key)
    }
}

pub(crate) struct StateInner {
    pub(crate) shared: Rc<Shared>,
    /// The application's rows, kept to rebuild them after a column move.
    pub(crate) source: RefCell<TableSource>,
    pub(crate) items: Signal<ListSource>,
    sort: Signal<Option<TableSort>>,
    pub(crate) selection: ListSelection,
    /// Serves [`TableController::reveal`] through the body's list.
    pub(crate) reveal: ListController,
    /// The query and matcher of [`TableController::filter`], applied again
    /// whenever the rows are published.
    filter: RefCell<(String, crate::FilterMatcher)>,
    counts: Signal<crate::FilterCounts>,
    /// Source replacements: a revision and, when the replacement hid the
    /// active row, its key and the nearest remaining row, which a filter
    /// wrapper applies.
    replaced: Signal<crate::collections::filtering::Replacement>,
}

/// Application-owned controller of a [`Table`](crate::Table): its columns, rows, sort indication and
/// [`ListSelection`].
///
/// Rows are replaced with [`TableController::set_source`], which is how sorted or
/// filtered data reaches the table; rows that keep their key keep their
/// components. The sort is an indication the header draws. The table never
/// reorders rows: the application sorts its own data in
/// [`Table::on_sort`](crate::Table::on_sort) and publishes the result. Changes come from application or
/// event code, never from a component's `update`. Clones share the same state.
#[derive(Clone)]
#[must_use]
pub struct TableController(pub(crate) Rc<StateInner>);

/// Shows the selection's mode, not the rows, sort or filter: formatting must
/// not read a signal inside a runtime phase.
impl std::fmt::Debug for TableController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableController")
            .field("selection", &self.0.selection)
            .finish_non_exhaustive()
    }
}
impl TableController {
    /// Creates a controller with no sort indication.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// # Errors
    /// Returns `EmptyKey` for a column without a key, `DuplicateKey` for two
    /// columns sharing one, and [`LayoutError::NoColumns`] for no columns at all.
    pub fn new(
        ui: &impl crate::StateOwner,
        selection: ListSelection,
        columns: impl IntoIterator<Item = TableColumn>,
        source: TableSource,
    ) -> Result<Self, RuntimeError> {
        let columns: Vec<TableColumn> = columns.into_iter().collect();
        if columns.is_empty() {
            return Err(LayoutError::NoColumns.into());
        }
        for (index, column) in columns.iter().enumerate() {
            if column.key.is_empty() {
                return Err(RuntimeError::EmptyKey);
            }
            if columns[..index].iter().any(|other| other.key == column.key) {
                return Err(RuntimeError::DuplicateKey(column.key.clone()));
            }
        }
        let described = columns.iter().map(|column| column.key.clone()).collect();
        let described_widths = columns
            .iter()
            .map(|column| (column.key.clone(), column.width))
            .collect();
        let shared = Rc::new(Shared {
            columns: RefCell::new(columns),
            resolved: RefCell::new(Vec::new()),
            requested: Cell::new(0),
            frozen: Cell::new(0),
            split: Cell::new(0.),
            revision: ui.signal(0),
            offset: Cell::new(0.0),
            total: Cell::new(0.0),
            width: Cell::new(0.0),
            active_column: ui.signal(None),
            range: ui.signal(None),
            range_enabled: Cell::new(false),
            selection: selection.clone(),
            described,
            described_widths,
            user_sized: RefCell::new(BTreeSet::new()),
            resizing: Cell::new(false),
            relayout: ui.signal(0),
            editing: Editing::new(ui),
        });
        let total = source.0.len();
        Ok(Self(Rc::new(StateInner {
            items: ui.signal(ListSource::new(Rows {
                source: source.clone(),
                shared: shared.clone(),
            })),
            filter: RefCell::new((String::new(), crate::FilterMatcher::default())),
            counts: ui.signal(crate::FilterCounts {
                shown: total,
                total,
            }),
            replaced: ui.signal((0, None)),
            source: RefCell::new(source),
            shared,
            sort: ui.signal(None),
            selection,
            reveal: ListController::new(ui),
        })))
    }
    /// The selection the table's rows navigate and draw.
    pub fn selection(&self) -> ListSelection {
        self.0.selection.clone()
    }
    /// Replaces the rows, keeping selection by key.
    ///
    /// May be called from an input callback, including a button in this table's
    /// own cell. Rows adopt the source during the next update; surviving keys
    /// keep their row identities. A cell that reads its own signal can follow
    /// changing data without replacing the source. Replace it when membership,
    /// order or fixed cell descriptions change.
    ///
    /// # Errors
    /// The errors of [`Signal::set`](crate::Signal::set): `Closed` after the
    /// runtime shut down; `WriteDuringUpdate`, `WriteDuringLayout`,
    /// `WriteDuringPaint`, `WriteDuringInspection` or `WriteDuringDelivery`
    /// from inside that phase; or `BorrowConflict`.
    pub fn set_source(&self, source: TableSource) -> Result<(), RuntimeError> {
        let before = self.0.items.get()?;
        self.publish(source.clone())?;
        // Kept only once published, so a rejected write is not applied later
        // by a column move that publishes the rows again.
        *self.0.source.borrow_mut() = source;
        let after = self.0.items.get()?;
        let active = self.0.selection.active().get()?;
        let hidden = crate::collections::filtering::hid(&*before, &*after, active);
        let revision = self.0.replaced.get()?.0.wrapping_add(1);
        self.0.replaced.set((revision, hidden))
    }
    /// Source replacements with the active key they hid and its nearest
    /// remaining row, for [`CollectionFilter`](crate::CollectionFilter).
    pub(crate) fn replaced(&self) -> ReadSignal<crate::collections::filtering::Replacement> {
        self.0.replaced.read_only()
    }
    /// Whether the table shows the row `key` now, for
    /// [`CollectionFilter`](crate::CollectionFilter).
    pub(crate) fn shows(&self, key: &str) -> Result<bool, RuntimeError> {
        Ok(self.0.items.get()?.index_of(key).is_some())
    }
    // Publishes the rows again, so mounted rows rebuild their cells in the
    // current column order.
    pub(crate) fn republish(&self) -> Result<(), RuntimeError> {
        #[cfg(test)]
        if super::tests::FAIL_REPUBLISH.with(|fail| fail.replace(false)) {
            return Err(RuntimeError::BorrowConflict);
        }
        let source = self.0.source.borrow().clone();
        self.publish(source)
    }
    fn publish(&self, source: TableSource) -> Result<(), RuntimeError> {
        let (query, matcher) = self.0.filter.borrow().clone();
        self.publish_filtered(source, &query, &matcher).map(|_| ())
    }
    // Publishes the rows of `source` that match `query`, and their counts.
    fn publish_filtered(
        &self,
        source: TableSource,
        query: &str,
        matcher: &crate::FilterMatcher,
    ) -> Result<crate::FilterCounts, RuntimeError> {
        let rows = ListSource::new(Rows {
            source,
            shared: self.0.shared.clone(),
        });
        let (rows, counts) = crate::collections::filtering::restrict(
            &rows,
            crate::collections::filtering::effective(query),
            matcher,
        );
        self.0.items.set(rows)?;
        self.0.shared.range.set_changed(None)?;
        self.0.counts.set(counts)?;
        Ok(counts)
    }
    /// Shows only the rows whose text matches `query` under `matcher`, and
    /// keeps applying it when the rows are replaced or a column moves; an empty
    /// or whitespace query shows every row. Any other query is trimmed of
    /// leading and trailing whitespace before `matcher` sees it, as for
    /// [`ListFilter::filter`](crate::ListFilter::filter), so code that repeats
    /// the match passes the trimmed query.
    ///
    /// A row's text is its cells' [`TableItems::text`](crate::TableItems::text) joined in column order
    /// with a space between them,
    /// so a source that offers no text has no row matching a query. Rows that
    /// stay keep their keys and components; the selection is never pruned, so
    /// a selected row filtered out stays selected and hidden. The returned
    /// outcome names the nearest remaining row when the active row disappeared
    /// ([`FilterOutcome::nearest_active`](crate::FilterOutcome)); this method
    /// does not move it. A [`CollectionFilter`](crate::CollectionFilter) calls
    /// it as its field changes. Each query reads every row's text once.
    ///
    /// # Errors
    /// Same as [`TableController::set_source`].
    pub fn filter(
        &self,
        query: &str,
        matcher: &crate::FilterMatcher,
    ) -> Result<crate::FilterOutcome, RuntimeError> {
        let before = self.0.items.get()?;
        let source = self.0.source.borrow().clone();
        let counts = self.publish_filtered(source, query, matcher)?;
        *self.0.filter.borrow_mut() = (query.to_owned(), matcher.clone());
        let after = self.0.items.get()?;
        let nearest_active = self
            .0
            .selection
            .active()
            .get()?
            .and_then(|key| crate::collections::filtering::nearest(&*before, &*after, &key));
        Ok(crate::FilterOutcome {
            counts,
            nearest_active,
        })
    }
    /// The counts of the current filter, or the full row count without one.
    #[must_use]
    pub fn filter_counts(&self) -> ReadSignal<crate::FilterCounts> {
        self.0.counts.read_only()
    }
    /// The sort indication the header draws, if any.
    #[must_use]
    pub fn sort(&self) -> ReadSignal<Option<TableSort>> {
        self.0.sort.read_only()
    }
    /// Sets the sort indication. This draws an arrow; it sorts nothing.
    ///
    /// # Errors
    /// Same as [`TableController::set_source`].
    pub fn set_sort(&self, sort: Option<TableSort>) -> Result<(), RuntimeError> {
        self.0.sort.set(sort)
    }
    /// The column of the active cell, if any. The active row is the
    /// [`ListSelection::active`] item, so the two together name the cell.
    #[must_use]
    pub fn active_column(&self) -> ReadSignal<Option<String>> {
        self.0.shared.active_column.read_only()
    }
    /// Moves the active cell to a column, or to none. The table scrolls the
    /// column into view the next time the user moves it; this call does not.
    ///
    /// # Errors
    /// Returns [`LayoutError::UnknownKey`] for a key no column has, and the
    /// errors of [`Signal::set`](crate::Signal::set): `Closed` after the
    /// runtime shut down; `WriteDuringUpdate`, `WriteDuringLayout`,
    /// `WriteDuringPaint`, `WriteDuringInspection` or `WriteDuringDelivery`
    /// from inside that phase; or `BorrowConflict`.
    pub fn set_active_column(&self, column: Option<String>) -> Result<(), RuntimeError> {
        if let Some(key) = &column
            && self.0.shared.column_index(key).is_none()
        {
            return Err(LayoutError::UnknownKey(key.clone()).into());
        }
        self.0.shared.active_column.set(column)
    }
    /// Fixes a column's width from application code, as dragging its edge
    /// does: the column becomes fixed at `width`, counts as sized by the
    /// user, so a captured workspace keeps the width, and the mounted table
    /// and its rows arrange again at the next flush. A width below
    /// [`TableColumn::MIN_WIDTH`] is raised to that layout minimum rather
    /// than rejected, as a drag stops there. The column need not be
    /// [`TableColumn::resizable`], which only governs the header edge. A
    /// restored workspace entry replaces the width like any other.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Length, ListSelection, Runtime, SelectionMode,
    ///     Table, TableColumn, TableItems, TableSource, TableController, Viewport};
    /// struct Empty;
    /// impl TableItems for Empty {
    ///     fn len(&self) -> usize { 0 }
    ///     fn key(&self, _: usize) -> Option<String> { None }
    ///     fn cell(&self, _: usize, _: &str) -> Option<Element> { None }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
    /// let state = TableController::new(
    ///     &ui,
    ///     ListSelection::new(&ui, SelectionMode::Single),
    ///     [TableColumn::new("name", "Name"), TableColumn::new("size", "Size")],
    ///     TableSource::new(Empty),
    /// )?;
    /// ui.mount_tree(Element::new("table", Table::new(&state, 24.0)?))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// state.set_column_width("size", Length::new(80.0)?)?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(state.columns()[1].fixed_width(), Some(80.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`LayoutError::UnknownKey`] for a key no column has,
    /// [`RuntimeError::GestureInProgress`] while the user is dragging a column
    /// edge, since the drag owns the widths until it ends, and the signal
    /// write's failures, such as `WriteDuringUpdate`, with the columns
    /// unchanged in every case.
    pub fn set_column_width(&self, key: &str, width: Length) -> Result<(), RuntimeError> {
        let shared = &self.0.shared;
        let index = shared
            .column_index(key)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()))?;
        if shared.resizing.get() {
            return Err(RuntimeError::GestureInProgress);
        }
        shared.revision.check_writable()?;
        let revision = shared.revision.get()?;
        let relayout = shared.relayout.get()?;
        {
            let mut columns = shared.columns.borrow_mut();
            let column = &mut columns[index];
            column.width = ColumnWidth::Fixed(width.get().max(column.minimum));
            shared.user_sized.borrow_mut().insert(column.key.clone());
        }
        shared.revision.set(revision.wrapping_add(1))?;
        shared.relayout.set(relayout.wrapping_add(1))?;
        Ok(())
    }
    /// The columns as they are now, in the order the user arranged them and
    /// with their current widths: a column the user resized, directly or
    /// through a restored workspace, is fixed at that width; every other
    /// column has the width the application described.
    #[must_use]
    pub fn columns(&self) -> Vec<TableColumn> {
        self.0.shared.columns.borrow().clone()
    }
    /// Replaces the visible row accents by stable key without changing
    /// selection or scroll position. Absent keys keep their markers until
    /// replaced. See [`ListController::set_row_markers`] for details.
    ///
    /// # Errors
    /// Propagates [`ListController::set_row_markers`] signal write errors.
    pub fn set_row_markers(
        &self,
        markers: impl IntoIterator<Item = (String, crate::ColorRole)>,
    ) -> Result<(), RuntimeError> {
        self.0.reveal.set_row_markers(markers)
    }

    /// Observes the vertical position of the body below the header.
    /// See [`ListController::scroll_position`] for timing and lifetime.
    #[must_use]
    pub fn scroll_position(&self) -> crate::ReadSignal<Option<crate::ListScroll>> {
        self.0.reveal.scroll_position()
    }

    /// Starts or resumes following the last displayed row, or stops in place.
    /// See [`ListController::set_follow_end`] for pause and navigation behavior.
    ///
    /// # Errors
    /// Propagates [`ListController::set_follow_end`] signal write errors.
    pub fn set_follow_end(&self, enabled: bool) -> Result<(), RuntimeError> {
        self.0.reveal.set_follow_end(enabled)
    }

    /// Asks the table to scroll vertically to and mount the row with `key`.
    ///
    /// A request, served like [`ListController::reveal`](crate::ListController::reveal):
    /// the table resolves the key through [`TableItems::index_of`](crate::TableItems::index_of) at its next
    /// update, scrolls its rows only as far as needed to show that row below
    /// the header, and mounts it. The returned
    /// [`ListRevealReceipt`](crate::ListRevealReceipt) reports the row's
    /// `WidgetId` once it is mounted, and
    /// [`ListRevealStatus::NotFound`](crate::ListRevealStatus::NotFound) for an
    /// unknown key. The horizontal
    /// offset, the selection and the active cell are left as they are. A table
    /// serves only requests made after it was created over this controller, so
    /// a table rebuilt over a long-lived controller opens at its start rather
    /// than at an old target.
    ///
    /// This reveal controller supports one mounted table at a time, including
    /// a hidden table. Reuse it only after that owner is removed; concurrent
    /// owners do not arbitrate requests. See [`ListController`](crate::ListController).
    ///
    /// # Errors
    /// The errors of [`Signal::set`](crate::Signal::set): `Closed` after the
    /// runtime shut down; `WriteDuringUpdate`, `WriteDuringLayout`,
    /// `WriteDuringPaint`, `WriteDuringInspection` or `WriteDuringDelivery`
    /// from inside that phase; or `BorrowConflict`.
    pub fn reveal(&self, key: impl Into<String>) -> Result<crate::ListRevealReceipt, RuntimeError> {
        self.reveal_aligned(key, crate::RevealAlignment::Nearest)
    }

    /// Requests a row at a vertical position in the body below the header.
    /// Explicit alignment also moves an already visible row, subject to scroll
    /// limits. Leaves horizontal scroll, selection, focus and any open cell
    /// edit alone. The receipt and ownership rules are those of [`Self::reveal`].
    ///
    /// # Errors
    /// Propagates the same signal access errors as [`Self::reveal`].
    pub fn reveal_aligned(
        &self,
        key: impl Into<String>,
        alignment: crate::RevealAlignment,
    ) -> Result<crate::ListRevealReceipt, RuntimeError> {
        self.0.reveal.reveal_aligned(key, alignment)
    }
}
