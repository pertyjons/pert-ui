//! In-place cell editing: the edit a table keeps open, the host component in
//! the edited cell and the rules that begin, end and move an edit.
use super::{columns::EnterAdvance, columns_state::Shared, controller::TableController};
use crate::{
    ArrangeContext, Component, EditorCompletion, EditorOutcome, EditorSession, EditorStart,
    EditorTrigger, Element, EventContext, ListItems, Notifier, RuntimeError, Signal, Size,
    UpdateContext, WidgetId, shared::change_queue::ChangeQueue,
};
use std::{
    cell::{Cell, RefCell, RefMut},
    rc::Rc,
};

pub(super) type CellEditorFn = Box<dyn FnMut(&mut CellEdit<'_>) -> Result<Element, RuntimeError>>;
pub(super) type EditEndFn =
    Box<dyn FnMut(&mut EventContext, &CellEditEnd) -> Result<(), RuntimeError>>;

/// The key of the host component in an edited cell.
pub(super) const HOST_KEY: &str = "cell editor";
/// The key of the invisible child that delivers edit ends.
pub(super) const REPORTER_KEY: &str = "edit end reporter";

/// One ended cell edit, as [`Table::on_edit_end`](super::Table::on_edit_end)
/// reports it: which cell, and how the edit ended.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CellEditEnd {
    row: String,
    column: String,
    reason: CellEditEndReason,
}
impl CellEditEnd {
    /// The edited row's key.
    #[must_use]
    pub fn row(&self) -> &str {
        &self.row
    }
    /// The edited column's key.
    #[must_use]
    pub fn column(&self) -> &str {
        &self.column
    }
    /// How the edit ended.
    #[must_use]
    pub fn reason(&self) -> CellEditEndReason {
        self.reason
    }
}

/// How a cell edit ended. See [`CellEditEnd`].
///
/// [`Self::Completed`] is the editor's own terminal report; the other
/// reasons are edits the table ended itself, removing the editor, which then
/// reports nothing of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CellEditEndReason {
    /// The editor reported a terminal completion: a save, an unchanged
    /// confirmation, Escape or focus leaving with a terminal outcome.
    Completed(EditorCompletion),
    /// Escape on the table's body ended an edit whose editor did not hold
    /// focus, such as a disabled one.
    Cancelled,
    /// Another edit began, discarding this one's draft.
    Replaced,
    /// The edited row left the rows, by deletion or a
    /// [filter](super::TableController::filter).
    RowLeft,
    /// The [cell editor callback](super::Table::cell_editor) failed.
    Failed,
    /// The table was hidden.
    Hidden,
}

/// The ends the table records for [`Table::on_edit_end`](super::Table::on_edit_end):
/// one per notification request of the reporter child.
#[derive(Default)]
pub(super) struct EditEnds {
    /// The application's callback, taken out while it runs.
    callback: RefCell<Option<EditEndFn>>,
    /// Whether a callback is installed; ends recorded without one are dropped.
    installed: Cell<bool>,
    /// Connected by the reporter child's update.
    queue: RefCell<ChangeQueue<CellEditEnd>>,
}
impl EditEnds {
    /// Installs a description's callback: a new one replaces the current
    /// one, which keeps the payloads not yet delivered; none removes it and
    /// discards them.
    pub(super) fn describe(&self, callback: Option<EditEndFn>) {
        self.installed.set(callback.is_some());
        if callback.is_none() {
            self.queue.borrow_mut().forget();
        }
        self.callback.replace(callback);
    }
    /// Forgets everything on unmount.
    pub(super) fn clear(&self) {
        self.describe(None);
        self.queue.take();
    }
    /// Records an ended edit, from any phase.
    fn record(&self, row: &str, column: &str, reason: CellEditEndReason) {
        if self.installed.get() {
            self.queue.borrow_mut().record(CellEditEnd {
                row: row.to_owned(),
                column: column.to_owned(),
                reason,
            });
        }
    }
    /// Delivers the end the oldest request was made for.
    fn deliver(&self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let Some(end) = self.queue.borrow_mut().take() else {
            return Ok(());
        };
        let Some(mut callback) = self.callback.take() else {
            return Ok(());
        };
        let result = callback(cx, &end);
        // The callback may have removed or replaced itself.
        let mut slot = self.callback.borrow_mut();
        if slot.is_none() && self.installed.get() {
            *slot = Some(callback);
        }
        result
    }
}

