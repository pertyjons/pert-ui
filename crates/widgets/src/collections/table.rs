//! Rows of cells under column headers, virtualized through the list.

mod behavior;
mod cells;
mod columns;
mod columns_state;
mod controller;
mod source;

use crate::{
    Element, EventContext, InputOutcome, Invalidation, KeyCode, KeyEvent, KeyTransition,
    KeyboardState, Permission, Point, Rect, RuntimeError, Size, SortDirection, TextLayout,
    VirtualList, WidgetId, shared::scrollbar,
};
use columns::ColumnWidth;
pub use columns::{EnterAdvance, TableColumn, TableSort};
pub use controller::TableController;
use editing::{CellEditorFn, EditEndFn};
pub use source::{TableItems, TableSource};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod ranges;
pub use ranges::{TableCellPosition, TableCellRange};
mod editing;
pub use editing::{CellEdit, CellEditEnd, CellEditEndReason};

type SortHandler = Box<dyn FnMut(&mut EventContext, &TableSort) -> Result<(), RuntimeError>>;
type CellHandler =
    Box<dyn FnMut(&mut EventContext, &str, Option<&str>) -> Result<(), RuntimeError>>;
type SelectionHandler =
    Box<dyn FnMut(&mut EventContext, &crate::ListSelectionChange) -> Result<(), RuntimeError>>;

/// A header gesture in progress.
enum HeaderGesture {
    /// Pressed on a sortable or movable title, at this window position: sorts
    /// on release over the same column, and a movable one becomes a drag once
    /// it has moved [`DRAG_THRESHOLD`].
    ///
    /// Columns are named by key: a keyboard move during the press changes
    /// every index after it.
    Title(String, Point),
    /// Dragging a column's trailing edge: the column, its width at the press and
    /// where the press was. The width follows the pointer's movement since the
    /// press, not an absolute position: narrowing the last column of a table
    /// scrolled to its far end shortens the content and clamps the offset, which
    /// would otherwise move the column under the pointer and collapse it.
    Resize(String, f32, f32),
    /// Dragging the horizontal scrollbar: where on the thumb it was grabbed.
    Scroll(crate::ScrollbarGrab),
}

