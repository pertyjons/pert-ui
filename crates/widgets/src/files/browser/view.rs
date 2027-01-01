//! The browser's components: the composed browser, its path bar and its rows.
use super::actions::{Actions, action_key};
use super::controller::Hooks;
use super::{
    DirectoryEntry, EntryColumn, EntryKind, EntrySort, FileBrowserController, LinkTarget,
    ListingError,
};
use crate::{
    ArrangeContext, Breadcrumb, BreadcrumbSegment, ColorRole, Column, Component, ComponentDetails,
    Constraints, Element, EventContext, Icon, InputOutcome, InspectValue, Invalidation, KeyCode,
    KeyEvent, KeyTransition, KeyboardState, Label, MeasureContext, PointerButton, PointerEvent,
    PointerKind, QuickPick, Rect, RegionLayout, Row, RuntimeError, SearchField, SemanticRole,
    SemanticValue, Semantics, Size, SizeLimits, SplitAxis, SplitPane, SplitSizing, TextStyle, Tree,
    UpdateContext, VirtualList,
};
use crate::{
    Modifiers, StringRole, TextSource,
    shared::{
        adopt::{adopt, adopt_source},
        axis::Axis,
        caption::Caption,
        chrome::focus_ring,
        press::Press,
        support::{centered, only_child_limits},
    },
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
/// With [`Self::actions`] the user can also type a path, show or leave out
/// hidden entries and ask the host for the current folder again, each with a
/// button beside the path and a key that works anywhere in the browser. They
/// are keyed `type-path`, `show-hidden` and `refresh` under `actions`.
///
/// The tree and the titles with the list (key `files`) sit in a
/// [`SplitPane`] (key `panes`), which the user can resize and the workspace
/// remembers. Typing in the tree or the list
/// [finds a row](crate::VirtualList::find_by_typing) by the start of its name,
/// and Backspace there opens the parent folder; the filter field keeps Backspace for editing. Rows are keyed by path through the controller, so the
/// tree keeps expansion and selection, and the list its selection, when a
/// listing changes. Inspection reports the browser as a
/// [`SemanticRole::Group`] named "File browser", or by its element's label
/// when it has one, whose value is the current folder.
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
/// [`Self::actions`] follows the same rule.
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
/// The parts' texts follow the installed string table. Incoming browser descriptions supply no replacement
/// child bindings; all parts continue to use the mounted controller.
#[must_use]
pub struct FileBrowser {
    controller: FileBrowserController,
    row_height: crate::RowHeight,
    folder_filter: Option<crate::Permission>,
    actions: Option<crate::Permission>,
    sizing: SplitSizing,
    name: Caption,
    current: String,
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
            actions: None,
            sizing: SplitSizing::EQUAL,
            name: Caption::new(controller.text(StringRole::FileBrowserName)),
            current: String::new(),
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
    /// Offers the actions beside the path, each with a key that works while
    /// focus is anywhere in the browser:
    ///
    /// - Type a path: Ctrl+L, or Cmd+L on macOS. A field opens below the path
    ///   with the current folder in it, and under it the folders the text may
    ///   continue with. Enter goes to the path, or to the folder highlighted
    ///   with Up and Down. For a file it opens the folder that holds it and
    ///   makes the file active. The browser moves only once the host has listed
    ///   the folder: a path that cannot be opened brings the field back with a
    ///   message, and the browser stays. Escape closes the field. A path without
    ///   a root starts at the current folder, and `~` is the folder given to
    ///   [`FileBrowserController::set_home`](super::FileBrowserController::set_home).
    ///   Suggestions ask the host for a folder it has not listed.
    /// - Show or leave out hidden entries, as
    ///   [`FileBrowserController::set_show_hidden`](super::FileBrowserController::set_show_hidden)
    ///   does: Ctrl+H, or Cmd+Shift+. on macOS.
    /// - Ask the host for the current folder again, as
    ///   [`FileBrowserController::refresh`](super::FileBrowserController::refresh)
    ///   does: F5, or Cmd+R on macOS.
    ///
    /// Without this option the browser has none of them, and the keys are left
    /// to the application's own commands.
    ///
    /// While the permission denies them, they are not shown and their keys are
    /// left alone. Repeated calls combine restrictions. Whether the browser has
    /// them is fixed when it mounts; a later description of a browser mounted
    /// with them replaces the permission, and one without them denies it.
    ///
    /// ```
    /// use pert_ui_widgets::{FileBrowser, FileBrowserController, IntoElement, ListSelection,
    ///     Runtime, SelectionMode};
    /// let ui = Runtime::with_fonts(pert_ui_widgets::FontSource::none());
    /// let files = FileBrowserController::new(&ui,
    ///     ListSelection::new(&ui, SelectionMode::Single), ["/"], |_| {})?;
    /// let _browser = FileBrowser::new(&files, 24.0)?.actions(true).key("files");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn actions(mut self, offered: impl Into<crate::Permission>) -> Self {
        self.actions = Some(self.actions.take().unwrap_or_default().and(offered));
        self
    }
    /// The browser's layout, whose texts follow the installed string table.
    fn parts(&self) -> Result<Element, crate::GeometryError> {
        let (controller, row_height) = (&self.controller, self.row_height);
        let folders = self.folders()?;
        let activate = controller.hooks();
        let list = VirtualList::new(controller.entries(), row_height)?
            .selection(controller.selection())
            .find_by_typing(true)
            .on_activate(move |cx, key| activate.activate(cx, key));
        let path = Element::new("path", PathBar::new(controller));
        let mut bar = vec![match &self.actions {
            None => path,
            Some(offered) => {
                let actions = Actions::new(controller, offered.clone());
                let going = controller.clone();
                let picker = QuickPick::new(controller.path_picker(), path, move |_, item| {
                    going.go_to_path(item)
                })
                .nonmodal()
                .text_entry()
                .placeholder(controller.text(StringRole::FileBrowserTypePath))
                .list_name(controller.text(StringRole::FileBrowserFolders))
                .default_name(StringRole::FileBrowserTypePath);
                let picker = Element::new("path-picker", picker).with_grow(1);
                let row = Row::new([picker, Element::new("actions", actions)]);
                Element::new("path-row", row).structural()
            }
        }];
        let filter = Element::new(
            "filter",
            SearchField::new(controller.filter())
                .placeholder(controller.text(StringRole::FileBrowserFilter)),
        )
        .with_label(controller.text(StringRole::FileBrowserFilter));
        let mut files = Vec::new();
        if self.folder_filter.is_some() {
            files.push(filter);
        } else {
            bar.push(filter);
        }
        files.push(
            Element::new("columns", EntryColumns::new(controller, row_height))
                .with_label(controller.text(StringRole::FileBrowserEntries)),
        );
        files.push(
            Element::new("entries", list)
                .with_label(controller.text(StringRole::FileBrowserEntries))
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
    /// The folder tree, inside its filter where the browser offers one.
    fn folders(&self) -> Result<Element, crate::GeometryError> {
        let controller = &self.controller;
        let hooks = controller.hooks();
        let tree = Tree::new(controller.tree(), self.row_height)?
            .find_by_typing(true)
            .on_activate(move |_, key| hooks.open_key(key));
        let name = controller.text(StringRole::FileBrowserFolders);
        let Some(offered) = &self.folder_filter else {
            return Ok(Element::new("folders", tree).with_label(name));
        };
        let filter = crate::CollectionFilter::with_query(
            controller.folder_filter(),
            controller.tree().clone(),
            Element::new("tree", tree).with_label(name),
        )
        .name(controller.text(StringRole::FileBrowserFolderFilter))
        .offered(offered.clone());
        Ok(Element::new("folders", filter))
    }
}
impl Component for FileBrowser {
    fn retain_initial_children(&self) -> bool {
        true
    }
    fn take_children(&mut self) -> Vec<Element> {
        let described = self.controller.current().get().and_then(|current| {
            self.current = current.to_string_lossy().into_owned();
            Ok(self.parts()?)
        });
        match described {
            Ok(parts) => vec![parts],
            Err(error) => {
                self.parts_error = Some(error);
                Vec::new()
            }
        }
    }
    fn check_description(&self) -> Result<(), RuntimeError> {
        self.parts_error.clone().map_or(Ok(()), Err)
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The controller and row height stay, and so does whether the parts
        // hold the folder filter field and the actions. Where they do, the
        // offer follows the description, and a description without one denies
        // it.
        let mut changed = adopt(&mut self.sizing, next.sizing);
        for (mine, next) in [
            (&mut self.folder_filter, next.folder_filter),
            (&mut self.actions, next.actions),
        ] {
            if let Some(mine) = mine {
                let offered = next.unwrap_or_else(crate::Permission::denied);
                changed |= adopt_source(mine, offered);
            }
        }
        self.redescribed |= changed;
        changed.then_some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.name.update_paint(cx)?;
        if self.redescribed {
            cx.request_children(vec![self.parts()?]);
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
        only_child_limits(cx)
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        // Arrow keys, Alt+arrows included, belong to the tree and the list, so
        // the parent folder is Backspace that no part of the browser used.
        if keyboard.control_key(event) == KeyCode::Backspace
            && event.transition == KeyTransition::Pressed
            && keyboard.chord_modifiers(event) == Modifiers::default()
        {
            self.controller.navigate_up()?;
            return Ok(InputOutcome::Handled);
        }
        match &self.actions {
            Some(offered) if offered.get()? => action_key(&self.controller, event, keyboard),
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .default_name(self.name.text())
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
    /// The text last seen in the picker over this path.
    typed: String,
    notifier: Option<crate::Notifier>,
}
impl PathBar {
    fn new(controller: &FileBrowserController) -> Self {
        Self {
            controller: controller.clone(),
            shown: None,
            typed: String::new(),
            notifier: None,
        }
    }
    /// The folders from the root holding `current`, or from the filesystem
    /// root, down to `current`.
    fn segments(&self, current: &Path) -> Vec<BreadcrumbSegment> {
        let root = super::root_of(current, self.controller.roots());
        let mut folders: Vec<&Path> = super::folders_up(current, root).collect();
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
        // Following the text writes the suggestions, which an update may not.
        let typed = cx.read_paint(&self.controller.path_picker().query())?;
        if self.typed != typed {
            self.typed = typed;
            self.notifier.get_or_insert_with(|| cx.notifier()).request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        self.controller.path_typed()
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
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

/// Places a row's or title's children: the name, then the size aligned to
/// its column's end and the time, each centered vertically. A column that is
/// left out is placed empty.
fn arrange_columns(cx: &mut ArrangeContext<'_>, size: Size) -> Result<Columns, RuntimeError> {
    let columns = Columns::across(size.width(), cx.measurement());
    for (index, column) in EntryColumn::ORDER.into_iter().enumerate().take(cx.len()) {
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
        let y = centered(size.height(), measured.height());
        cx.place(
            index,
            Rect::new(x, y, width, measured.height().min(size.height()))?,
        )?;
    }
    Ok(columns)
}

/// A row saying why the list or a folder shows no entries, on one line in the
/// list's fixed row height, however long the message is.
fn notice_label(text: impl Into<TextSource>) -> Label {
    Label::new(text)
        .style(TextStyle::Caption)
        .overflow(crate::TextOverflow::Ellipsis)
}
/// A loading or empty row, which has no path.
pub(super) fn notice(key: &str, text: TextSource) -> Element {
    Element::new(key, notice_label(text).color_role(ColorRole::Muted))
}
/// The row of a folder whose listing failed.
pub(super) fn failure(key: &str, error: &ListingError) -> Element {
    let label = notice_label(error.message().to_owned())
        .leading_icon(Icon::Error)
        .color_role(ColorRole::Error);
    Element::new(key, label)
}

// Presentation alone escapes whitespace and hard breaks; filtering and identities
// continue to use the original name and canonical path.
pub(super) fn visible_name(name: &str) -> String {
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
    pub(super) fn new(path: PathBuf, hooks: Rc<Hooks>) -> Self {
        let name = visible_name(&super::display_name(&path));
        Self {
            path,
            hooks,
            children: vec![Element::new(
                "name",
                // One line in the tree's fixed row height.
                Label::new(name)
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
        only_child_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let measured = cx.measure(0, Constraints::new(Some(size.width()), None)?)?;
        let y = centered(size.height(), measured.height());
        let height = measured.height().min(size.height());
        cx.place(0, Rect::new(0.0, y, size.width(), height)?)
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
    /// The titles' texts in the order of [`EntryColumn::ORDER`], for inspection.
    titles: [Caption; 3],
    /// The sort the titles were last described with.
    sort: Option<EntrySort>,
    /// Where the last arrangement put the columns, for presses and
    /// inspection; `None` before the first arrangement.
    columns: std::cell::Cell<Option<Columns>>,
    /// The height of the last arrangement.
    height: std::cell::Cell<f32>,
    /// The press in progress, which sorts only over the title it began on.
    press: Press<EntryColumn>,
    /// The title the keyboard acts on, moved with Left and Right.
    current: EntryColumn,
}
impl EntryColumns {
    /// The titles are requested by the update, which reads the sort and the
    /// string table, so a new description of the browser describes none.
    fn new(controller: &FileBrowserController, row_height: crate::RowHeight) -> Self {
        Self {
            controller: controller.clone(),
            row_height,
            titles: EntryColumn::ORDER.map(|column| Caption::new(controller.text(column.title()))),
            sort: None,
            columns: std::cell::Cell::new(None),
            height: std::cell::Cell::new(0.0),
            press: Press::default(),
            current: EntryColumn::Name,
        }
    }
    /// The titles shown now, in order: the name always, and each detail
    /// column while it fits.
    fn shows(&self, column: EntryColumn) -> bool {
        let columns = self.columns.get();
        column == EntryColumn::Name || columns.is_some_and(|it| it.slot(column).is_some())
    }
    fn shown_columns(&self) -> Vec<EntryColumn> {
        let columns = EntryColumn::ORDER.into_iter();
        columns.filter(|column| self.shows(*column)).collect()
    }
    /// The keyboard's title, or the name when its column is left out.
    fn current(&self) -> EntryColumn {
        if self.shows(self.current) {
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
    /// The titles, the sorted one with an arrow.
    fn labels(&self, sort: EntrySort) -> Vec<Element> {
        EntryColumn::ORDER
            .into_iter()
            .zip(&self.titles)
            .map(|(column, title)| {
                let label = Label::new(title.source().clone())
                    .style(TextStyle::Caption)
                    .color_role(ColorRole::Muted)
                    .overflow(crate::TextOverflow::Ellipsis);
                let label = match sort.direction {
                    _ if sort.column != column => label,
                    crate::SortDirection::Ascending => label.trailing_icon(Icon::ChevronUp),
                    crate::SortDirection::Descending => label.trailing_icon(Icon::ChevronDown),
                };
                Element::new(column.word(), label)
            })
            .collect()
    }
    /// The column whose title is at `x`, in local pixels.
    fn column_at(&self, x: f32) -> Option<EntryColumn> {
        let columns = self.columns.get()?;
        EntryColumn::ORDER.into_iter().find(|column| {
            columns
                .slot(*column)
                .is_some_and(|(start, width)| x >= start && x < start + width)
        })
    }
    /// The visible bounds of `column`'s title, if it has any.
    fn title_rect(&self, column: EntryColumn) -> Option<Rect> {
        let (x, width) = self.columns.get()?.slot(column)?;
        let height = self.height.get();
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        Rect::new(x, 0.0, width, height).ok()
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
        self.press.settle(cx, true);
        for title in &mut self.titles {
            title.update(cx)?;
        }
        let sort = cx.read(&self.controller.sort())?;
        if adopt(&mut self.sort, Some(sort)) {
            cx.request_children(self.labels(sort));
            cx.request_layout();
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
        // Only a press on a title is the titles' own, and the release that
        // ends it. A held Enter or Space owns the gesture: the pointer neither
        // arms nor moves the title it will sort.
        let starts = event.kind() == PointerKind::Press(PointerButton::Primary)
            && column.is_some()
            && !event.is_outside();
        if !starts && self.press.part().is_none() {
            return Ok(InputOutcome::Ignored);
        }
        let (chosen, _) = self.press.pointer_on(cx, event, true, column)?;
        if let Some(pressed) = self.press.part() {
            self.current = *pressed;
        }
        if let Some(column) = chosen {
            self.sort_by(column)?;
        }
        let ends = event.kind() == PointerKind::Release(PointerButton::Primary);
        Ok(if starts || ends {
            InputOutcome::Handled
        } else {
            InputOutcome::Ignored
        })
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if let Some(forward) = Axis::Horizontal.arrow(keyboard.control_key(event))
            && keyboard.chord_modifiers(event) == Modifiers::default()
        {
            // The title an armed press or key will sort stays put.
            if event.transition == KeyTransition::Pressed && !self.press.pressed() {
                let shown = self.shown_columns();
                let current = self.current();
                // The current title is always one of those shown.
                let at = shown
                    .iter()
                    .position(|column| *column == current)
                    .unwrap_or(0);
                let next = if forward {
                    at + 1
                } else {
                    at.saturating_sub(1)
                };
                if let Some(column) = shown.get(next) {
                    self.current = *column;
                }
                cx.invalidate(Invalidation::Paint);
            }
            return Ok(InputOutcome::Handled);
        }
        // The keys sort by the title that is current when they are released,
        // since a held one does not stop the columns from changing.
        let (released, outcome) = self.press.keyboard(cx, event, keyboard, true);
        if released {
            self.sort_by(self.current())?;
        }
        Ok(outcome)
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn paint(&self, painter: &mut crate::Painter) -> Result<(), crate::DrawError> {
        match self.title_rect(self.current()) {
            Some(rect) if self.press.focused() => focus_ring(painter, rect),
            _ => Ok(()),
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let Some(sort) = self.sort else {
            return ComponentDetails::default();
        };
        // A title whose column is left out is still reported, so the sort
        // stays readable, but without bounds to press.
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Table).items(
                    EntryColumn::ORDER
                        .into_iter()
                        .zip(&self.titles)
                        .map(|(column, title)| {
                            let item = crate::SemanticItem::new(title.text())
                                .selected(sort.column == column);
                            match self.title_rect(column) {
                                Some(rect) => item
                                    .action(crate::SemanticAction::Select)
                                    .local_bounds(rect),
                                None => item,
                            }
                        }),
                ),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// An entry of the current folder; a double click activates it.
pub(super) struct EntryRow {
    key: String,
    /// The listing entry the row shows, to notice when a refresh replaced it.
    entry: DirectoryEntry,
    /// The entry's size and time as the row shows them.
    details: [String; 2],
    hooks: Rc<Hooks>,
    /// Whether the labels show something else than the fields above.
    stale: bool,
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
        Self {
            key,
            entry: entry.clone(),
            details,
            hooks,
            stale: true,
            clicks: crate::ClickCounter::new(),
            failed: None,
        }
    }
}

/// What the row of an entry that failed with `error` says instead of the name
/// alone.
fn failed(entry: &DirectoryEntry, error: &ListingError, strings: &crate::UiStrings) -> String {
    strings.format(crate::UiMessage::EntryFailed {
        name: &visible_name(&entry.name().to_string_lossy()),
        reason: error.message(),
    })
}

/// An entry's name or failure, size and time. A row has the list's fixed
/// height, so each text stays on one line; a name keeps its start and its
/// ending, which tells the file type.
fn entry_labels(
    entry: &DirectoryEntry,
    failed: Option<String>,
    [size, modified]: [String; 2],
) -> Vec<Element> {
    let named = |icon| {
        Label::new(visible_name(&entry.name().to_string_lossy()))
            .leading_icon(icon)
            .overflow(crate::TextOverflow::MiddleEllipsis)
    };
    let name = match (failed, entry.kind()) {
        (Some(text), _) => Label::new(text)
            .leading_icon(Icon::Error)
            .color_role(ColorRole::Error)
            .overflow(crate::TextOverflow::Ellipsis),
        (None, EntryKind::Directory) => named(Icon::Folder),
        (None, EntryKind::Symlink(target)) => named(match target {
            LinkTarget::Directory => Icon::Folder,
            LinkTarget::Broken => Icon::Error,
            _ => Icon::File,
        })
        .trailing_icon(Icon::Link),
        (None, _) => named(Icon::File),
    };
    let detail = |text| {
        Label::new(text)
            .color_role(ColorRole::Muted)
            .overflow(crate::TextOverflow::Ellipsis)
    };
    vec![
        Element::new(EntryColumn::Name.word(), name),
        Element::new(EntryColumn::Size.word(), detail(size)),
        Element::new(EntryColumn::Modified.word(), detail(modified)),
    ]
}
impl Component for EntryRow {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // A press armed on the entry a refresh replaced must not complete a
        // double click on the new one.
        let entry = adopt(&mut self.entry, next.entry);
        if entry {
            self.clicks.reset();
        }
        self.key = next.key;
        self.hooks = next.hooks;
        self.stale |= entry | adopt(&mut self.details, next.details);
        self.stale.then_some(Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // Only the row of an unreadable entry has a text of the library's.
        let failed = match self.entry.error() {
            Some(error) => Some(failed(&self.entry, error, &cx.strings()?)),
            None => None,
        };
        self.stale |= adopt(&mut self.failed, failed);
        if std::mem::take(&mut self.stale) {
            let (failed, details) = (self.failed.clone(), self.details.clone());
            cx.request_children(entry_labels(&self.entry, failed, details));
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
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
            InspectValue::Text(self.entry.path().to_string_lossy().into_owned()),
        );
        details.properties.insert(
            "kind".into(),
            InspectValue::Text(
                match self.entry.kind() {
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