/// One cell edit as the editor callback of [`Table::cell_editor`](super::Table::cell_editor)
/// sees it: which cell, how the edit began, the session to pass to the
/// editor, and the state owner for the editor's signals.
///
/// The callback runs once per edit, from the update of the component the
/// table puts in the edited cell. Signals created through [`Self::owner`]
/// are ordinary signals of the runtime: the editor's handles to them go when
/// the edit closes and its editor unmounts, while clones the application
/// keeps elsewhere live on as any signal does.
#[non_exhaustive]
pub struct CellEdit<'a> {
    row: &'a str,
    column: &'a str,
    start: &'a EditorStart,
    session: &'a EditorSession,
    owner: &'a mut UpdateContext,
}

/// Shows the cell and how the edit began, not the session or the state owner.
impl std::fmt::Debug for CellEdit<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellEdit")
            .field("row", &self.row)
            .field("column", &self.column)
            .field("start", self.start)
            .finish_non_exhaustive()
    }
}
impl CellEdit<'_> {
    /// The edited row's key.
    #[must_use]
    pub fn row(&self) -> &str {
        self.row
    }
    /// The edited column's key.
    #[must_use]
    pub fn column(&self) -> &str {
        self.column
    }
    /// How the edit began: [`EditorStart::SelectAll`] from Enter or Tab,
    /// [`EditorStart::CaretAtEnd`] from F2 or a double-click, and
    /// [`EditorStart::Typed`] from text typed on the cell. The editor applies
    /// it through its session; a [`Select`](crate::Select) ignores it.
    #[must_use]
    pub fn start(&self) -> &EditorStart {
        self.start
    }
    /// The edit's session: pass it to the editor's `session` builder, such as
    /// [`TextField::session`](crate::TextField::session), so the table learns
    /// how the edit ended.
    #[must_use]
    pub fn session(&self) -> &EditorSession {
        self.session
    }
    /// The state owner for the editor's signals and choice controls: the
    /// update context of the component hosting the editor. See the type's
    /// documentation for how long the signals live.
    pub fn owner(&mut self) -> &mut UpdateContext {
        self.owner
    }
}

/// The open edit, which the table owns rather than the cell.
pub(super) struct OpenEdit {
    serial: u64,
    pub(super) row: String,
    pub(super) column: String,
    start: EditorStart,
    session: EditorSession,
    /// The host in the edited cell, once it has updated.
    host: Option<WidgetId>,
    /// Whether keyboard focus is in the editor.
    focused: bool,
    /// The editor callback failed: the edit closes at the table's delivery.
    failed: bool,
}

