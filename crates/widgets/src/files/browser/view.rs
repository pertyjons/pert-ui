//! The browser's components: the composed browser, its path bar and its rows.
use super::controller::Hooks;
use super::{
    DirectoryEntry, EntryColumn, EntryKind, EntrySort, FileBrowserController, LinkTarget,
    ListingError,
};
use crate::{
    ArrangeContext, Breadcrumb, BreadcrumbSegment, ColorRole, Column, Component, ComponentDetails,
    Constraints, Element, EventContext, Icon, InputOutcome, InspectValue, Invalidation, KeyCode,
    KeyEvent, KeyTransition, KeyboardState, Label, MeasureContext, PointerButton, PointerEvent,
    PointerKind, Rect, RegionLayout, RuntimeError, SearchField, SemanticRole, SemanticValue,
    Semantics, Size, SizeLimits, SplitAxis, SplitPane, SplitSizing, TextStyle, Tree, UpdateContext,
    VirtualList,
};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Directory navigation and selection over a host-supplied directory source:
/// a path bar, a filter, a folder tree and the current folder's entries.
///
/// Everything the browser shows comes from its [`FileBrowserController`]; the
/// browser performs no filesystem I/O and starts no thread. Its parts, from
/// top to bottom and left to right, with their child keys:
///
/// - `path`: a [`Breadcrumb`] of the current folder, from the root that holds
///   it, or from the filesystem root for a folder outside every root.
///   Activating a segment opens that folder; middle segments collapse into a
///   menu when the bar is narrow.
/// - `filter`: a [`SearchField`] bound to [`FileBrowserController::filter`].
/// - `folders`: a [`Tree`] of the roots and their subfolders, listed lazily: a
///   folder expanded before its listing arrives shows a loading row, and one
///   whose listing failed an error row. Clicking a folder, or Enter on the
///   active one, opens it in the entry list.
/// - `columns`: the titles of the entry list's name, size and modified
///   columns, above the list. A press and release on a title sorts by that
///   column, and again turns the direction ([`FileBrowserController::sort`]);
///   the sorted column's title shows an arrow. The titles are one Tab stop:
///   Left and Right move the focus ring between the titles shown, and Enter
///   or Space sorts as a press does. Inspection reports the titles as items of
///   a [`SemanticRole::Table`], the sorted one selected; a title whose column
///   is left out has no bounds.
/// - `entries`: a [`VirtualList`] of the current folder's entries, directories
///   first, filtered by the field and ordered by the sort. Each row shows the
///   entry's name, its size and its modification time, blank where they are
///   unknown. The name keeps at least 96 logical pixels: in a narrower list
///   the modified column is left out first, then the size. Enter or a double
///   click on an entry (two
///   primary presses within 500 ms and four logical pixels, as
///   [`ClickCounter`](crate::ClickCounter) counts them; four quick presses
///   are two double clicks) opens a
///   directory or a link to one in the browser and hands anything else to
///   [`FileBrowserController::on_open`]. Selection follows the controller's
///   [`ListSelection`](crate::ListSelection). While the folder loads, is
///   empty, failed or matches nothing, the list shows one explanatory row.
///
/// With [`Self::folder_filter`] the tree gets a filter field of its own
/// above it: a [`CollectionFilter`](crate::CollectionFilter) under the key
/// `folders`, holding the tree under the key `tree`, that edits
/// [`FileBrowserController::folder_filter`]. It searches only folders already
/// listed and never asks the host for a listing. The entry search then
/// lives under `files` above the column titles. Without this option it
/// lives under `bar` below the path.
///
/// The tree and the titles with the list (key `files`) sit in a
/// [`SplitPane`] (key `panes`), which the user can resize and the workspace
/// remembers. Backspace in the tree or the list
/// opens the parent folder; the filter field keeps Backspace for editing. Rows are keyed by path through the controller, so the
/// tree keeps expansion and selection, and the list its selection, when a
/// listing changes. Inspection reports the browser as a
/// [`SemanticRole::Group`] named "File browser" whose value is the current
/// folder.
///
/// The browser needs a bounded height, as any virtualized collection does;
/// give it a fixed or region allocation rather than an unbounded scroll area.
/// See [`FileBrowserController`] for a complete example.
///
/// Describing a mounted browser again keeps its controller and row height:
/// its folders, selection and requests belong to the controller. Give the
/// browser a new key to replace it. Whether the tree has its filter field is
/// part of the browser's structure, fixed when it mounts; a browser mounted
/// with [`Self::folder_filter`] follows the permission of each later
/// description, and one without `folder_filter` denies it, hiding the field.
/// Its generated parts mount even while hidden,
/// so content search and workspace capture include them before first reveal.
/// Breadcrumbs, list rows and tree rows show names consisting only of
/// whitespace or containing a hard line break as quoted strings with escapes.
/// Opening or selecting an entry uses its original path.
/// Tree and list rows have a fixed height, so their text stays on one line: a
/// name too long for the row keeps its start and its end around "…"
/// ([`TextOverflow::MiddleEllipsis`](crate::TextOverflow::MiddleEllipsis)),
/// and failure and placeholder messages end in "…"
/// ([`TextOverflow::Ellipsis`](crate::TextOverflow::Ellipsis)). The label's
/// semantic name keeps the full text.
/// Later string-table changes redescribe them from the
/// retained controller. Incoming browser descriptions supply no replacement
/// child bindings; all parts continue to use the mounted controller.
#[must_use]
pub struct FileBrowser {
    controller: FileBrowserController,
    row_height: crate::RowHeight,
    folder_filter: Option<crate::Permission>,
    sizing: SplitSizing,
    current: String,
    /// The string table the parts were last described with.
    strings: crate::UiStrings,
    /// A re-description changed what the parts are described with.
    redescribed: bool,
    /// A construction failure is propagated by description admission.
    parts_error: Option<RuntimeError>,
}
description_debug!(FileBrowser);
impl FileBrowser {
    /// Creates a browser over `controller` whose tree and list rows are
    /// `row_height` tall: a fixed number of logical pixels, or a theme
    /// measurement the rows follow (see [`RowHeight`](crate::RowHeight)).
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`](crate::GeometryError::NonFinite)
    /// for a row height that is not finite,
    /// [`GeometryError::Negative`](crate::GeometryError::Negative) for a
    /// negative one and [`GeometryError::Empty`](crate::GeometryError::Empty)
    /// for zero.
    pub fn new(
        controller: &FileBrowserController,
        row_height: impl Into<crate::RowHeight>,
    ) -> Result<Self, crate::GeometryError> {
        let row_height = row_height.into();
        // Validate row geometry before Element extracts initial parts.
        let _ = Tree::new(controller.tree(), row_height)?;
        Ok(Self {
            controller: controller.clone(),
            row_height,
            folder_filter: None,
            sizing: SplitSizing::EQUAL,
            current: String::new(),
            strings: crate::UiStrings::english(),
            redescribed: false,
            parts_error: None,
        })
    }
    /// Sets the split between folders (first) and entries (second).
    /// Defaults to equal shares. The last call wins. A changed rule reaches
    /// the [`SplitPane`] on the next update and replaces its preference.
    /// Reusing the same rule preserves a dragged or restored divider.
    ///
    /// ```
    /// use pert_ui_widgets::{FileBrowser, FileBrowserController, Length, ListSelection,
    ///     Runtime, SelectionMode, SplitSizing};
    /// let ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());
    /// let files = FileBrowserController::new(&ui,
    ///     ListSelection::new(&ui, SelectionMode::Single), ["/"], |_| {})?;
    /// let _browser = FileBrowser::new(&files, 24.0)?
    ///     .sizing(SplitSizing::first(Length::from(200)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn sizing(mut self, sizing: SplitSizing) -> Self {
        self.sizing = sizing;
        self
    }

    /// Offers a filter field above the folder tree, as a constant or a
    /// binding; not offered by default. The field edits
    /// [`FileBrowserController::folder_filter`] and shows the folders whose
    /// names match with the folders above them, searching only folders already
    /// listed. Whether the field exists is fixed when the browser mounts; on a
    /// browser mounted with it, a later description's permission replaces this
    /// one, and a description without it hides the field.
    ///
    /// Mounting with this option places the entry search above the files
    /// pane, even while the folder field is hidden. Otherwise the entry
    /// search stays below the path in the shared bar.
    ///
    /// Repeated calls combine restrictions; a fixed denial cannot be lifted
    /// by a later permission on the same description.
    pub fn folder_filter(mut self, offered: impl Into<crate::Permission>) -> Self {
        self.folder_filter = Some(self.folder_filter.take().unwrap_or_default().and(offered));
        self
    }
    /// The browser's layout, with the parts named from `strings`.
    fn parts(&self, strings: &crate::UiStrings) -> Result<Element, crate::GeometryError> {
        use crate::StringRole;
        let (controller, row_height) = (&self.controller, self.row_height);
        let hooks = controller.hooks();
        let open = hooks.clone();
        let tree =
            Tree::new(controller.tree(), row_height)?.on_activate(move |_, key| open.open_key(key));
        let folders = match &self.folder_filter {
            Some(offered) => Element::new(
                "folders",
                crate::CollectionFilter::with_query(
                    controller.folder_filter(),
                    controller.tree().clone(),
                    Element::new("tree", tree)
                        .with_label(strings.text(StringRole::FileBrowserFolders)),
                )
                .name(strings.text(StringRole::FileBrowserFolderFilter))
                .offered(offered.clone()),
            ),
            None => Element::new("folders", tree)
                .with_label(strings.text(StringRole::FileBrowserFolders)),
        };
        let activate = hooks.clone();
        let list = VirtualList::new(controller.entries(), row_height)?
            .selection(controller.selection())
            .on_activate(move |cx, key| activate.activate(cx, key));
        let mut bar = vec![Element::new("path", PathBar::new(controller))];
        let filter = Element::new(
            "filter",
            SearchField::new(controller.filter())
                .placeholder(strings.text(StringRole::FileBrowserFilter)),
        )
        .with_label(strings.text(StringRole::FileBrowserFilter));
        let mut files = Vec::new();
        if self.folder_filter.is_some() {
            files.push(filter);
        } else {
            bar.push(filter);
        }
        files.push(
            Element::new("columns", EntryColumns::new(controller, row_height))
                .with_label(strings.text(StringRole::FileBrowserEntries)),
        );
        files.push(
            Element::new("entries", list)
                .with_label(strings.text(StringRole::FileBrowserEntries))
                .with_grow(1),
        );
        let files = Column::new(files).align(crate::Align::Stretch);
        let panes = SplitPane::new(SplitAxis::LeftRight, folders, Element::new("files", files))
            .sizing(self.sizing);
        let layout = RegionLayout::new()
            .fixed()
            .top(Element::new("bar", Column::new(bar)))
            .center(Element::new("panes", panes));
        Ok(Element::new("layout", layout))
    }
}
impl Component for FileBrowser {
    fn retain_initial_children(&self) -> bool {
        true
    }
    fn take_children(&mut self) -> Vec<Element> {
        match self.controller.initial_strings() {
            Ok(strings) => self.strings = strings,
            Err(error) => {
                self.parts_error = Some(error);
                return Vec::new();
            }
        }
        match self.controller.current().get() {
            Ok(current) => self.current = current.to_string_lossy().into_owned(),
            Err(error) => {
                self.parts_error = Some(error);
                return Vec::new();
            }
        }
        match self.parts(&self.strings) {
            Ok(parts) => vec![parts],
            Err(error) => {
                self.parts_error = Some(error.into());
                Vec::new()
            }
        }
    }
    fn check_description(&self) -> Result<(), RuntimeError> {
        match &self.parts_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The controller and row height stay, and so does whether the parts
        // hold the folder filter field. Where they do, its offer follows the
        // description, and a description without one denies it.
        let mut changed = self.sizing != next.sizing;
        self.sizing = next.sizing;
        if let Some(mine) = &mut self.folder_filter {
            let offered = next.folder_filter.unwrap_or_else(crate::Permission::denied);
            if !mine.same_as(&offered) {
                *mine = offered;
                changed = true;
            }
        }
        if !changed {
            return None;
        }
        self.redescribed = true;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let strings = cx.strings()?;
        if strings != self.strings || self.redescribed {
            cx.request_children(vec![self.parts(&strings)?]);
            self.strings = strings;
            self.redescribed = false;
        }
        // Expanding a folder in the tree records it as wanted while the tree
        // flattens; this update follows and asks the host for it.
        cx.read(&self.controller.tree().expanded())?;
        self.current = cx
            .read(&self.controller.current())?
            .to_string_lossy()
            .into_owned();
        self.controller.dispatch()
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        if cx.is_empty() {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keyboard.control_key(event);
        let modifiers = keyboard.modifiers();
        // Arrow keys, Alt+arrows included, belong to the tree and the list, so
        // the parent folder is Backspace that no part of the browser used.
        if control == KeyCode::Backspace
            && event.transition == KeyTransition::Pressed
            && !modifiers.alt
            && !modifiers.control
            && !modifiers.shift
            && !modifiers.super_key
        {
            self.controller.navigate_up()?;
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .name(self.strings.text(crate::StringRole::FileBrowserName))
                    .value(SemanticValue::Text(self.current.clone())),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// The breadcrumb of the current folder, described again when it changes.
struct PathBar {
    controller: FileBrowserController,
    shown: Option<PathBuf>,
}
impl PathBar {
    fn new(controller: &FileBrowserController) -> Self {
        Self {
            controller: controller.clone(),
            shown: None,
        }
    }
    /// The folders from the root holding `current`, or from the filesystem
    /// root, down to `current`.
    fn segments(&self, current: &Path) -> Vec<BreadcrumbSegment> {
        let root = self
            .controller
            .roots()
            .iter()
            .filter(|root| super::path_starts_with(current, root))
            .max_by_key(|root| root.components().count());
        let mut folders: Vec<&Path> = current
            .ancestors()
            .take_while(|ancestor| {
                !ancestor.as_os_str().is_empty()
                    && root.is_none_or(|root| super::path_starts_with(ancestor, root))
            })
            .collect();
        folders.reverse();
        folders
            .into_iter()
            .map(|folder| {
                let name = super::display_name(folder);
                let label = visible_name(&name);
                BreadcrumbSegment::new(self.controller.key_of(folder), label)
            })
            .collect()
    }
}
impl Component for PathBar {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let current = cx.read(&self.controller.current())?;
        if self.shown.as_ref() != Some(&current) {
            let hooks = self.controller.hooks();
            let crumbs =
                Breadcrumb::new(self.segments(&current), move |_, key| hooks.open_key(key))?;
            cx.request_children(vec![Element::new("crumbs", crumbs)]);
            cx.request_layout();
            self.shown = Some(current);
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        if cx.is_empty() {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
}

/// Where an entry row and the column titles put the name, size and modified
/// columns across a width, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    /// The name column's width, from the left edge.
    name: f32,
    /// The size column's start, when it is shown; its width is
    /// [`SIZE_WIDTH`].
    size: Option<f32>,
    /// The modified column's start, when it is shown; its width is
    /// [`MODIFIED_WIDTH`].
    modified: Option<f32>,
}
/// The size column's width in logical pixels: `999 kB` at the body text
/// size, with room to spare.
const SIZE_WIDTH: f32 = 64.0;
/// The modified column's width in logical pixels: a default
/// `YYYY-MM-DD HH:MM` at the body text size. A longer installed format ends
/// in "…".
const MODIFIED_WIDTH: f32 = 120.0;
/// The narrowest the name column gets before a detail column is left out,
/// in logical pixels.
const NAME_MINIMUM: f32 = 96.0;
impl Columns {
    /// The columns across `width`, ending a scrollbar lane short of its right
    /// edge so an overlay scrollbar hides no text. The name keeps at least
    /// [`NAME_MINIMUM`]: the modified column is left out first, then the
    /// size, and the name then takes the whole width.
    fn across(width: f32, cx: &MeasureContext<'_>) -> Self {
        let gap = cx.metric(crate::MetricRole::ControlPaddingX);
        let lane = cx.metric(crate::MetricRole::ScrollbarLane);
        let both = width - (gap + SIZE_WIDTH + gap + MODIFIED_WIDTH + lane);
        if both >= NAME_MINIMUM {
            return Self {
                name: both,
                size: Some(both + gap),
                modified: Some(both + gap + SIZE_WIDTH + gap),
            };
        }
        let size = width - (gap + SIZE_WIDTH + lane);
        if size >= NAME_MINIMUM {
            return Self {
                name: size,
                size: Some(size + gap),
                modified: None,
            };
        }
        Self {
            name: width.max(0.0),
            size: None,
            modified: None,
        }
    }
    /// The start and width of `column`, or `None` when it is left out.
    fn slot(self, column: EntryColumn) -> Option<(f32, f32)> {
        match column {
            EntryColumn::Name => Some((0.0, self.name)),
            EntryColumn::Size => self.size.map(|x| (x, SIZE_WIDTH)),
            EntryColumn::Modified => self.modified.map(|x| (x, MODIFIED_WIDTH)),
        }
    }
}

/// The columns in the order of a row's and the titles' children.
const COLUMN_ORDER: [EntryColumn; 3] =
    [EntryColumn::Name, EntryColumn::Size, EntryColumn::Modified];

/// Places a row's or title's children: the name, then the size aligned to
/// its column's end and the time, each centered vertically. A column that is
/// left out is placed empty.
fn arrange_columns(cx: &mut ArrangeContext<'_>, size: Size) -> Result<Columns, RuntimeError> {
    let columns = Columns::across(size.width(), cx.measurement());
    for (index, column) in COLUMN_ORDER.into_iter().enumerate().take(cx.len()) {
        let Some((x, width)) = columns.slot(column).filter(|(_, width)| *width > 0.0) else {
            cx.place(index, Rect::new(0.0, 0.0, 0.0, 0.0)?)?;
            continue;
        };
        let measured = cx.measure(index, Constraints::new(Some(width), None)?)?;
        let shown = measured.width().min(width);
        // Sizes line up at their column's end, so their digits align.
        let (x, width) = if column == EntryColumn::Size {
            (x + width - shown, shown)
        } else {
            (x, width)
        };
        let y = crate::shared::support::centered(size.height(), measured.height());
        cx.place(
            index,
            Rect::new(x, y, width, measured.height().min(size.height()))?,
        )?;
    }
    Ok(columns)
}

/// A row's text, vertically centered in the row.
fn arrange_line(cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    if cx.is_empty() {
        return Ok(());
    }
    let measured = cx.measure(0, Constraints::new(Some(size.width()), None)?)?;
    let y = crate::shared::support::centered(size.height(), measured.height());
    cx.place(
        0,
        Rect::new(0.0, y, size.width(), measured.height().min(size.height()))?,
    )
}
fn line_limits(cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
    if cx.is_empty() {
        Ok(SizeLimits::default())
    } else {
        cx.limits(0)
    }
}

/// A placeholder row's text: bound to the string table, or the host's
/// listing error message.
#[derive(Clone)]
pub(super) enum PlaceholderText {
    Bound(crate::ReadSignal<String>),
    Fixed(String),
}

/// A loading, empty or error row, which has no path.
pub(super) fn placeholder(
    key: &str,
    text: PlaceholderText,
    error: Option<&ListingError>,
) -> Element {
    let label = match text {
        PlaceholderText::Bound(text) => Label::new(text),
        PlaceholderText::Fixed(text) => Label::new(text),
    }
    .style(TextStyle::Caption)
    // One line in the list's fixed row height, however long a listing
    // error or a translated message is.
    .overflow(crate::TextOverflow::Ellipsis);
    let label = match error {
        Some(_) => label.leading_icon(Icon::Error).color_role(ColorRole::Error),
        None => label.color_role(ColorRole::Muted),
    };
    Element::new(key, label)
}

// Presentation alone escapes whitespace and hard breaks; filtering and identities
// continue to use the original name and canonical path.
fn visible_name(name: &str) -> String {
    if name.trim().is_empty() || name.contains(crate::shared::support::HARD_BREAKS) {
        format!("{name:?}")
    } else {
        name.to_owned()
    }
}

/// A folder in the tree; a primary press opens it in the entry list.
pub(super) struct FolderRow {
    path: PathBuf,
    hooks: Rc<Hooks>,
    children: Vec<Element>,
}
impl FolderRow {
    pub(super) fn new(name: String, path: PathBuf, hooks: Rc<Hooks>) -> Self {
        Self {
            path,
            hooks,
            children: vec![Element::new(
                "name",
                // One line in the tree's fixed row height.
                Label::new(visible_name(&name))
                    .leading_icon(Icon::Folder)
                    .overflow(crate::TextOverflow::MiddleEllipsis),
            )],
        }
    }
}
impl Component for FolderRow {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.path = next.path;
        self.hooks = next.hooks;
        None
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        line_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        arrange_line(cx, size)
    }
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() == PointerKind::Press(PointerButton::Primary) && !event.is_outside() {
            self.hooks.open_folder(&self.path)?;
        }
        // The tree still selects the row and takes focus.
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "path".into(),
            InspectValue::Text(self.path.to_string_lossy().into_owned()),
        );
        details
    }
}

/// The titles above the entry list; a press and release on one, or Enter or
/// Space on the focused one, sorts by its column.
struct EntryColumns {
    controller: FileBrowserController,
    row_height: crate::RowHeight,
    /// The sort and titles the children were last described with.
    shown: Option<(EntrySort, [String; 3])>,
    /// Where the last arrangement put the columns, for presses and
    /// inspection; `None` before the first arrangement.
    columns: std::cell::Cell<Option<Columns>>,
    /// The height of the last arrangement.
    height: std::cell::Cell<f32>,
    /// The press or activation key in progress.
    input: crate::ActivationState,
    /// The title a press began on; the release sorts only over it.
    pressed: Option<EntryColumn>,
    /// The title the keyboard acts on, moved with Left and Right.
    current: EntryColumn,
    /// Whether the titles have the keyboard focus.
    focused: bool,
}
impl EntryColumns {
    /// The titles are requested by the update, which reads the sort and the
    /// string table, so a new description of the browser describes none.
    fn new(controller: &FileBrowserController, row_height: crate::RowHeight) -> Self {
        Self {
            controller: controller.clone(),
            row_height,
            shown: None,
            columns: std::cell::Cell::new(None),
            height: std::cell::Cell::new(0.0),
            input: crate::ActivationState::default(),
            pressed: None,
            current: EntryColumn::Name,
            focused: false,
        }
    }
    /// The titles shown now, in order: the name always, and each detail
    /// column while it fits.
    fn shown_columns(&self) -> Vec<EntryColumn> {
        let columns = self.columns.get();
        COLUMN_ORDER
            .into_iter()
            .filter(|column| {
                *column == EntryColumn::Name
                    || columns.is_some_and(|columns| columns.slot(*column).is_some())
            })
            .collect()
    }
    /// The keyboard's title, or the name when its column is left out.
    fn current(&self) -> EntryColumn {
        if self.shown_columns().contains(&self.current) {
            self.current
        } else {
            EntryColumn::Name
        }
    }
    /// Sorts by `column`, turning the direction when it is sorted already.
    fn sort_by(&self, column: EntryColumn) -> Result<(), RuntimeError> {
        let sort = self.controller.sort();
        let current = sort.get()?;
        sort.set(if current.column == column {
            EntrySort::new(column, current.direction.reversed())
        } else {
            EntrySort::new(column, crate::SortDirection::Ascending)
        })
    }
    fn titles(strings: &crate::UiStrings) -> [String; 3] {
        use crate::StringRole;
        [
            StringRole::FileBrowserNameColumn,
            StringRole::FileBrowserSizeColumn,
            StringRole::FileBrowserModifiedColumn,
        ]
        .map(|role| strings.text(role).to_owned())
    }
    fn labels(titles: &[String; 3], sort: Option<EntrySort>) -> Vec<Element> {
        COLUMN_ORDER
            .into_iter()
            .zip(titles)
            .zip(["name", "size", "modified"])
            .map(|((column, title), key)| {
                let label = Label::new(title.clone())
                    .style(TextStyle::Caption)
                    .color_role(ColorRole::Muted)
                    .overflow(crate::TextOverflow::Ellipsis);
                let label = match sort.filter(|sort| sort.column == column) {
                    Some(sort) => label.trailing_icon(match sort.direction {
                        crate::SortDirection::Ascending => Icon::ChevronUp,
                        crate::SortDirection::Descending => Icon::ChevronDown,
                    }),
                    None => label,
                };
                Element::new(key, label)
            })
            .collect()
    }
    /// The column whose title is at `x`, in local pixels.
    fn column_at(&self, x: f32) -> Option<EntryColumn> {
        let columns = self.columns.get()?;
        COLUMN_ORDER.into_iter().find(|column| {
            columns
                .slot(*column)
                .is_some_and(|(start, width)| x >= start && x < start + width)
        })
    }
    /// The visible bounds of `column`'s title, if it has any.
    fn title_rect(&self, column: EntryColumn) -> Option<Rect> {
        let (x, width) = self.columns.get()?.slot(column)?;
        let height = self.height.get();
        (width > 0.0 && height > 0.0)
            .then(|| Rect::new(x, 0.0, width, height).ok())
            .flatten()
    }
}
impl Component for EntryColumns {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The titles follow the controller's sort and the string table.
        self.controller = next.controller;
        self.row_height = next.row_height;
        None
    }
    fn focusable(&self) -> bool {
        true
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.focused = cx.focused();
        let sort = cx.read(&self.controller.sort())?;
        let titles = Self::titles(&cx.strings()?);
        if self.shown.as_ref() != Some(&(sort, titles.clone())) {
            cx.request_children(Self::labels(&titles, Some(sort)));
            cx.request_layout();
            self.shown = Some((sort, titles));
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let height = self.row_height.resolve(cx);
        Ok(SizeLimits::new(
            Size::new(0.0, height)?,
            Constraints::new(None, Some(height))?,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.columns.set(Some(arrange_columns(cx, size)?));
        self.height.set(size.height());
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let column = cx
            .to_local(event.position())
            .and_then(|point| self.column_at(point.x()));
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                let Some(column) = column.filter(|_| !event.is_outside()) else {
                    return Ok(InputOutcome::Ignored);
                };
                // A held Enter or Space owns the gesture: the pointer neither
                // arms nor moves the title it will sort.
                if !self.input.key_armed() {
                    self.pressed = Some(column);
                    self.current = column;
                    let _ = self.input.pointer(cx, event)?;
                }
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) => {
                let pressed = self.pressed.take();
                if self.input.pointer(cx, event)?
                    && let Some(pressed) = pressed
                    && column == Some(pressed)
                {
                    self.sort_by(pressed)?;
                }
                // Only a release that ends a press on the titles is theirs.
                Ok(if pressed.is_some() {
                    InputOutcome::Handled
                } else {
                    InputOutcome::Ignored
                })
            }
            _ => {
                let _ = self.input.pointer(cx, event)?;
                Ok(InputOutcome::Ignored)
            }
        }
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keyboard.control_key(event);
        let modifiers = keyboard.modifiers();
        let plain =
            !modifiers.alt && !modifiers.control && !modifiers.shift && !modifiers.super_key;
        if plain && matches!(control, KeyCode::ArrowLeft | KeyCode::ArrowRight) {
            // The title an armed press or key will sort stays put.
            if event.transition == KeyTransition::Pressed && !self.input.pressed() {
                let shown = self.shown_columns();
                let at = shown
                    .iter()
                    .position(|column| *column == self.current())
                    .unwrap_or(0);
                let next = if control == KeyCode::ArrowLeft {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(shown.len().saturating_sub(1))
                };
                if let Some(column) = shown.get(next) {
                    self.current = *column;
                }
                cx.invalidate(Invalidation::Paint);
            }
            return Ok(InputOutcome::Handled);
        }
        let outcome = self.input.key_outcome(control, modifiers);
        if self.input.keyboard(cx, event, control) {
            self.sort_by(self.current())?;
        }
        // Escape cancels a press, which then sorts nothing on release.
        if !self.input.pressed() {
            self.pressed = None;
        }
        Ok(outcome)
    }
    fn input_reset(&mut self) {
        self.input.reset();
        self.pressed = None;
    }
    fn paint(&self, painter: &mut crate::Painter) -> Result<(), crate::DrawError> {
        if !self.focused {
            return Ok(());
        }
        let Some(rect) = self.title_rect(self.current()) else {
            return Ok(());
        };
        let shape = crate::Shape::rounded(crate::Length::new(
            painter.metric(crate::MetricRole::CornerRadius),
        )?);
        painter.focus_ring(rect, shape)
    }
    fn inspect(&self) -> ComponentDetails {
        let Some((sort, titles)) = &self.shown else {
            return ComponentDetails::default();
        };
        // A title whose column is left out is still reported, so the sort
        // stays readable, but without bounds to press.
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Table).items(
                COLUMN_ORDER.into_iter().zip(titles).map(|(column, title)| {
                    let item =
                        crate::SemanticItem::new(title.as_str()).selected(sort.column == column);
                    match self.title_rect(column) {
                        Some(rect) => item
                            .action(crate::SemanticAction::Select)
                            .local_bounds(rect),
                        None => item,
                    }
                }),
            )),
            ..ComponentDetails::default()
        }
    }
}