/// Rows of cells under a header that does not scroll.
///
/// The header is ControlHeight tall and drawn by the table: each column has a
/// title and separator, with an arrow beside the sorted title. A title is
/// clipped before the reserved arrow, even at the column's minimum width. The
/// sortable or movable title uses SurfaceHover under the pointer; a resizable
/// edge uses ResizeHandleHover. Neither hover state changes column widths. The
/// body below it is a [`VirtualList`], so only rows near the viewport are mounted
/// and scrolling, reveal and pinned rows are the list's. Navigation and selection
/// over rows are the shared [`ListSelection`](crate::ListSelection) contract, and the body is the
/// table's one Tab stop. Columns are not virtualized. When they need more than
/// the table's width, header and rows scroll together by one horizontal offset:
/// by a horizontal wheel, by an overlay scrollbar along the bottom edge that
/// follows the theme's scrollbar metrics, and by moving the active cell, which
/// scrolls its column into view. [`Table::frozen_columns`] keeps a leading
/// prefix in place as the other columns scroll.
///
/// The title of a [`TableColumn::movable`] column can be dragged: once the press
/// has moved [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD) it becomes a
/// [drag session](EventContext::start_drag) with the title as its preview, and
/// while it is over the table a Primary line across header and rows marks the
/// column boundary nearest the pointer where it would go. A column moves only
/// among the movable columns next to it. Resting within 24 logical pixels of the
/// left or right edge of the scrolling pane scrolls overflowing columns. A release
/// over the table moves the column; anywhere else, or Escape, leaves it where it
/// was. Alt with Left or Right moves the active cell's column one place. The
/// table owns the order, as it owns dragged widths: cells follow their column,
/// [`TableController::columns`] reports the order and a captured workspace keeps it.
/// Restoration obeys the current column capabilities: an immovable column stays
/// in its slot, and movable columns remain inside their contiguous movable run.
/// The saved positions must be `0..n` for the `n` columns the entry lists, as
/// capture writes them. Other positions, an incompatible order, or a saved
/// width that is not finite, is below [`TableColumn::MIN_WIDTH`] or is beyond
/// the largest `f32`, which capture never writes, report
/// [`crate::RestoreRejection::OutOfRange`] with the column's key and reject the
/// entire table entry without changing widths or order. A saved key
/// missing from the current table reports [`crate::RestoreRejection::Unresolved`].
/// Columns the entry does not list, such as ones added since, keep their slots.
/// Restoration requires a writable runtime. A closed runtime or forbidden write
/// phase returns [`crate::RestoreRejection::Runtime`] without changing the
/// column widths or order, including when calling the component hook directly.
///
/// A press and release on a [`TableColumn::sortable`] title sets the sort
/// indication, ascending first and flipping on the same column, and runs
/// [`Table::on_sort`]; the application sorts its own data there and publishes it
/// with [`TableController::set_source`]. From the keyboard, Alt with Up or Down
/// asks for the active cell's column ascending or descending through the same
/// indication and callback, so a sort needs no pointer; the chord is left to
/// command bindings while no column is active or the active one is not
/// sortable. Dragging the trailing edge of a
/// [`TableColumn::resizable`] column resizes it, not below its minimum, and fixes
/// its width; the grip is the theme's ResizeWidth around the edge; Escape or
/// losing the pointer ends the drag where it is.
/// [`TableController::set_column_width`] fixes a width from application code
/// the same way, except during such a drag.
///
/// A header press that starts a gesture requests the keyboard focus for the
/// body, as a press on a cell does, wherever the focus was before. The request
/// is applied at the next flush, which a native host runs before it delivers a
/// key, so Escape reaches the header gesture. It ends a column resize at its
/// current width, ends a scrollbar thumb drag with the thumb emphasized only if
/// the pointer is still over the bar, and cancels a title press, which then
/// neither sorts nor becomes a drag.
///
/// The active cell is the [`ListSelection`](crate::ListSelection)'s active row and the
/// [`TableController::active_column`]. Unmodified Left and Right move it between
/// columns, from no column to the first or the last, and stop at the ends (other
/// modified chords except Alt column moves and optional Shift cell range
/// extension are left to command bindings). A press on a cell
/// sets its column as well as its row. The cell is outlined in place of the
/// list's row mark, shown whenever a column is active; until then a focused
/// table marks its active row as a list does. The cell's mark is, on a selected row, one
/// [`ColorRole::OnSelection`](crate::ColorRole::OnSelection) band of [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth), and on a row
/// that is not selected, the [`ColorRole::FocusRing`](crate::ColorRole::FocusRing) ring. Enter runs [`Table::on_activate`] with the row and the column,
/// except on a cell the table edits in place ([cell editing](#cell-editing)).
/// Cells themselves are not Tab stops; interactive content inside a cell keeps
/// its own input, including its own Tab stop unless
/// [`Table::cell_tab_stops`] turns those off.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Label, ListSelection, Runtime, SelectionMode, Table,
///     TableColumn, TableItems, TableSource, TableController, Viewport};
/// struct Squares(usize);
/// impl TableItems for Squares {
///     fn len(&self) -> usize { self.0 }
///     fn key(&self, index: usize) -> Option<String> {
///         (index < self.0).then(|| format!("n{index}"))
///     }
///     fn cell(&self, index: usize, column: &str) -> Option<Element> {
///         let value = if column == "n" { index } else { index * index };
///         Some(Element::new("value", Label::new(value.to_string())))
///     }
/// }
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
/// let state = TableController::new(
///     &ui,
///     ListSelection::new(&ui, SelectionMode::Single),
///     [TableColumn::new("n", "n"), TableColumn::new("square", "n²").sortable(true)],
///     TableSource::new(Squares(100_000)),
/// )?;
/// let table = ui.mount_tree(Element::new("squares",
///     Table::new(&state, 24.0)?.frozen_columns(1).cell_ranges(true)))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// let body = ui.children(&table)?[0].clone();
/// assert!(ui.children(&body)?.len() < 40, "rows are virtualized");
/// // Row "n3", column "square", the content keyed "value".
/// let nine = ui.find(&table, &["n3", "square", "value"])?.ok_or("not mounted")?;
/// assert_eq!(ui.key(&nine)?, "value");
/// use pert_ui::{KeyAction, KeyCode};
/// ui.focus(&body)?;
/// for key in [KeyCode::Home, KeyCode::ArrowRight] {
///     ui.key_input(key, KeyAction::Press)?;
///     ui.key_input(key, KeyAction::Release)?;
/// }
/// ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
/// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
/// let range = state.cell_range().get()?.ok_or("no range")?;
/// assert_eq!((range.anchor.column.as_str(), range.end.column.as_str()), ("n", "square"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Describing a mounted table again keeps its controller, row height and
/// [`frozen_columns`](Self::frozen_columns), [`cell_ranges`](Self::cell_ranges) and [`cell_tab_stops`](Self::cell_tab_stops): the table's data, columns and
/// state belong to its controller, so change them through it, or give the
/// table a new key to replace them. [`Table::enter_advance`] follows the latest
/// description, including during an edit. Its callbacks and permissions follow the
/// new description, including their removal: [`on_sort`](Self::on_sort),
/// [`on_row_press`](Self::on_row_press), [`on_activate`](Self::on_activate),
/// [`on_selection_change`](Self::on_selection_change),
/// [`cell_editor`](Self::cell_editor),
/// [`resize_permission`](Self::resize_permission) and
/// [`reorder_permission`](Self::reorder_permission). A fixed denial in the new
/// description cancels a resize or column move at the update the
/// re-description schedules, as revoking the permission does.
///
/// Like a [`VirtualList`], the table mounts the rows inside the height it is
/// allocated and needs a bounded one; see [the list's bounded
/// extent](VirtualList#a-bounded-extent) for the containers that give one. It
/// builds every column of each mounted row, including columns scrolled out of
/// view, and an active [filter](TableController::filter) reads every row's text
/// again whenever the source is replaced.
///
/// The row height is fixed: a cell gives its content at most that height,
/// centered, and cuts off the rest. Choose it for the tallest content, as
/// [`Table::new`] describes. Development validation reports content that
/// measured or is laid out taller than its row as
/// [`ValidationCode::ExceedsFixedHeight`](crate::ValidationCode::ExceedsFixedHeight),
/// once per mounted cell, naming the content and the component that gives it
/// the row's height: the cell, or, for content keyed like the editor's host
/// and for an open edit's editor, the table's wrapper around it, keyed
/// `content` or `cell editor`.
///
/// # Addresses and tests
///
/// The body is internal structure, and so is the component that reports edit
/// ends, which has no children: addresses skip both. A row is addressed by its
/// key below the table, a cell by its column's key below the row, and the
/// content [`TableItems::cell`] returned by its own key below the cell:
/// `<table>/<row key>/<column key>/<content key>`, as
/// `ui.find(&table, &["n3", "square", "value"])` in the first example. The
/// wrappers a cell may hold around its content or an editor add no segment,
/// so an edited cell's editor is at `<table>/<row key>/<column key>/<editor
/// key>`. Content may be keyed like its column, since keys are unique only
/// among siblings; [`Runtime::find_descendant`](crate::Runtime::find_descendant)
/// below the row then sees the cell and its content and fails with
/// [`RuntimeError::AmbiguousKey`], while the full address resolves the
/// content.
///
/// [`Driver::address_children(&table)`](crate::testing::Driver::address_children)
/// lists the mounted rows in source order with their keys, including the
/// offscreen ones the body retains; [`TableController::reveal`] mounts
/// another. [`Runtime::children`](crate::Runtime::children) of the table
/// lists the body and the reporter instead.
///
/// The column titles are the table's [semantic items](crate::Semantics::items),
/// in the current column order, each named by its title, selected while the
/// table is sorted by it and offering the actions its column allows. Each
/// title's [`bounds`](crate::SemanticItem::bounds) are its visible rectangle
/// in the header, in window coordinates, and absent for a title scrolled
/// entirely out of view.
/// [`Driver::click_item(&table, index)`](crate::testing::Driver::click_item)
/// presses and releases at the middle of that rectangle as a pointer would,
/// so it sorts a sortable column; a middle within the resize grip of a
/// column's trailing edge starts a resize instead. From the keyboard, Alt
/// with Up or Down sorts the active column.
///
/// # Cell editing
///
/// With a [`Table::cell_editor`], cells of [editable](TableColumn::editable)
/// columns that [`TableItems::editable`] allows are edited in place. The table
/// owns the open edit: it puts a host in the edited cell, which builds the
/// editor once with an [`EditorSession`](crate::EditorSession) and focuses
/// it, keeps the edited row mounted for the whole edit (scrolled away or not;
/// it is not kept in view), and follows the session's reports.
///
/// - **Begin.** Enter on the active cell begins with the value selected, F2
///   and a double-click with the caret at the end, and committed text typed
///   while the body is focused with that text in place of the value
///   ([`EditorStart`](crate::EditorStart)); text that is only whitespace
///   does not begin, since Space selects. The body has no text input state,
///   so typing never starts an IME composition there: an IME user begins
///   with Enter or F2. A begin makes the cell active. On the cell whose edit
///   is open it focuses the editor again; on another cell it closes the open
///   edit, discarding a refused draft. Content inside a cell that handles a
///   press, such as a checkbox, takes a double-click first, and a press with
///   a modifier never begins an edit.
/// - **End.** The table acts only on reports, in its own delivery after the
///   editor's save callbacks have run, so a sort or filter they caused
///   applies. Escape, and Enter or a choice that saved or changed nothing,
///   close the edit and return focus to the body on the edited cell by default.
///   [`Table::enter_advance`] can move an Enter edit instead. Tab and
///   Shift+Tab that saved or changed nothing move the edit to the next or
///   previous eligible cell, along the row in the current column order and
///   then on the following or preceding rows, with the value selected; past
///   either end of the table the body takes focus on the edited cell. Focus
///   leaving the editor otherwise closes the edit without moving focus, and
///   a refused confirmation keeps it open with its draft. A report delivered
///   after focus left the editor never moves focus. Help, a composition, a
///   selection drag and an open dropdown list take Escape first, as their
///   editors define, and a press that leaves focus in the editor leaves the
///   edit open.
/// - **Rows and lifetime.** Rows are keyed, so sorting and same-key
///   replacement keep the editor and its draft. When the edited row leaves
///   the rows, by deletion or a [filter](TableController::filter), the edit
///   closes with its draft discarded and the body takes focus if the editor
///   had it; the selection is not pruned. Hiding or unmounting the table
///   closes the edit. Escape on the body cancels an open edit whose editor
///   does not hold focus, such as a disabled one, which keeps its draft
///   unsaved until then (the
///   [draft policy](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/text-drafts.md#draft-policy)).
/// - **Reports.** [`Table::on_edit_end`] reports each edit's end with a
///   [`CellEditEnd`]: the editor's own terminal completion, after the
///   editor's `on_modified` report, and each end the table performs itself
///   (body Escape, another edit beginning, the row leaving, a failed
///   editor callback, hiding), where the removed editor reports nothing.
///   Removing the table reports nothing.
///
/// Tab and configured Enter movement check [`TableItems::editable`] in display
/// order. When filtering hides rows the scan also calls [`TableItems::index_of`]
/// once per row it searches. Provide a fast lookup for large filtered tables
/// with few editable cells.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::{KeyAction, Viewport};
/// use std::rc::Rc;
/// struct Items(Rc<Vec<Signal<String>>>);
/// impl TableItems for Items {
///     fn len(&self) -> usize { self.0.len() }
///     fn key(&self, index: usize) -> Option<String> {
///         (index < self.0.len()).then(|| format!("item{index}"))
///     }
///     fn cell(&self, index: usize, _: &str) -> Option<Element> {
///         let name = self.0.get(index)?.get().ok()?;
///         Some(Element::new("name", Label::new(name)))
///     }
/// }
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(320.0, 200.0, 1.0)?)?;
/// let names = Rc::new(vec![ui.signal("Cable".to_owned()), ui.signal("Mouse".to_owned())]);
/// let state = TableController::new(
///     &ui,
///     ListSelection::new(&ui, SelectionMode::Single),
///     [TableColumn::new("name", "Name").editable(true)],
///     TableSource::new(Items(names.clone())),
/// )?;
/// let (rows, republish) = (names.clone(), state.clone());
/// // The row holds the editor, a text field of ControlHeight.
/// let theme = ui.theme();
/// let row = theme.metrics(theme.density()?)?.metric(MetricRole::ControlHeight);
/// let table = Table::new(&state, row)?.enter_advance(EnterAdvance::NextRow).cell_editor(move |edit| {
///     let index: usize = edit.row().trim_start_matches("item").parse().unwrap_or(0);
///     let (name, rows, republish) = (rows[index].clone(), rows.clone(), republish.clone());
///     Ok(Element::new(
///         "field",
///         TextField::new(name)
///             .session(edit.session())
///             // Show the saved name in the plain cell.
///             .on_save(move |_, _| republish.set_source(TableSource::new(Items(rows.clone())))),
///     ))
/// });
/// let root = ui.mount_tree(Element::new("table", table))?;
/// ui.flush(ui.now())?;
/// let body = ui.children(&root)?[0].clone();
/// ui.focus(&body)?;
/// state.selection().set_active(Some("item0".into()))?;
/// state.set_active_column(Some("name".into()))?;
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
/// ui.text_input("Laptop")?;
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// ui.key_input(KeyCode::Enter, KeyAction::Release)?;
/// ui.flush(ui.now())?;
/// assert_eq!(names[0].get()?, "Laptop");
/// assert_eq!(state.selection().active().get()?.as_deref(), Some("item1"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Table {
    resize_permission: Permission,
    reorder_permission: Permission,
    resize_allowed: bool,
    reorder_allowed: bool,
    resize_original: Option<(String, ColumnWidth, bool)>,
    /// The body until it becomes the table's child, so builders can still
    /// configure it.
    body: Option<VirtualList>,
    /// The editor callback until the mounted table installs it.
    cell_editor: Option<CellEditorFn>,
    /// The edit-end callback until the mounted table installs it.
    on_edit_end: Option<EditEndFn>,
    frozen_columns: usize,
    cell_ranges: bool,
    /// Whether cell content is a Tab stop, installed by the mounted table.
    cell_stops: bool,
    enter_advance: EnterAdvance,
    /// The mounted body, which a header press focuses so Escape reaches the
    /// header gesture; retained from the last update.
    body_id: Option<WidgetId>,
    state: TableController,
    on_sort: Option<SortHandler>,
    sort: Option<TableSort>,
    /// The controller's relayout count from the last update.
    relayout: u64,
    header: std::cell::Cell<f32>,
    titles: RefCell<Vec<Option<TextLayout>>>,
    /// What the shortened titles show.
    shortened: RefCell<Vec<String>>,
    gesture: Option<HeaderGesture>,
    rows: std::cell::Cell<usize>,
    /// The themed ResizeWidth from the last arrangement; hit testing and the
    /// cursor have no metric access, so it is retained beside the geometry.
    grip: std::cell::Cell<f32>,
    bar_extents: Cell<scrollbar::ScrollbarMetrics>,
    size: Cell<Size>,
    row: crate::RowHeight,
    /// The row height in the theme of the last layout, for the scrollbars,
    /// which have no metric access.
    row_height: Cell<f32>,
    activate: Rc<RefCell<Option<CellHandler>>>,
    row_press: Rc<RefCell<Option<crate::collections::virtual_list::RowHandler>>>,
    /// The body list forwards its selection changes here, observing them only
    /// once a callback is installed.
    on_selection: Rc<RefCell<Option<SelectionHandler>>>,
    observe_selection: Rc<crate::collections::virtual_list::SelectionGate>,
    /// The pointer rests over the scrollbar, presented as draggable.
    bar_hover: bool,
    /// Local pointer position; horizontal scrolling can move another header
    /// under a stationary pointer.
    header_hover: Option<Point>,
    /// The key of the column this table's drag session carries.
    dragging: Option<String>,
    /// Local x of the drag while it is over the table. The boundary is derived
    /// from it at paint and drop, so it follows the columns when they scroll
    /// under a still pointer.
    drop_x: Option<f32>,
    /// Logical pixels scrolled on each tick while a column drag rests near an
    /// edge: negative towards the first column.
    autoscroll: f32,
}
description_debug!(Table);