/// The table's editing state, shared by the table, its rows and the host.
pub(crate) struct Editing {
    pub(super) editor: RefCell<Option<CellEditorFn>>,
    pub(super) open: RefCell<Option<OpenEdit>>,
    serial: Cell<u64>,
    /// The edited row's key, which the body keeps mounted.
    pub(super) row: Signal<Option<String>>,
    /// The mounted table's notifier, which sessions report through.
    pub(super) notifier: RefCell<Option<Notifier>>,
    /// An edit a row asked for (a double-click), begun at the table's delivery.
    pub(super) pending: RefCell<Option<(String, String, EditorStart)>>,
    /// The mounted body, which takes focus when an edit ends.
    pub(super) body: RefCell<Option<WidgetId>>,
    /// Whether cell content is a Tab stop ([`Table::cell_tab_stops`](super::Table::cell_tab_stops)).
    pub(super) cell_stops: Cell<bool>,
    /// The cells of the active row, by column key, for F2 into resting content.
    pub(super) active_cells: RefCell<Vec<(String, WidgetId)>>,
    /// An edit closed where the rows could not be published again (hiding);
    /// the table's next delivery publishes them.
    pub(super) stale: Cell<bool>,
    /// The ends reported to `on_edit_end`.
    pub(super) ends: EditEnds,
}
impl Editing {
    pub(super) fn new(ui: &impl crate::StateOwner) -> Self {
        Self {
            editor: RefCell::new(None),
            open: RefCell::new(None),
            serial: Cell::new(0),
            row: ui.signal(None),
            notifier: RefCell::new(None),
            pending: RefCell::new(None),
            body: RefCell::new(None),
            cell_stops: Cell::new(true),
            active_cells: RefCell::new(Vec::new()),
            stale: Cell::new(false),
            ends: EditEnds::default(),
        }
    }
    /// The host for the cell of `row` and `column` while it is edited.
    pub(super) fn host(shared: &Rc<Shared>, row: &str, column: &str) -> Option<Element> {
        let open = shared.editing.open.borrow();
        let open = open
            .as_ref()
            .filter(|open| open.row == row && open.column == column)?;
        Some(
            Element::new(
                HOST_KEY,
                EditHost {
                    shared: shared.clone(),
                    serial: open.serial,
                    built: false,
                    child: None,
                    focus_requested: false,
                    notifier: None,
                },
            )
            .structural(),
        )
    }
    /// Asks the table to begin an edit at its next delivery.
    pub(super) fn request(&self, row: String, column: String, start: EditorStart) {
        *self.pending.borrow_mut() = Some((row, column, start));
        self.request_delivery();
    }
    /// Asks the table for the event phase in which edits begin and end.
    pub(super) fn request_delivery(&self) {
        if let Some(notifier) = &*self.notifier.borrow() {
            notifier.request();
        }
    }
    /// Closes the open edit without publishing the rows, where signal writes
    /// are not allowed (hiding, unmounting): the host drops its editor and
    /// the table's next delivery restores the plain cell. Hiding reports the
    /// end; unmounting, the application's own act, reports nothing.
    pub(super) fn close_quietly(&self, report: bool) {
        if let Some(open) = self.open.borrow_mut().take() {
            open.session.end();
            if report {
                self.ends
                    .record(&open.row, &open.column, CellEditEndReason::Hidden);
            }
            self.row.publish_lifecycle(None);
            self.stale.set(true);
            self.request_delivery();
        }
    }
    /// Whether an edit is open whose editor does not hold focus.
    pub(super) fn open_unfocused(&self) -> bool {
        self.open
            .borrow()
            .as_ref()
            .is_some_and(|open| !open.focused)
    }
    /// Whether an edit is open on a row the published rows no longer hold.
    pub(super) fn row_gone(&self, items: &dyn ListItems) -> bool {
        self.open
            .borrow()
            .as_ref()
            .is_some_and(|open| open.failed || items.index_of(&open.row).is_none())
    }
}