/// An entry of the current folder; a double click activates it.
pub(super) struct EntryRow {
    key: String,
    path: PathBuf,
    kind: EntryKind,
    /// The listing entry the row shows, to notice when a refresh replaced it.
    entry: DirectoryEntry,
    hooks: Rc<Hooks>,
    children: Vec<Element>,
    /// The primary presses since the last double click.
    clicks: crate::ClickCounter,
    /// The failure text shown for an unreadable entry.
    failed: Option<String>,
}
impl EntryRow {
    pub(super) fn new(
        key: String,
        entry: &DirectoryEntry,
        details: [String; 2],
        hooks: Rc<Hooks>,
    ) -> Self {
        let name = visible_name(&entry.name().to_string_lossy());
        let failed = entry.error().map(|error| {
            crate::UiStrings::english().format(crate::UiMessage::EntryFailed {
                name: &name,
                reason: error.message(),
            })
        });
        // A row has the list's fixed height, so its text stays on one line:
        // a name keeps its start and its ending, which tells the file type.
        let label = match (failed.clone(), entry.kind()) {
            (Some(text), _) => failure_label(text),
            (None, EntryKind::Directory) => Label::new(name).leading_icon(Icon::Folder),
            (None, EntryKind::Symlink(target)) => Label::new(name)
                .leading_icon(match target {
                    LinkTarget::Directory => Icon::Folder,
                    LinkTarget::Broken => Icon::Error,
                    _ => Icon::File,
                })
                .trailing_icon(Icon::Link),
            (None, _) => Label::new(name).leading_icon(Icon::File),
        };
        // A failure label already ends in an ellipsis.
        let label = if failed.is_some() {
            label
        } else {
            label.overflow(crate::TextOverflow::MiddleEllipsis)
        };
        Self {
            key,
            path: entry.path().to_owned(),
            kind: entry.kind(),
            entry: entry.clone(),
            hooks,
            children: vec![
                Element::new("name", label),
                Element::new("size", detail_label(&details[0])),
                Element::new("modified", detail_label(&details[1])),
            ],
            clicks: crate::ClickCounter::new(),
            failed,
        }
    }
}