/// The payload of a column drag: the column's key. Private, so only a table
/// claims it, and only the table that started it.
struct DraggedColumn(String);
impl Table {
    /// Restricts header resizing, which still requires a resizable column.
    /// Default allowed; repeated restrictions combine through [`Permission::and`].
    /// Revocation cancels an active resize and restores its original fixed width
    /// or flex weight, including whether the width was a user preference. Ordinary
    /// Escape retains the dragged width as before. Bound changes are observed
    /// during update without polling; restoration invalidates layout. Describing
    /// the table again replaces the restriction with the new description's; a
    /// fixed denial there cancels like a revocation.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Label, ListSelection, Runtime, SelectionMode,
    ///     Table, TableColumn, TableController, TableItems, TableSource, Viewport};
    /// struct Rows;
    /// impl TableItems for Rows {
    ///     fn len(&self) -> usize { 1 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         (index == 0).then(|| "row".into())
    ///     }
    ///     fn cell(&self, _: usize, _: &str) -> Option<Element> {
    ///         Some(Element::new("value", Label::new("Editable width")))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(320.0, 160.0, 1.0)?)?;
    /// let can_resize = ui.signal(true);
    /// let state = TableController::new(&ui,
    ///     ListSelection::new(&ui, SelectionMode::Single),
    ///     [TableColumn::new("value", "Value").resizable(true)],
    ///     TableSource::new(Rows))?;
    /// ui.mount_tree(Element::new("table", Table::new(&state, 24.0)?
    ///     .resize_permission(can_resize.read_only())))?;
    /// ui.flush(ui.now())?;
    /// // Revocation also cancels an in-progress resize and restores its preference.
    /// can_resize.set(false)?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn resize_permission(mut self, permission: impl Into<Permission>) -> Self {
        self.resize_permission = self.resize_permission.and(permission);
        self
    }
    /// Restricts pointer and keyboard column movement, without making an
    /// immovable column movable. Default allowed; repeated restrictions combine
    /// through [`Permission::and`]. Revocation cancels an armed or active move
    /// before the order changes. Denied Alt-arrow column movement is ignored.
    /// Sorting and scrolling retain their own policy. Describing the table
    /// again replaces the restriction with the new description's; a fixed
    /// denial there cancels like a revocation.
    pub fn reorder_permission(mut self, permission: impl Into<Permission>) -> Self {
        self.reorder_permission = self.reorder_permission.and(permission);
        self
    }
    /// Creates a table over a controller with one row height: a fixed number
    /// of logical pixels, or a theme measurement the rows follow (see
    /// [`RowHeight`](crate::RowHeight)).
    ///
    /// A cell gives its content at most the row height, so
    /// choose it for the tallest content. Every single-line control, such as
    /// a button, a text field or a checkbox, measures at least the theme's
    /// ControlHeight, so a row with controls, or with an
    /// [editable](TableColumn::editable) column, is at least ControlHeight
    /// tall; text-only rows fit one line of body text with
    /// [`TextOverflow::Ellipsis`](crate::TextOverflow::Ellipsis); a larger
    /// control, such as a [`DragControl`](crate::DragControl), needs its own height.
    /// Development validation reports content taller than the row as
    /// [`ValidationCode::ExceedsFixedHeight`](crate::ValidationCode::ExceedsFixedHeight).
    ///
    /// A mounted table keeps the row height it was created with when
    /// described again. A fixed number stays the same across a density
    /// change, so an application that lets the user switch density either
    /// passes [`MetricRole::ControlHeight`](crate::MetricRole::ControlHeight), and the rows follow the
    /// density, or gives the table the height of the largest preset it
    /// offers: the largest ControlHeight over those
    /// [`Density`](crate::Density) values, 40 logical pixels for
    /// `Comfortable` with the default metrics.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::Density;
    ///
    /// struct Tasks;
    /// impl TableItems for Tasks {
    ///     fn len(&self) -> usize { 1 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         (index == 0).then(|| "task0".to_owned())
    ///     }
    ///     fn cell(&self, _: usize, _: &str) -> Option<Element> {
    ///         Some(Element::new("done", Checkbox::controlled(false, "Done", |_, _| Ok(()))))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let controller = TableController::new(
    ///     &ui,
    ///     ListSelection::new(&ui, SelectionMode::Single),
    ///     [TableColumn::new("done", "Done")],
    ///     TableSource::new(Tasks),
    /// )?;
    /// // The row holds the checkbox at the density in effect.
    /// let theme = ui.theme();
    /// let row = theme.metrics(theme.density()?)?.metric(MetricRole::ControlHeight);
    /// // At every density the application offers, the largest preset's.
    /// let mut largest = 0.0_f32;
    /// for density in [Density::Compact, Density::Standard, Density::Comfortable] {
    ///     largest = largest.max(theme.metrics(density)?.metric(MetricRole::ControlHeight));
    /// }
    /// assert!(largest >= row);
    /// ui.mount_tree(Element::new("tasks", Table::new(&controller, row)?))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`](crate::GeometryError::NonFinite)
    /// for a row height that is not finite,
    /// [`GeometryError::Negative`](crate::GeometryError::Negative) for a
    /// negative one and [`GeometryError::Empty`](crate::GeometryError::Empty)
    /// for zero.
    pub fn new(
        controller: &TableController,
        row_height: impl Into<crate::RowHeight>,
    ) -> Result<Self, crate::GeometryError> {
        let row_height = row_height.into();
        let activate: Rc<RefCell<Option<CellHandler>>> = Rc::new(RefCell::new(None));
        let row_press: Rc<RefCell<Option<crate::collections::virtual_list::RowHandler>>> =
            Rc::default();
        let press = row_press.clone();
        let (handler, column) = (activate.clone(), controller.active_column());
        let on_selection: Rc<RefCell<Option<SelectionHandler>>> = Rc::new(RefCell::new(None));
        let selection_handler = on_selection.clone();
        let observe_selection = Rc::new(crate::collections::virtual_list::SelectionGate::default());
        let (editor, typed) = (controller.clone(), controller.clone());
        Ok(Self {
            resize_permission: Permission::allowed(),
            reorder_permission: Permission::allowed(),
            resize_allowed: true,
            reorder_allowed: true,
            resize_original: None,
            body_id: None,
            cell_editor: None,
            on_edit_end: None,
            frozen_columns: 0,
            cell_ranges: false,
            cell_stops: true,
            enter_advance: EnterAdvance::default(),
            body: Some(
                VirtualList::new(controller.0.items.read_only(), row_height)?
                    .selection(controller.selection())
                    .controller(controller.0.reveal.clone())
                    // The row outlines the active cell instead, once there is one.
                    .outline_without(controller.active_column())
                    // The table's horizontal bar crosses the rows' bar.
                    .crossing_bar({
                        let shared = controller.0.shared.clone();
                        move || shared.maximum_offset() > 0.0
                    })
                    .keep_mounted(controller.0.shared.editing.row.read_only())
                    // The callbacks forward to the table's, which follow a
                    // re-description of the table.
                    .owned_callbacks()
                    .on_selection_change_gated(observe_selection.clone(), move |cx, change| {
                        match selection_handler.borrow_mut().as_mut() {
                            Some(handler) => handler(cx, change),
                            None => Ok(()),
                        }
                    })
                    .on_row_press(move |cx, row| match press.borrow_mut().as_mut() {
                        Some(handler) => handler(cx, row),
                        None => Ok(()),
                    })
                    .on_activate(move |cx, row| {
                        let column = column.get()?;
                        // Enter on an editable cell edits it with its value selected.
                        if let Some(column) = &column
                            && editor.begin_edit(cx, row, column, crate::EditorStart::SelectAll)?
                        {
                            return Ok(());
                        }
                        match handler.borrow_mut().as_mut() {
                            Some(handler) => handler(cx, row, column.as_deref()),
                            None => Ok(()),
                        }
                    })
                    .on_text_input(move |cx, text| {
                        // Typed text begins an edit of the active cell; Space selects.
                        if text.trim().is_empty() {
                            return Ok(());
                        }
                        let row = typed.0.selection.active().get()?;
                        let column = typed.0.shared.active_column.get()?;
                        if let (Some(row), Some(column)) = (row, column) {
                            typed.begin_edit(
                                cx,
                                &row,
                                &column,
                                crate::EditorStart::Typed(text.to_owned()),
                            )?;
                        }
                        Ok(())
                    }),
            ),
            state: controller.clone(),
            on_sort: None,
            sort: None,
            relayout: 0,
            header: std::cell::Cell::new(0.0),
            titles: RefCell::new(Vec::new()),
            shortened: RefCell::default(),
            gesture: None,
            bar_hover: false,
            header_hover: None,
            rows: std::cell::Cell::new(0),
            grip: std::cell::Cell::new(0.0),
            bar_extents: Cell::new(scrollbar::ScrollbarMetrics::STANDARD),
            size: Cell::new(Size::ZERO),
            row: row_height,
            row_height: Cell::new(row_height.initial()),
            activate,
            row_press,
            on_selection,
            observe_selection,
            dragging: None,
            drop_x: None,
            autoscroll: 0.0,
        })
    }
    /// Runs after a sortable header set the sort indication.
    /// Use [`TableSort::apply`] to apply the direction to comparisons and
    /// publish the sorted rows with [`TableController::set_source`]. Failures propagate through
    /// input routing.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_sort(
        mut self,
        sort: impl FnMut(&mut EventContext, &TableSort) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_sort = Some(Box::new(sort));
        self
    }
    /// Reports each primary press reaching a body row with its stable key,
    /// including repeated presses. Headers and cells that consume the press
    /// are excluded. [`VirtualList::on_row_press`] defines timing and error
    /// behavior. Enter and double-click editing keep their usual behavior.
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    pub fn on_row_press(
        self,
        press: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        *self.row_press.borrow_mut() = Some(Box::new(press));
        self
    }

    /// Runs when Enter is pressed on the active row: receives the row's key and
    /// the active column's key, or `None` while no column is active. This is
    /// where an application opens an editor for the cell. Failures propagate
    /// through input routing.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_activate(
        self,
        activate: impl FnMut(&mut EventContext, &str, Option<&str>) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        *self.activate.borrow_mut() = Some(Box::new(activate));
        self
    }
    /// Reports every change of the table's [`ListSelection`](crate::ListSelection) after it took
    /// effect, as [`VirtualList::on_selection_change`] does for a list: a click
    /// or a key on a row is [`ChangeOrigin::User`](crate::ChangeOrigin::User),
    /// and a write through the selection or the [`TableController`] is
    /// [`ChangeOrigin::Application`](crate::ChangeOrigin::Application). The
    /// callback runs on the table's body list, so [`EventContext::id`] names
    /// the body. Describing the table again replaces or removes it, as for a
    /// list.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    pub fn on_selection_change(
        self,
        on_change: impl FnMut(
            &mut EventContext,
            &crate::ListSelectionChange,
        ) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        *self.on_selection.borrow_mut() = Some(Box::new(on_change));
        self.observe_selection.set(true);
        self
    }
    /// Edits cells of [editable](TableColumn::editable) columns in place:
    /// `editor` builds the editor for one cell when an edit of it begins,
    /// and the table hosts it in the cell and follows how the edit ends.
    /// See [cell editing](Table#cell-editing) for when edits begin, end and
    /// move, and [`CellEdit`] for what the callback receives. The editor
    /// must be a session editor that takes focus, built with
    /// [`CellEdit::session`]; parameter-bound editors ignore sessions and
    /// are not cell editors.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    ///
    /// The callback runs once per edit, in the update of the cell's host:
    /// its error fails that flush, is not retried, and closes the edit with
    /// the body keeping focus. A later call replaces an earlier one on the
    /// same description. Describing the table again replaces or removes the
    /// callback for the edits that begin afterwards; an open edit keeps the
    /// editor it built.
    pub fn cell_editor(
        mut self,
        editor: impl FnMut(&mut CellEdit<'_>) -> Result<Element, RuntimeError> + 'static,
    ) -> Self {
        self.cell_editor = Some(Box::new(editor));
        self
    }
    /// Calls `ended` once for each cell edit that ends, however it ended,
    /// after the editor's own reports: a terminal completion the editor
    /// reported ([`CellEditEndReason::Completed`]), and each edit the table
    /// ends itself, which removes the editor without a report of its own:
    /// Escape on the body while the editor does not hold focus, another edit
    /// beginning, the edited row leaving the rows by deletion or a filter, a
    /// failed [cell editor](Self::cell_editor) and the table hiding.
    /// [`CellEditEnd`] names the cell and the [`CellEditEndReason`].
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    ///
    /// This is where an application clears what it tracks per edit, such as
    /// the unsaved count a cell editor's `on_modified` feeds: the callback
    /// runs in an event phase and may write signals, including
    /// [`FieldHandle::set_modified`](crate::FieldHandle::set_modified),
    /// which the cell editor callback cannot, since it runs in an update.
    /// Each end is one notification request of its own, so ends keep their
    /// place in the order of every component's notifications; an end can
    /// therefore arrive after a later edit's cell editor callback ran, as
    /// for a replacement begun from F2. A hidden table in a visible window is
    /// still delivered to; a hidden native window holds the reports until it
    /// is shown. The callback's error is returned from the flush that
    /// delivered it; that end is not reported again, and the others still
    /// are.
    ///
    /// The callback's [`EventContext`] is that of an invisible child of the
    /// table that delivers the reports, so [`EventContext::id`] names that
    /// child and [`EventContext::request_focus`] does not focus the table's
    /// body. Removing the table reports nothing, as for any removed
    /// component, and drops ends not yet delivered. Describing the table
    /// again with another callback replaces it, and ends not yet delivered
    /// go to the new one; describing it without one removes it and discards
    /// them. Ends recorded while no callback is installed are never reported.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    ///
    /// # fn example(table: Table, drafts: FieldHandle) -> Table {
    /// table.on_edit_end(move |_, end| {
    ///     match end.reason() {
    ///         CellEditEndReason::Completed(EditorCompletion {
    ///             trigger: EditorTrigger::Tab { direction: FocusDirection::Backward },
    ///             outcome: EditorOutcome::Saved,
    ///             ..
    ///         }) => { /* saved, moving back */ }
    ///         CellEditEndReason::Hidden | CellEditEndReason::RowLeft => {}
    ///         _ => {}
    ///     }
    ///     drafts.set_modified(false).map(|_| ())
    /// })
    /// # }
    /// ```
    pub fn on_edit_end(
        mut self,
        ended: impl FnMut(&mut EventContext, &CellEditEnd) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_edit_end = Some(Box::new(ended));
        self
    }
    /// Enables rectangular selection by primary drag, Shift-click or Shift
    /// with the arrow keys. Off by default. Like [`Self::frozen_columns`],
    /// this setting belongs to the mount and a same-key description keeps it.
    ///
    /// Plain navigation starts a new rectangle. Extension moves the active
    /// cell and keeps the anchor. In multiple selection it leaves the selected
    /// row keys alone. Control-click toggles rows and Control navigation
    /// leaves the rectangle untouched. Escape clears the rectangle if no
    /// child, edit or header gesture handles it first. A drag scrolls near the viewport
    /// edges and stops on release, focus loss or hiding.
    /// See [`TableController::cell_range`] for the observable corners and
    /// when they are cleared. Editing still operates on one cell.
    pub fn cell_ranges(mut self, enabled: bool) -> Self {
        self.cell_ranges = enabled;
        self
    }

    /// Keeps up to `count` leading columns in place during horizontal scrolling.
    /// The default is zero. Set before mounting. As with [`Self::cell_tab_stops`],
    /// a same-key description keeps the original setting.
    ///
    /// Freezing follows display positions, including after column moves or
    /// workspace restoration. Use [`TableColumn::movable`] to control which
    /// keys may move. At least one column stays outside the prefix. Layout
    /// releases trailing frozen positions until at least [`TableColumn::MIN_WIDTH`]
    /// logical pixels remain available, and restores them as space returns.
    /// A table narrower than that scrolls all columns. Widths and permissions
    /// are unchanged. The horizontal bar covers only the scrolling region.
    pub fn frozen_columns(mut self, count: usize) -> Self {
        self.frozen_columns = count;
        self
    }

    /// Chooses where Enter goes after an editor reports a saved or unchanged
    /// value. Defaults to [`EnterAdvance::Stay`]. The latest description at
    /// completion applies, including to an open edit.
    ///
    /// Movement starts at the edited key in the displayed order after save
    /// callbacks. It skips ineligible cells, selects the new editor's contents
    /// and never wraps past the table ends. Without a destination the edited
    /// cell stays active and the body regains focus. A removed row or lost
    /// editor focus prevents advance. Tab, choices and refused edits keep their
    /// usual behavior. See [`Table`] for an example and lookup costs.
    pub fn enter_advance(mut self, advance: EnterAdvance) -> Self {
        self.enter_advance = advance;
        self
    }

    /// Whether interactive content inside cells, such as a checkbox, is a
    /// stop of Tab traversal; true by default. With false the body is the
    /// table's one Tab stop ([`VirtualList::item_tab_stops`]): F2 on an
    /// active cell that is not edited in place moves focus into its content,
    /// and Escape that the content leaves unhandled returns focus to the
    /// body. Pointer presses still reach the content. Set before the table
    /// mounts; a later description keeps the first choice.
    pub fn cell_tab_stops(mut self, stops: bool) -> Self {
        self.cell_stops = stops;
        self.body = self.body.take().map(|body| body.item_tab_stops(stops));
        self
    }
    /// F2 and Escape for cell editing, after a header gesture's Escape: F2
    /// edits the active cell with the caret at the end, or enters its resting
    /// content when cells are not Tab stops; Escape cancels an open edit
    /// whose editor does not hold focus.
    fn edit_key(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        control: KeyCode,
        keys: &KeyboardState,
    ) -> Result<Option<InputOutcome>, RuntimeError> {
        if event.transition != KeyTransition::Pressed
            || keys.chord_modifiers(event) != crate::Modifiers::default()
        {
            return Ok(None);
        }
        let editing = &self.state.0.shared.editing;
        match control {
            KeyCode::F2 => {
                let row = self.state.0.selection.active().get()?;
                let column = self.state.0.shared.active_column.get()?;
                let (Some(row), Some(column)) = (row, column) else {
                    return Ok(None);
                };
                if self
                    .state
                    .begin_edit(cx, &row, &column, crate::EditorStart::CaretAtEnd)?
                {
                    return Ok(Some(InputOutcome::Handled));
                }
                if editing.cell_stops.get() {
                    return Ok(None);
                }
                let cell = editing
                    .active_cells
                    .borrow()
                    .iter()
                    .find(|(key, _)| *key == column)
                    .map(|(_, id)| id.clone());
                match cell {
                    Some(cell) => {
                        cx.request_focus_within(&cell)?;
                        Ok(Some(InputOutcome::Handled))
                    }
                    None => Ok(None),
                }
            }
            KeyCode::Escape if self.gesture.is_none() => Ok(self
                .state
                .cancel_unfocused()?
                .then_some(InputOutcome::Handled)),
            _ => Ok(None),
        }
    }
    /// Moves the keyboard focus to the body, where a press on a cell puts it, so
    /// the Escape that ends a header gesture reaches the header by bubbling
    /// from the body wherever the focus was before.
    fn focus_body(&self, cx: &EventContext) -> Result<(), RuntimeError> {
        match &self.body_id {
            Some(body) => cx.request_focus_for(body),
            None => Ok(()),
        }
    }
    // The horizontal bar: track, thumb and maximum offset. It reserves the far
    // end when the rows overflow too, so it never crosses the body's own bar.
    fn set_bar_hover(&mut self, cx: &mut EventContext, hover: bool) {
        if self.bar_hover != hover {
            self.bar_hover = hover;
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn set_header_hover(&mut self, cx: &mut EventContext, hover: Option<Point>) {
        if self.header_hover != hover {
            self.header_hover = hover;
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn header_target(&self, point: Point) -> Option<(usize, bool)> {
        (point.y() >= 0.0 && point.y() < self.header.get()).then_some(())?;
        self.edge_at(point.x(), self.grip.get())
            .map(|index| (index, true))
            .or_else(|| {
                let index = self.column_at(point.x())?;
                (self.state.0.shared.columns.borrow()[index].sortable
                    || self.reorder_allowed && self.state.0.shared.columns.borrow()[index].movable)
                    .then_some((index, false))
            })
    }
    /// Keeps the row height the body list accepts: an invalid measurement
    /// fails the body's layout and leaves the last valid height here too.
    fn follow_row_height(&self, height: f32) {
        if height.is_finite() && height > 0.0 {
            self.row_height.set(height);
        }
    }
    fn bar(&self) -> Result<scrollbar::ScrollbarGeometry, crate::GeometryError> {
        let shared = &self.state.0.shared;
        let size = self.size.get();
        let extents = self.bar_extents.get();
        let body = (size.height() - self.header.get()).max(0.0);
        let crossing = self.rows.get() as f32 * self.row_height.get() > body;
        scrollbar::geometry(
            extents,
            Rect::new(
                shared.split.get(),
                0.,
                size.width() - shared.split.get(),
                size.height(),
            )?,
            false,
            shared.total.get() - shared.split.get(),
            shared.offset.get(),
            if crossing { extents.lane } else { 0.0 },
        )
    }
    fn overflows(&self) -> bool {
        self.state.0.shared.maximum_offset() > 0.0
    }
    fn scroll(&self, cx: &mut EventContext, offset: f32) -> Result<bool, RuntimeError> {
        let changed = self.state.0.shared.scroll_to(offset)?;
        if changed {
            cx.invalidate(Invalidation::Paint);
        }
        Ok(changed)
    }
    fn drag_bar(
        &self,
        cx: &mut EventContext,
        point: Point,
        grab: crate::ScrollbarGrab,
    ) -> Result<(), RuntimeError> {
        let bar = self.bar()?;
        if let Some(next) = bar
            .offset_for_pointer(point, grab)
            .map(|offset| offset as f32)
        {
            self.scroll(cx, next)?;
        }
        Ok(())
    }
    // Left and Right: from no column to the first or last, then one at a time.
    fn move_column(
        &self,
        cx: &mut EventContext,
        right: bool,
        extend: bool,
    ) -> Result<(), RuntimeError> {
        let shared = &self.state.0.shared;
        let count = shared.columns.borrow().len();
        let current = shared
            .active_column
            .get()?
            .and_then(|key| shared.column_index(&key));
        let next = match (current, right) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(column), true) => (column + 1).min(count - 1),
            (Some(column), false) => column.saturating_sub(1),
        };

        if self.cell_ranges
            && let Some(row) = shared.selection.active().get()?
            && let Some(index) = self.state.range_row(&row)?
        {
            self.state.select_cell(index, next, extend)?;
        } else {
            let key = shared.columns.borrow()[next].key.clone();
            shared.active_column.set_changed(Some(key))?;
        }
        if shared.reveal_column(next)? {
            cx.invalidate(Invalidation::Paint);
        }
        Ok(())
    }
    // The column whose trailing edge is within the resize grip of `x`, a
    // position in the table's own coordinates.
    fn edge_at(&self, x: f32, grip: f32) -> Option<usize> {
        let shared = &self.state.0.shared;
        let columns = shared.columns.borrow();
        shared
            .resolved
            .borrow()
            .iter()
            .enumerate()
            .find(|(index, (start, width))| {
                let edge = shared.screen_x(*index, *start) + width;
                let visible = *index < shared.frozen.get()
                    || shared.split.get() == 0.
                    || (edge > shared.split.get() && x >= shared.split.get());
                visible
                    && self.resize_allowed
                    && columns[*index].resizable
                    && (x - edge).abs() <= grip / 2.
            })
            .map(|(index, _)| index)
    }
    fn column_at(&self, x: f32) -> Option<usize> {
        self.state.0.shared.column_at(x)
    }
    // Moves a column to a boundary and rebuilds the rows in the new order.
    fn move_column_to(
        &self,
        cx: &mut EventContext,
        column: usize,
        boundary: usize,
    ) -> Result<bool, RuntimeError> {
        if !self.state.0.shared.move_to(column, boundary)? {
            return Ok(false);
        }
        self.state.republish()?;
        cx.invalidate(Invalidation::Layout);
        Ok(true)
    }
    // Alt with Left or Right: the active cell's column one place, within its run.
    fn move_active_column(&self, cx: &mut EventContext, right: bool) -> Result<(), RuntimeError> {
        let shared = &self.state.0.shared;
        let Some(column) = shared
            .active_column
            .get()?
            .and_then(|key| shared.column_index(&key))
        else {
            return Ok(());
        };
        let boundary = if right {
            column + 2
        } else {
            match column.checked_sub(1) {
                Some(boundary) => boundary,
                None => return Ok(()),
            }
        };
        if self.move_column_to(cx, column, boundary)? {
            let moved = if right { column + 1 } else { column - 1 };
            if shared.reveal_column(moved)? {
                cx.invalidate(Invalidation::Paint);
            }
        }
        Ok(())
    }
    // Where the dragged column would go for the drag's current position.
    fn drop_boundary(&self) -> Option<(usize, usize)> {
        let shared = &self.state.0.shared;
        let column = shared.column_index(self.dragging.as_deref()?)?;
        let x = shared.content_x(self.drop_x?);
        Some((column, shared.boundary_near(column, x)?))
    }
    fn end_drop_indication(&mut self, cx: &mut EventContext) {
        if self.drop_x.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
        if std::mem::take(&mut self.autoscroll) != 0.0 {
            cx.cancel_timer();
        }
    }
    // The column order a workspace entry asks for, resolved against the current
    // columns: the listed ones take the slots the listed ones hold now, in the
    // saved order, and columns added since keep theirs. Without an order, the
    // order the application described.
    fn restored_order(
        &self,
        state: &crate::ViewState,
    ) -> Result<Vec<String>, crate::RestoreRejection> {
        use crate::RestoreRejection;
        let shared = &self.state.0.shared;
        let current: Vec<String> = shared
            .columns
            .borrow()
            .iter()
            .map(|column| column.key.clone())
            .collect();
        let validate = |candidate: Vec<String>| {
            for (index, key) in current.iter().enumerate() {
                let next = candidate
                    .iter()
                    .position(|other| other == key)
                    .ok_or_else(|| RestoreRejection::OutOfRange(key.clone()))?;
                let allowed = shared
                    .movable_run(index)
                    .map_or(next == index, |(first, last)| {
                        (first..=last).contains(&next)
                    });
                if !allowed {
                    return Err(RestoreRejection::OutOfRange(key.clone()));
                }
            }
            Ok(candidate)
        };
        let Some(order) = state.get("order") else {
            let mut described: Vec<String> = shared
                .described
                .iter()
                .filter(|key| current.contains(key))
                .cloned()
                .collect();
            described.extend(
                current
                    .iter()
                    .filter(|key| !described.contains(key))
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            return validate(described);
        };
        let order = order
            .as_map()
            .ok_or_else(|| RestoreRejection::Value("order".to_owned()))?;
        let mut listed = Vec::with_capacity(order.len());
        for (key, position) in order {
            if !current.contains(key) {
                return Err(RestoreRejection::Unresolved(key.clone()));
            }
            let position = position
                .as_integer()
                .ok_or_else(|| RestoreRejection::Value("order".to_owned()))?;
            // Capture writes the positions 0..n of every column it lists, so
            // the listed positions must be exactly such a permutation; any
            // other numbers would be renumbered on the next capture.
            let listed_positions = order.len() as i64;
            if !(0..listed_positions).contains(&position)
                || listed.iter().any(|(other, _)| *other == position)
            {
                return Err(RestoreRejection::OutOfRange(key.clone()));
            }
            listed.push((position, key.clone()));
        }
        listed.sort();
        let mut saved = listed.into_iter().map(|(_, key)| key);
        validate(
            current
                .iter()
                .map(|key| {
                    if order.contains_key(key) {
                        saved.next().unwrap_or_else(|| key.clone())
                    } else {
                        key.clone()
                    }
                })
                .collect(),
        )
    }
    // Sets the sort indication and asks the application to sort, as a header
    // press and the keyboard both do.
    fn request_sort(
        &mut self,
        cx: &mut EventContext,
        column: String,
        direction: SortDirection,
    ) -> Result<(), RuntimeError> {
        let sort = TableSort { column, direction };
        self.state.set_sort(Some(sort.clone()))?;
        if let Some(handler) = &mut self.on_sort {
            handler(cx, &sort)?;
        }
        Ok(())
    }
    fn resize(&self, cx: &mut EventContext, column: usize, width: f32) -> Result<(), RuntimeError> {
        let shared = &self.state.0.shared;
        {
            let mut columns = shared.columns.borrow_mut();
            let next = ColumnWidth::Fixed(width.max(columns[column].minimum));
            // A repeated position changes nothing. The runtime may deliver the
            // same pointer position again after a layout change, and answering
            // that with another layout change would never settle.
            if columns[column].width == next {
                return Ok(());
            }
            columns[column].width = next;
            shared
                .user_sized
                .borrow_mut()
                .insert(columns[column].key.clone());
        }
        let revision = shared.revision.get()?;
        shared.revision.set(revision.wrapping_add(1))?;
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
}
#[cfg(test)]
mod tests;