impl TableController {
    /// Whether the cell of `row` and `column` can be edited now: the table has
    /// an editor, the column is editable, and the source says the cell is.
    pub(super) fn editable_cell(&self, row: &str, column: &str) -> bool {
        let shared = &self.0.shared;
        if shared.editing.editor.borrow().is_none()
            || !shared
                .columns
                .borrow()
                .iter()
                .any(|candidate| candidate.key == column && candidate.editable)
        {
            return false;
        }
        let source = self.0.source.borrow();
        source
            .0
            .index_of(row)
            .is_some_and(|index| source.0.editable(index, column))
    }
    /// Begins an edit of an eligible cell, making it active; returns whether
    /// the cell was eligible. The cell whose edit is open focuses its editor
    /// again; any other open edit closes first, its draft discarded.
    pub(super) fn begin_edit(
        &self,
        cx: &EventContext,
        row: &str,
        column: &str,
        start: EditorStart,
    ) -> Result<bool, RuntimeError> {
        // The open edit's cell focuses its editor again whatever the source
        // now says: eligibility governs new edits, not the open one.
        let editing = &self.0.shared.editing;
        if let Some(open) = editing
            .open
            .borrow()
            .as_ref()
            .filter(|open| open.row == row && open.column == column && !open.failed)
        {
            self.show_cell(row, column)?;
            if let Some(host) = &open.host {
                cx.request_focus_within(host)?;
            }
            return Ok(true);
        }
        if !self.editable_cell(row, column) {
            return Ok(false);
        }
        let Some(notifier) = editing.notifier.borrow().clone() else {
            return Ok(false);
        };
        let replaced = editing.open.borrow_mut().take();
        if let Some(old) = replaced {
            old.session.end();
            editing
                .ends
                .record(&old.row, &old.column, CellEditEndReason::Replaced);
        }
        let session = EditorSession::new(notifier);
        session.begin(start.clone());
        let serial = editing.serial.get().wrapping_add(1);
        editing.serial.set(serial);
        *editing.open.borrow_mut() = Some(OpenEdit {
            serial,
            row: row.to_owned(),
            column: column.to_owned(),
            start,
            session,
            host: None,
            focused: false,
            failed: false,
        });
        editing.row.set(Some(row.to_owned()))?;
        self.make_active(row, column)?;
        self.republish()?;
        Ok(true)
    }
    /// Closes the open edit, records its end with `reason`, and restores the
    /// plain cell; returns it.
    fn close_edit(&self, reason: CellEditEndReason) -> Result<Option<OpenEdit>, RuntimeError> {
        let editing = &self.0.shared.editing;
        let Some(open) = editing.open.borrow_mut().take() else {
            return Ok(None);
        };
        open.session.end();
        editing.ends.record(&open.row, &open.column, reason);
        editing.row.set(None)?;
        self.republish()?;
        Ok(Some(open))
    }
    fn make_active(&self, row: &str, column: &str) -> Result<(), RuntimeError> {
        if self.0.selection.active().get()?.as_deref() != Some(row) {
            self.0
                .selection
                .with_origin(crate::ChangeOrigin::User, || {
                    self.0.selection.set_active(Some(row.to_owned()))
                })?;
        }
        if self.0.shared.active_column.get()?.as_deref() != Some(column) {
            self.0.shared.active_column.set(Some(column.to_owned()))?;
        }
        self.show_cell(row, column)
    }
    fn show_cell(&self, row: &str, column: &str) -> Result<(), RuntimeError> {
        let _ = self.0.reveal.reveal(row.to_owned())?;
        if let Some(index) = self.0.shared.column_index(column) {
            let _ = self.0.shared.reveal_column(index)?;
        }
        Ok(())
    }
    /// Cancels the open edit from Escape on the body, when its editor does
    /// not hold focus.
    pub(super) fn cancel_unfocused(&self) -> Result<bool, RuntimeError> {
        if !self.0.shared.editing.open_unfocused() {
            return Ok(false);
        }
        self.close_edit(CellEditEndReason::Cancelled)?;
        Ok(true)
    }
    /// The table's delivery: a begin a row asked for, an edit whose row left
    /// or whose editor failed, and the session's completions.
    pub(super) fn deliver_edits(
        &self,
        cx: &EventContext,
        enter_advance: EnterAdvance,
    ) -> Result<(), RuntimeError> {
        let editing = &self.0.shared.editing;
        if editing.stale.replace(false) {
            editing.row.set(None)?;
            self.republish()?;
        }
        if let Some((row, column, start)) = editing.pending.borrow_mut().take() {
            self.begin_edit(cx, &row, &column, start)?;
        }
        let items = self.0.items.get()?;
        if editing.row_gone(&*items) {
            let (focused, failed) = editing
                .open
                .borrow()
                .as_ref()
                .map_or((false, false), |open| (open.focused, open.failed));
            self.close_edit(if failed {
                CellEditEndReason::Failed
            } else {
                CellEditEndReason::RowLeft
            })?;
            if focused {
                self.focus_body(cx)?;
            }
        }
        loop {
            let next = {
                let open = editing.open.borrow();
                let Some(open) = open.as_ref() else {
                    break;
                };
                let Some(done) = open.session.take_completion() else {
                    break;
                };
                (done, open.row.clone(), open.column.clone(), open.focused)
            };
            self.complete(cx, next, enter_advance)?;
        }
        Ok(())
    }
    fn complete(
        &self,
        cx: &EventContext,
        (done, row, column, focused): (EditorCompletion, String, String, bool),
        enter_advance: EnterAdvance,
    ) -> Result<(), RuntimeError> {
        if !done.outcome.is_terminal() {
            return Ok(());
        }
        self.close_edit(CellEditEndReason::Completed(done))?;
        let present = self.0.items.get()?.index_of(&row).is_some();
        // A report delivered after focus left the editor never moves focus.
        if !focused || !present {
            if focused {
                self.focus_body(cx)?;
            }
            return Ok(());
        }
        if done.trigger == EditorTrigger::FocusLeft {
            return Ok(());
        }
        let advance = match done.trigger {
            EditorTrigger::Tab {
                direction: crate::FocusDirection::Backward,
            } => EnterAdvance::PreviousCell,
            EditorTrigger::Tab { .. } => EnterAdvance::NextCell,
            EditorTrigger::Enter => enter_advance,
            _ => EnterAdvance::Stay,
        };
        if matches!(
            done.outcome,
            EditorOutcome::Saved | EditorOutcome::Unchanged
        ) && let Some((row, column)) = self.next_cell(&row, &column, advance)?
        {
            self.begin_edit(cx, &row, &column, EditorStart::SelectAll)?;
        } else {
            self.make_active(&row, &column)?;
            self.focus_body(cx)?;
        }
        Ok(())
    }
    pub(super) fn focus_body(&self, cx: &EventContext) -> Result<(), RuntimeError> {
        match &*self.0.shared.editing.body.borrow() {
            Some(body) => cx.request_focus_for(body),
            None => Ok(()),
        }
    }
    /// Scan the post-save order once, either in one column or in Tab order.
    fn next_cell(
        &self,
        row: &str,
        column: &str,
        advance: EnterAdvance,
    ) -> Result<Option<(String, String)>, RuntimeError> {
        let (reverse, same_column) = match advance {
            EnterAdvance::Stay => return Ok(None),
            EnterAdvance::NextCell => (false, false),
            EnterAdvance::PreviousCell => (true, false),
            EnterAdvance::NextRow => (false, true),
            EnterAdvance::PreviousRow => (true, true),
        };
        let items = self.0.items.get()?;
        let (Some(mut index), Some(position)) =
            (items.index_of(row), self.0.shared.column_index(column))
        else {
            return Ok(None);
        };
        let mut columns: Vec<_> = self
            .0
            .shared
            .columns
            .borrow()
            .iter()
            .enumerate()
            .filter(|(i, c)| c.editable && (!same_column || *i == position))
            .map(|(i, c)| (i, c.key.clone()))
            .collect();
        if columns.is_empty() || self.0.shared.editing.editor.borrow().is_none() {
            return Ok(None);
        }
        if reverse {
            columns.reverse();
        }
        // On the starting row skip through the edited column. In single
        // column mode this skips the whole starting row.
        let skip = columns.partition_point(|(i, _)| {
            if reverse {
                *i >= position
            } else {
                *i <= position
            }
        });
        let mut candidates = &columns[skip..];
        let source = self.0.source.borrow().clone();
        // Filtering only removes rows and preserves order. When all rows
        // are shown, reuse the display index even for sources with linear
        // key lookup. Otherwise resolve the source index once per row.
        let all_shown = source.0.len() == items.len();
        let mut key = row.to_owned();
        loop {
            if !candidates.is_empty() {
                let source_index = if all_shown {
                    Some(index)
                } else {
                    source.0.index_of(&key)
                };
                if let Some(source_index) = source_index
                    && let Some((_, candidate)) = candidates
                        .iter()
                        .find(|(_, column)| source.0.editable(source_index, column))
                {
                    return Ok(Some((key, candidate.clone())));
                }
            }
            let next = if reverse {
                index.checked_sub(1)
            } else {
                index.checked_add(1).filter(|next| *next < items.len())
            };
            let Some(next) = next else {
                return Ok(None);
            };
            index = next;
            let Some(next_key) = items.key(index) else {
                return Ok(None);
            };
            key = next_key;
            candidates = &columns;
        }
    }
}