/// A size or time in a row, muted and on one line.
fn detail_label(text: &str) -> Label {
    Label::new(text.to_owned())
        .color_role(ColorRole::Muted)
        .overflow(crate::TextOverflow::Ellipsis)
}

/// The label of an entry that could not be read, on one line in the row's
/// fixed height, as it is after a string-table replacement too.
fn failure_label(text: String) -> Label {
    Label::new(text)
        .leading_icon(Icon::Error)
        .color_role(ColorRole::Error)
        .overflow(crate::TextOverflow::Ellipsis)
}
impl Component for EntryRow {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The name label is a described child, so the runtime reconciles it
        // with the new entry's text and icons. A press armed on the entry a
        // refresh replaced must not complete a double click on the new one.
        if self.entry != next.entry {
            self.clicks.reset();
        }
        self.key = next.key;
        self.path = next.path;
        self.kind = next.kind;
        self.entry = next.entry;
        self.hooks = next.hooks;
        self.failed = next.failed;
        // The update writes the failure text in the installed table again.
        Some(Invalidation::Paint)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Some(error) = self.entry.error() {
            let name = visible_name(&self.entry.name().to_string_lossy());
            let text = cx.strings()?.format(crate::UiMessage::EntryFailed {
                name: &name,
                reason: error.message(),
            });
            if self.failed.as_ref() != Some(&text) {
                // An unreadable entry has no size or time to show.
                cx.request_children(vec![
                    Element::new("name", failure_label(text.clone())),
                    Element::new("size", detail_label("")),
                    Element::new("modified", detail_label("")),
                ]);
                self.failed = Some(text);
            }
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        line_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        arrange_columns(cx, size).map(|_| ())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() != PointerKind::Press(PointerButton::Primary) || event.is_outside() {
            return Ok(InputOutcome::Ignored);
        }
        if self.clicks.press_event(cx, event) > Some(1) {
            // Acted on: four quick presses open twice.
            self.clicks.reset();
            self.hooks.activate(cx, &self.key)?;
            return Ok(InputOutcome::Handled);
        }
        // The list still selects the row and takes focus.
        Ok(InputOutcome::Ignored)
    }
    fn input_reset(&mut self) {
        self.clicks.reset();
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "path".into(),
            InspectValue::Text(self.path.to_string_lossy().into_owned()),
        );
        details.properties.insert(
            "kind".into(),
            InspectValue::Text(
                match self.kind {
                    EntryKind::Directory => "directory",
                    EntryKind::File => "file",
                    EntryKind::Symlink(_) => "symlink",
                    _ => "other",
                }
                .into(),
            ),
        );
        details
    }
}