/// The component in the edited cell: builds the editor once, focuses it,
/// and tells the table whether focus is in it.
struct EditHost {
    shared: Rc<Shared>,
    serial: u64,
    built: bool,
    child: Option<WidgetId>,
    focus_requested: bool,
    notifier: Option<Notifier>,
}
impl EditHost {
    /// The edit this hosts, unless it has ended.
    fn open(&self) -> Option<RefMut<'_, OpenEdit>> {
        RefMut::filter_map(self.shared.editing.open.borrow_mut(), |open| {
            open.as_mut().filter(|open| open.serial == self.serial)
        })
        .ok()
    }
}
impl Component for EditHost {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let editing = &self.shared.editing;
        let Some(mut open) = self.open() else {
            // The edit closed where the rows were not published again.
            if !cx.children().is_empty() {
                cx.request_children(Vec::new());
            }
            self.child = None;
            return Ok(());
        };
        open.host = Some(cx.id());
        if !self.built {
            let (row, column) = (open.row.clone(), open.column.clone());
            let (start, session) = (open.start.clone(), open.session.clone());
            drop(open);
            // One attempt per edit: a failure is not retried.
            self.built = true;
            // Taken out while application code runs, so it cannot reenter.
            let editor = editing.editor.borrow_mut().take();
            let Some(mut editor) = editor else {
                return Ok(());
            };
            let built = editor(&mut CellEdit {
                row: &row,
                column: &column,
                start: &start,
                session: &session,
                owner: cx,
            });
            editing.editor.borrow_mut().get_or_insert(editor);
            match built {
                Ok(element) => cx.request_children(vec![element]),
                Err(error) => {
                    if let Some(mut open) = self.open() {
                        open.failed = true;
                    }
                    editing.request_delivery();
                    return Err(error);
                }
            }
            return Ok(());
        }
        drop(open);
        if !self.focus_requested
            && let Some(child) = cx.children().first()
        {
            self.focus_requested = true;
            self.child = Some(child.id().clone());
            self.notifier.get_or_insert_with(|| cx.notifier()).request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        match &self.child {
            Some(child) if self.open().is_some() => cx.request_focus_within(child),
            _ => Ok(()),
        }
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if let Some(mut open) = self.open() {
            open.focused = within;
        }
        Ok(())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        super::cells::place_content(cx, size)
    }
    fn inspect(&self) -> crate::ComponentDetails {
        // The host gives the editor the row's fixed height in the cell's
        // place, so an editor taller than the row is reported once.
        super::cells::fixed_height()
    }
}

/// The table's invisible child that delivers [`CellEditEnd`]s: one payload
/// per request of its own notifier, so each end keeps its place in the
/// global notification order. A structural leaf of zero extent that paints
/// nothing, takes no focus or hits and has no semantics or workspace state.
pub(super) struct EditEndReporter {
    pub(super) shared: Rc<Shared>,
}
impl Component for EditEndReporter {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let ends = &self.shared.editing.ends;
        ends.queue.borrow_mut().connect(|| cx.notifier());
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.shared.editing.ends.deliver(cx)
    }
    fn hit_test(&self, _: crate::Point) -> bool {
        false
    }
}
