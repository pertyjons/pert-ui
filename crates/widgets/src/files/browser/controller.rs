//! The browser's state: navigation, listings, requests and keys.
mod path;

use super::view::{EntryRow, FolderRow, failure, notice};
use super::{
    CurrentListing, DirectoryEntry, DirectoryRequest, DirectoryResponse, EntryColumn, EntryList,
    EntrySort, FileBrowserError, ListingDelivery, ListingError, folders_up, parent_folder,
    path_starts_with, root_of,
};
use crate::{
    EventContext, ListItems, ListSelection, ListSource, ReadSignal, RequestTracker, RuntimeError,
    SelectionMode, Signal, SortDirection, StringRole, TextSource, TicketStatus, TreeController,
    TreeItems, TreeSource, UiSettings, shared::handler_slot::HandlerSlot,
};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

type RequestFn = Box<dyn FnMut(DirectoryRequest)>;
type OpenFn = dyn FnMut(&mut EventContext, &DirectoryEntry) -> Result<(), RuntimeError>;
/// Code of the application's that the entry derivation calls, cloned out for
/// the call so none runs while the cell is borrowed.
type Installed<F> = RefCell<Option<Rc<F>>>;

/// What the rows of both lists are made from, whatever the listings hold.
struct RowParts {
    /// Placeholder rows take their texts from here, following the installed
    /// string table, so another table relabels them without a new source.
    settings: UiSettings,
    roots: Rc<[PathBuf]>,
    paths: RefCell<Paths>,
    /// Expanded folders shown without a listing; the browser requests them.
    wanted: RefCell<BTreeSet<PathBuf>>,
    hooks: Rc<Hooks>,
    /// Which entries the list shows.
    predicate: Installed<dyn Fn(&DirectoryEntry) -> bool>,
    /// How the modified column shows a time.
    format: Installed<dyn Fn(std::time::SystemTime) -> String>,
}

/// The entry list's rows and the entries they show, from one evaluation.
#[derive(Clone, PartialEq)]
struct EntryView {
    source: ListSource,
    shown: EntryList,
}

/// Row keys for paths: each path the browser has met gets a number once, and
/// its key is `p` and that number. A key therefore never depends on how a
/// path's name looks, and a path that is not UTF-8 keeps a key of its own.
#[derive(Default)]
pub(super) struct Paths {
    ids: HashMap<PathBuf, usize>,
    paths: Vec<PathBuf>,
}
impl Paths {
    pub(super) fn key(&mut self, path: &Path) -> String {
        let id = match self.ids.get(path) {
            Some(id) => *id,
            None => {
                let id = self.paths.len();
                self.paths.push(path.to_owned());
                self.ids.insert(path.to_owned(), id);
                id
            }
        };
        Self::row_key(id)
    }
    fn known_key(&self, path: &Path) -> Option<String> {
        self.ids.get(path).copied().map(Self::row_key)
    }
    pub(super) fn path(&self, key: &str) -> Option<&PathBuf> {
        let id = key.strip_prefix('p')?.parse().ok()?;
        // Only the key given out names the path, not another spelling of its
        // number.
        self.paths.get(id).filter(|_| key == Self::row_key(id))
    }
    fn row_key(id: usize) -> String {
        format!("p{id}")
    }
}

/// A subdirectory as the folder tree knows it.
#[derive(Clone, Debug)]
struct Subfolder {
    path: PathBuf,
    hidden: bool,
}

/// What the browser knows about one directory.
#[derive(Clone, Debug)]
enum Listing {
    /// Its entries in display order, and the subdirectories the folder tree
    /// can show, in the same order.
    Loaded {
        entries: Rc<[DirectoryEntry]>,
        folders: Rc<[Subfolder]>,
    },
    /// Why it could not be listed.
    Failed(ListingError),
}
impl Listing {
    fn new(directory: &Path, listing: Result<Vec<DirectoryEntry>, ListingError>) -> Self {
        let mut entries = match listing {
            Ok(entries) => entries,
            Err(error) => return Self::Failed(error),
        };
        // Directories first, then by name ignoring case, then by the exact
        // name, so the order is total and does not depend on the host's.
        entries.sort_by(|a, b| {
            folders_first(a, b)
                .then_with(|| {
                    let (x, y) = (a.name.to_string_lossy(), b.name.to_string_lossy());
                    x.to_lowercase().cmp(&y.to_lowercase())
                })
                .then_with(|| a.name.cmp(&b.name))
        });
        // A path is a row's identity: a repeat would give two rows one key,
        // and the directory itself would make it its own child.
        let mut seen = BTreeSet::new();
        entries.retain(|entry| entry.path != directory && seen.insert(entry.path.clone()));
        let folders = entries
            .iter()
            .filter(|entry| entry.kind == super::EntryKind::Directory)
            .map(|entry| Subfolder {
                path: entry.path.clone(),
                hidden: entry.hidden,
            })
            .collect();
        Self::Loaded {
            entries: entries.into(),
            folders,
        }
    }
}

/// Two listings are the same when they share their entries or failed alike.
impl PartialEq for Listing {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Loaded { entries: a, .. }, Self::Loaded { entries: b, .. }) => Rc::ptr_eq(a, b),
            (Self::Failed(a), Self::Failed(b)) => a == b,
            _ => false,
        }
    }
}

/// Every listing the browser holds, replaced as a whole when one arrives, so
/// signals compare it by allocation.
#[derive(Clone, Debug, Default)]
struct Listings(Rc<BTreeMap<PathBuf, Listing>>);
impl PartialEq for Listings {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What the entry list shows. Listings of other folders leave it equal, and
/// the list then keeps its source.
#[derive(PartialEq)]
struct EntryQuery {
    directory: PathBuf,
    listing: Option<Listing>,
    filter: String,
    /// The revision of the predicate and time format the rows were built
    /// under.
    revision: u64,
    sort: EntrySort,
    /// Whether hidden entries show.
    hidden: bool,
}

/// Which hidden folders the tree shows.
#[derive(Clone)]
enum HiddenFolders {
    All,
    /// Only those on the way to the folder shown, so the tree always has a row
    /// for it.
    Above(PathBuf),
}

/// The folder tree over the listings at one moment.
struct Folders {
    parts: Rc<RowParts>,
    listings: Listings,
    hidden: HiddenFolders,
}
impl Folders {
    fn shows(&self, folder: &Subfolder) -> bool {
        !folder.hidden
            || match &self.hidden {
                HiddenFolders::All => true,
                HiddenFolders::Above(current) => path_starts_with(current, &folder.path),
            }
    }
    /// The row keys of the `folders` the tree shows, in their order.
    fn keys(&self, folders: &[Subfolder]) -> Vec<String> {
        let shown = folders.iter().filter(|folder| self.shows(folder));
        self.parts.keys(shown.map(|folder| folder.path.as_path()))
    }
}
const LOADING: &str = "loading:";
const FAILED: &str = "error:";
impl TreeItems for Folders {
    fn roots(&self) -> Vec<String> {
        self.parts
            .keys(self.parts.roots.iter().map(PathBuf::as_path))
    }
    fn children(&self, key: &str) -> Vec<String> {
        let Some(path) = self.parts.path(key) else {
            return Vec::new();
        };
        match self.listings.0.get(&path) {
            Some(Listing::Loaded { folders, .. }) => self.keys(folders),
            Some(Listing::Failed(_)) => vec![format!("{FAILED}{key}")],
            None => {
                self.parts.wanted.borrow_mut().insert(path);
                vec![format!("{LOADING}{key}")]
            }
        }
    }
    fn can_expand(&self, key: &str) -> bool {
        // Only folders are nodes, so every path key can expand until its
        // listing shows it has no subfolders; no listing is needed to answer.
        let paths = self.parts.paths.borrow();
        let Some(path) = paths.path(key) else {
            return false;
        };
        !matches!(self.listings.0.get(path), Some(Listing::Loaded { folders, .. }) if !folders.iter().any(|folder| self.shows(folder)))
    }
    fn text(&self, key: &str) -> Option<String> {
        // Placeholder rows are not folders and match nothing.
        let paths = self.parts.paths.borrow();
        Some(super::display_name(paths.path(key)?))
    }
    fn known_children(&self, key: &str) -> Option<Vec<String>> {
        // Only what a listing already delivered; an unlisted folder is not
        // asked for, so filtering starts no request.
        let path = self.parts.path(key)?;
        Some(match self.listings.0.get(&path)? {
            Listing::Loaded { folders, .. } => self.keys(folders),
            Listing::Failed(_) => Vec::new(),
        })
    }
    fn build(&self, key: &str) -> Option<crate::RowItem> {
        if let Some(folder) = key.strip_prefix(LOADING) {
            self.parts.path(folder)?;
            let text = self.parts.text(StringRole::FileBrowserLoading);
            return Some(notice(key, text).into());
        }
        if let Some(folder) = key.strip_prefix(FAILED) {
            return match self.listings.0.get(&self.parts.path(folder)?)? {
                Listing::Failed(error) => Some(failure(key, error).into()),
                Listing::Loaded { .. } => None,
            };
        }
        Some(FolderRow::new(self.parts.path(key)?, self.parts.hooks.clone()).into())
    }
}

/// One row of the entry list.
enum EntryLine {
    Entry {
        key: String,
        entry: DirectoryEntry,
        /// The size and modified texts the row shows.
        details: [String; 2],
    },
    /// Stands in for the entries of a folder that shows none.
    Notice {
        key: &'static str,
        text: TextSource,
    },
    Failure(ListingError),
}
impl EntryLine {
    fn key(&self) -> &str {
        match self {
            Self::Entry { key, .. } => key,
            Self::Notice { key, .. } => key,
            Self::Failure(_) => "error",
        }
    }
}
/// The entry list over one directory's listing and filter.
struct Entries {
    lines: Vec<EntryLine>,
    index: HashMap<String, usize>,
    hooks: Rc<Hooks>,
}
impl ListItems for Entries {
    fn len(&self) -> usize {
        self.lines.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        self.lines.get(index).map(|line| line.key().to_owned())
    }
    fn build(&self, index: usize) -> Option<crate::RowItem> {
        Some(match self.lines.get(index)? {
            EntryLine::Entry {
                key,
                entry,
                details,
            } => EntryRow::new(key.clone(), entry, details.clone(), self.hooks.clone()).into(),
            EntryLine::Notice { key, text } => notice(key, text.clone()).into(),
            line @ EntryLine::Failure(error) => failure(line.key(), error).into(),
        })
    }
    fn text(&self, index: usize) -> Option<String> {
        match self.lines.get(index)? {
            EntryLine::Entry { entry, .. } => Some(entry.name.to_string_lossy().into_owned()),
            // Bound placeholder messages are supplied by mounted presentation;
            // searching unmounted rows needs no signal reads or translation work.
            EntryLine::Notice { .. } | EntryLine::Failure(_) => None,
        }
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }
}
/// Directories before everything else.
fn folders_first(a: &DirectoryEntry, b: &DirectoryEntry) -> Ordering {
    b.opens_as_directory().cmp(&a.opens_as_directory())
}
/// Orders `entries`, which are in name order with directories first, by
/// `sort`: directories stay first, unknown values come last and equal values
/// keep name order.
fn sort_entries(entries: &mut [DirectoryEntry], sort: EntrySort) {
    // A known value before an unknown one, whichever the direction.
    fn known<T: Ord>(a: Option<T>, b: Option<T>, direction: SortDirection) -> Ordering {
        match (a, b) {
            (Some(a), Some(b)) => direction.apply(a.cmp(&b)),
            (a, b) => b.is_some().cmp(&a.is_some()),
        }
    }
    // Stable, so equal values keep the name order they arrive in.
    let mut sort_by = |values: fn(&DirectoryEntry, &DirectoryEntry, SortDirection) -> Ordering| {
        entries.sort_by(|a, b| folders_first(a, b).then_with(|| values(a, b, sort.direction)));
    };
    match sort.column {
        EntryColumn::Size => sort_by(|a, b, direction| known(a.size, b.size, direction)),
        EntryColumn::Modified => {
            sort_by(|a, b, direction| known(a.modified, b.modified, direction));
        }
        EntryColumn::Name if sort.direction == SortDirection::Descending => {
            // Each group reversed in place, so directories stay first.
            let folders = entries.partition_point(DirectoryEntry::opens_as_directory);
            let (folders, others) = entries.split_at_mut(folders);
            folders.reverse();
            others.reverse();
        }
        EntryColumn::Name => {}
    }
}

impl RowParts {
    fn text(&self, role: StringRole) -> TextSource {
        self.settings.library_text(None, role)
    }
    /// The row keys of `paths`, in their order.
    fn keys<'a>(&self, paths: impl Iterator<Item = &'a Path>) -> Vec<String> {
        let mut known = self.paths.borrow_mut();
        paths.map(|path| known.key(path)).collect()
    }
    /// The path a row key names; none for a placeholder row.
    fn path(&self, key: &str) -> Option<PathBuf> {
        self.paths.borrow().path(key).cloned()
    }
    fn folders(self: &Rc<Self>, listings: Listings, hidden: HiddenFolders) -> TreeSource {
        TreeSource::new(Folders {
            parts: self.clone(),
            listings,
            hidden,
        })
    }
    /// The size and modified texts of `entry`'s row; an unreadable entry's row
    /// shows its failure instead.
    fn details(&self, entry: &DirectoryEntry) -> [String; 2] {
        if entry.error().is_some() {
            return Default::default();
        }
        let format = self.format.borrow().clone();
        let modified = entry.modified.map(|time| match format {
            Some(format) => format(time),
            None => super::format_time_utc(time),
        });
        [
            entry.size.map(super::format_size).unwrap_or_default(),
            modified.unwrap_or_default(),
        ]
    }
    /// The entries of `listing` that pass the filter and the predicate, in the
    /// order of the sort, and whether hidden ones that pass were left out.
    fn passing(&self, listing: &Rc<[DirectoryEntry]>, query: &EntryQuery) -> (EntryList, bool) {
        let needle = query.filter.trim().to_lowercase();
        let predicate = self.predicate.borrow().clone();
        let named = |entry: &DirectoryEntry| {
            needle.is_empty()
                || entry
                    .name
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
        };
        let mut passing: Vec<DirectoryEntry> = listing
            .iter()
            .filter(|entry| predicate.as_ref().is_none_or(|passes| passes(entry)) && named(entry))
            .cloned()
            .collect();
        let found = passing.len();
        passing.retain(|entry| query.hidden || !entry.hidden);
        let left_out = passing.len() < found;
        // The listing's own allocation when the list shows it unchanged.
        if passing.len() == listing.len() && query.sort == EntrySort::default() {
            return (EntryList(listing.clone()), left_out);
        }
        sort_entries(&mut passing, query.sort);
        (EntryList(passing.into()), left_out)
    }
    /// The entry list's rows for `query`.
    fn view(&self, query: &EntryQuery) -> EntryView {
        let (shown, left_out) = match &query.listing {
            Some(Listing::Loaded { entries, .. }) => self.passing(entries, query),
            Some(Listing::Failed(_)) | None => Default::default(),
        };
        let instead = |key, role| {
            let text = self.text(role);
            vec![EntryLine::Notice { key, text }]
        };
        let lines = match &query.listing {
            None => instead("loading", StringRole::FileBrowserLoading),
            Some(Listing::Failed(error)) => vec![EntryLine::Failure(error.clone())],
            Some(Listing::Loaded { entries, .. }) if entries.is_empty() => {
                instead("empty", StringRole::FileBrowserEmptyFolder)
            }
            Some(Listing::Loaded { .. }) if shown.is_empty() && left_out => {
                instead("empty", StringRole::FileBrowserOnlyHidden)
            }
            Some(Listing::Loaded { .. }) if shown.is_empty() => {
                instead("empty", StringRole::FileBrowserNoMatches)
            }
            Some(Listing::Loaded { .. }) => shown
                .iter()
                .map(|entry| EntryLine::Entry {
                    // The format is the application's code, so the path
                    // table is borrowed only for the key.
                    details: self.details(entry),
                    key: self.paths.borrow_mut().key(&entry.path),
                    entry: entry.clone(),
                })
                .collect(),
        };
        let index = lines
            .iter()
            .enumerate()
            .map(|(index, line)| (line.key().to_owned(), index))
            .collect();
        EntryView {
            source: ListSource::new(Entries {
                lines,
                index,
                hooks: self.hooks.clone(),
            }),
            shown,
        }
    }
}

/// What a row calls back into when it is activated. The rows of both lists
/// hold it, so it refers to the controller only weakly.
#[derive(Default)]
pub(super) struct Hooks {
    controller: RefCell<std::rc::Weak<Inner>>,
}
impl Hooks {
    fn with(
        &self,
        run: impl FnOnce(FileBrowserController) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let controller = self.controller.borrow().upgrade();
        controller.map_or(Ok(()), |inner| run(FileBrowserController(inner)))
    }
    /// A folder row was chosen: show that folder.
    pub(super) fn open_folder(&self, path: &Path) -> Result<(), RuntimeError> {
        self.with(|controller| controller.navigate(path))
    }
    /// A folder or breadcrumb segment was chosen by key: show that folder.
    pub(super) fn open_key(&self, key: &str) -> Result<(), RuntimeError> {
        self.with(|controller| match controller.path_of(key) {
            Some(path) => controller.navigate(path),
            None => Ok(()),
        })
    }
    /// An entry was activated: open a directory, or hand anything else to the
    /// application.
    pub(super) fn activate(&self, cx: &mut EventContext, key: &str) -> Result<(), RuntimeError> {
        self.with(|controller| controller.activate(cx, key))
    }
}

pub(super) struct Inner {
    parts: Rc<RowParts>,
    current: Signal<PathBuf>,
    listings: Signal<Listings>,
    filter: Signal<String>,
    folder_filter: Signal<String>,
    tree: TreeController,
    selection: ListSelection,
    entries: ReadSignal<ListSource>,
    shown: ReadSignal<EntryList>,
    listing: ReadSignal<CurrentListing>,
    /// Advances when a predicate or a time format is installed or cleared.
    revision: Signal<u64>,
    sort: Signal<EntrySort>,
    show_hidden: Signal<bool>,
    /// The latest request for each directory still wanted, its generation and
    /// this controller's identity in its requests.
    requests: RequestTracker<PathBuf>,
    /// Requests made and not yet handed to the host.
    queue: RefCell<Vec<DirectoryRequest>>,
    request: RefCell<RequestFn>,
    open: HandlerSlot<OpenFn>,
    path: path::PathEntry,
}

/// Application-owned state of a [`FileBrowser`](super::FileBrowser): the folder
/// shown, every listing received, the filter and the entry selection, and the
/// channel through which the browser asks the host for listings.
///
/// The controller performs no filesystem I/O and starts no thread. When it
/// needs a directory listed it calls the host's request callback with a
/// [`DirectoryRequest`]; the host lists the directory where it likes, normally
/// on a worker thread with [`list_directory`](super::list_directory), and gives
/// the [`DirectoryResponse`] back to [`Self::deliver`] on the UI thread, usually
/// through a [`Mailbox`](crate::Mailbox) handler. The browser shows a loading
/// row until the listing arrives, and an error row, never an empty folder, when
/// it failed.
///
/// A directory is requested when it becomes the current one, every time, so
/// entering a folder shows fresh entries, and when its folder is expanded in
/// the tree while the browser has no listing for it. A response is applied
/// only while its request is the latest for that directory and the browser
/// still wants the directory, because it is the current one, the tree shows
/// its folder expanded (it and every folder above it are expanded) or a path the
/// user types waits for it; otherwise [`Self::deliver`] drops it as
/// [`ListingDelivery::Stale`]. A request the host never answers leaves its
/// directory loading until it is requested again, for example by
/// [`Self::refresh`]. Failures are never hidden: a refused signal read while
/// the browser decides what to request fails the method or the browser's
/// update, and once the controller has issued `u64::MAX` requests every
/// further request fails with `Exhausted` instead of leaving a folder loading
/// without a request.
///
/// Identity is by path. Rows are keyed by a number the controller gives each
/// path it meets, not by the path's text, so a name that is not UTF-8 stays
/// exact and distinct; [`Self::path_of`] maps a key back. The table of paths
/// and the listings received grow with the folders visited and are released
/// with the controller; nothing is evicted. The entry
/// list shows directories first, then everything else, each ordered by
/// [`Self::sort`], by name ignoring case until the user picks another
/// column. A response for another folder keeps the current entry list
/// and its measurements when its directory, listing and query are unchanged.
/// The folder tree still updates independently. The tree shows directories
/// only, not symbolic links,
/// so it never follows a link back to an ancestor.
///
/// Every method is for application and event code on the UI thread and fails
/// like a signal write during an update, layout or paint. Clones share the
/// same state.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     DirectoryEntry, EntryKind, Element, FileBrowser, FileBrowserController, ListSelection,
///     ListingDelivery, Runtime, SelectionMode,
/// };
/// use std::{cell::RefCell, rc::Rc};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// // A real host sends requests to a worker; this one keeps them.
/// let requests = Rc::new(RefCell::new(Vec::new()));
/// let queue = requests.clone();
/// let controller = FileBrowserController::new(
///     &ui,
///     ListSelection::new(&ui, SelectionMode::Single),
///     ["/projects"],
///     move |request| queue.borrow_mut().push(request),
/// )?;
/// ui.mount_tree(Element::new("files", FileBrowser::new(&controller, 24.0)?))?;
///
/// // The browser asked for the folder it shows; answer it.
/// let request = requests.borrow_mut().remove(0);
/// assert_eq!(request.directory(), std::path::Path::new("/projects"));
/// let response = request.respond(Ok(vec![
///     DirectoryEntry::new("/projects/drafts", EntryKind::Directory),
///     DirectoryEntry::new("/projects/report.txt", EntryKind::File),
/// ]));
/// assert_eq!(controller.deliver(response)?, ListingDelivery::Applied);
///
/// controller.navigate("/projects/drafts")?;
/// assert_eq!(requests.borrow()[0].directory(), std::path::Path::new("/projects/drafts"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
#[must_use]
pub struct FileBrowserController(Rc<Inner>);
impl FileBrowserController {
    /// A text of the library's, following the installed string table.
    pub(in crate::files) fn text(&self, role: StringRole) -> TextSource {
        self.0.parts.text(role)
    }

    /// Creates a controller whose folder tree starts at `roots`, in order,
    /// showing the first root, and asks the host for its listing at once.
    ///
    /// `selection` holds the entry list's selection by row key, in the mode it
    /// was created with; [`Self::selected_paths`] reports it as paths.
    /// `request` runs on the UI thread whenever the browser needs a directory
    /// listed: during this call, during the controller's methods and during the
    /// browser's update after a folder was expanded. It must return promptly
    /// and must not block, perform I/O, write signals or call this controller;
    /// hand the request to a worker instead, and if that fails, deliver an
    /// error response for it later so the directory does not stay loading.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// # Errors
    /// [`FileBrowserError::NoRoots`] without a root,
    /// [`FileBrowserError::InvalidRoot`] for one that is empty (or on Windows a
    /// drive without its separator, such as `C:`),
    /// [`FileBrowserError::DuplicateRoot`] for a root given twice, and the
    /// runtime's refusal to create state as [`FileBrowserError::Runtime`].
    pub fn new(
        ui: &impl crate::StateOwner,
        selection: ListSelection,
        roots: impl IntoIterator<Item = impl Into<PathBuf>>,
        request: impl FnMut(DirectoryRequest) + 'static,
    ) -> Result<Self, FileBrowserError> {
        let controller = Self::new_idle(ui, selection, roots, request)?;
        controller.refresh()?;
        Ok(controller)
    }

    /// Creates a controller as [`Self::new`] does, but asks the host for
    /// nothing yet: for a browser that is built before it is shown, such as
    /// one inside a dialog. It shows the first root as loading
    /// ([`Self::listing`] reports [`CurrentListing::Loading`]) until the
    /// first [`Self::navigate`] or [`Self::refresh`] requests a listing; a
    /// mounted browser also requests a folder its tree shows expanded, which
    /// no folder is at first.
    ///
    /// # Errors
    /// Same as [`Self::new`].
    pub fn new_idle(
        ui: &impl crate::StateOwner,
        selection: ListSelection,
        roots: impl IntoIterator<Item = impl Into<PathBuf>>,
        request: impl FnMut(DirectoryRequest) + 'static,
    ) -> Result<Self, FileBrowserError> {
        let roots: Vec<PathBuf> = roots.into_iter().map(Into::into).collect();
        let first = roots.first().cloned().ok_or(FileBrowserError::NoRoots)?;
        for (index, root) in roots.iter().enumerate() {
            if !super::path_is_valid_folder(root) {
                return Err(FileBrowserError::InvalidRoot(root.clone()));
            }
            if roots[..index]
                .iter()
                .any(|existing| super::paths_equivalent(existing, root))
            {
                return Err(FileBrowserError::DuplicateRoot(root.clone()));
            }
        }
        let parts = Rc::new(RowParts {
            settings: ui.ui_settings(),
            roots: roots.into(),
            paths: RefCell::default(),
            wanted: RefCell::default(),
            hooks: Rc::default(),
            predicate: RefCell::new(None),
            format: RefCell::new(None),
        });
        let listings = ui.signal(Listings::default());
        let current = ui.signal(first.clone());
        let filter = ui.signal(String::new());
        let folder_filter = ui.signal(String::new());
        let tree = TreeController::new(
            ui,
            ListSelection::new(ui, SelectionMode::Single),
            parts.folders(Listings::default(), HiddenFolders::All),
        )?;
        let revision = ui.signal(0_u64);
        let sort = ui.signal(EntrySort::default());
        let show_hidden = ui.signal(true);
        let last: RefCell<Option<(EntryQuery, EntryView)>> = RefCell::new(None);
        let rows = parts.clone();
        let view = ReadSignal::combine(
            (&current, &listings, &filter, &revision, &sort, &show_hidden),
            move |(directory, listings, filter, revision, sort, hidden)| {
                let query = EntryQuery {
                    directory: directory.clone(),
                    listing: listings.0.get(directory).cloned(),
                    filter: filter.clone(),
                    revision: *revision,
                    sort: *sort,
                    hidden: *hidden,
                };
                if let Some((held, view)) = last.borrow().as_ref()
                    && *held == query
                {
                    return view.clone();
                }
                let view = rows.view(&query);
                last.replace(Some((query, view.clone())));
                view
            },
        )?;
        let entries = view.map(|view| view.source.clone())?;
        let shown = view.map(|view| view.shown.clone())?;
        let listing =
            ReadSignal::combine((&current, &listings), |(path, listings)| {
                match listings.0.get(path) {
                    None => CurrentListing::Loading,
                    Some(Listing::Loaded { entries, .. }) => {
                        CurrentListing::Loaded(EntryList(entries.clone()))
                    }
                    Some(Listing::Failed(error)) => CurrentListing::Failed(error.clone()),
                }
            })?;
        let controller = Self(Rc::new(Inner {
            parts,
            current,
            listings,
            filter,
            folder_filter,
            tree,
            selection,
            entries,
            shown,
            listing,
            revision,
            sort,
            show_hidden,
            requests: RequestTracker::new(),
            queue: RefCell::new(Vec::new()),
            request: RefCell::new(Box::new(request)),
            open: HandlerSlot::default(),
            path: path::PathEntry::new(ui),
        }));
        *controller.0.parts.hooks.controller.borrow_mut() = Rc::downgrade(&controller.0);
        controller.select_in_tree(&first)?;
        Ok(controller)
    }

    /// Sets what happens when the user activates an entry that is not a
    /// directory, by Enter on the entry list or a double click: the callback
    /// receives the entry. Opening, previewing and acting on files are the
    /// application's decisions; without a callback such an activation does
    /// nothing. Activating a directory, or a link to one, always opens it in the
    /// browser instead. The callback runs in the event phase and may write
    /// signals and call this controller; its error propagates to the input
    /// method. It replaces an earlier callback.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_open(
        &self,
        open: impl FnMut(&mut EventContext, &DirectoryEntry) -> Result<(), RuntimeError> + 'static,
    ) {
        self.0.open.set(Some(Box::new(open)));
    }

    /// The folder the entry list shows.
    #[must_use]
    pub fn current(&self) -> ReadSignal<PathBuf> {
        self.0.current.read_only()
    }

    /// The text the entry list is filtered by: an entry shows when its name
    /// contains the trimmed text, ignoring case. The browser's search field
    /// edits it, and the application may set it. Navigating clears it.
    #[must_use]
    pub fn filter(&self) -> Signal<String> {
        self.0.filter.clone()
    }

    /// The text the folder tree is filtered by, when the browser offers a
    /// folder filter ([`FileBrowser::folder_filter`](super::FileBrowser::folder_filter)):
    /// a folder shows when its name contains the trimmed text, ignoring case,
    /// together with the folders above it. Only folders already listed are
    /// searched, and filtering never asks the host for a listing. The
    /// application may set it; navigating keeps it.
    #[must_use]
    pub fn folder_filter(&self) -> Signal<String> {
        self.0.folder_filter.clone()
    }

    /// The state of the current folder's listing: loading, loaded with every
    /// entry, directories first and then by name, whatever the filters hide
    /// and whatever the [sort](Self::sort), or failed.
    ///
    /// A listing the browser already holds stays `Loaded` or `Failed` while a
    /// newer request for the folder is pending. The loaded entries compare by
    /// allocation, so a response for another folder changes nothing here.
    #[must_use]
    pub fn listing(&self) -> ReadSignal<CurrentListing> {
        self.0.listing.clone()
    }
    /// The entries the entry list shows, in display order: the current
    /// folder's entries that pass the entry predicate and the filter text,
    /// ordered by [`Self::sort`].
    /// Empty while the folder is loading or failed, when it is empty and when
    /// nothing matches; placeholder rows are not entries.
    ///
    /// Use it with [`Self::selection`] and [`Self::path_of`] to read a
    /// selection in the order the user sees it.
    #[must_use]
    pub fn shown_entries(&self) -> ReadSignal<EntryList> {
        self.0.shown.clone()
    }
    /// Hides the entries of the entry list that `predicate` rejects, such as
    /// files of a type the application cannot open. The folder tree is not
    /// affected. It replaces an earlier predicate; the filter text applies on
    /// top of it, and the selection is left as it is, so a selected entry may
    /// become hidden ([`Self::shown_entries`] has the visible ones).
    ///
    /// The predicate must be pure: its answer may depend on the entry alone.
    /// The list is filtered again when a predicate is installed or cleared,
    /// the folder, its listing or the filter text changes, not when a value
    /// the predicate captured changes; install it again for that. It runs
    /// while derived values settle and must not call this controller or write
    /// signals.
    ///
    /// # Errors
    /// The errors of [`Signal::set`]: `Closed` after the runtime shut down,
    /// a phase write error such as `WriteDuringUpdate`, or `BorrowConflict`.
    /// The earlier predicate then stays.
    pub fn set_entry_predicate(
        &self,
        predicate: impl Fn(&DirectoryEntry) -> bool + 'static,
    ) -> Result<(), RuntimeError> {
        self.install(&self.0.parts.predicate, Some(Rc::new(predicate)))
    }
    /// Removes the entry predicate, so the entry list shows every entry the
    /// filter text matches.
    ///
    /// # Errors
    /// Same as [`Self::set_entry_predicate`].
    pub fn clear_entry_predicate(&self) -> Result<(), RuntimeError> {
        self.install(&self.0.parts.predicate, None)
    }
    /// Replaces a part the entry list's rows are built with, so they are built
    /// again. The revision is written before anything it covers changes: when
    /// it is refused, nothing did.
    fn install<F: ?Sized>(
        &self,
        slot: &Installed<F>,
        part: Option<Rc<F>>,
    ) -> Result<(), RuntimeError> {
        let revision = self.0.revision.get()?.wrapping_add(1);
        self.0.revision.set(revision)?;
        slot.replace(part);
        Ok(())
    }

    /// How the entry list is ordered; see [`EntrySort`]. By name, ascending,
    /// until the user presses a column title or the application sets it. A
    /// press on the sorted column's title turns its direction; a press on
    /// another sorts by that column, ascending.
    ///
    /// The sort orders [`Self::shown_entries`] and the rows, and keeps the
    /// selection and the active entry, which are keyed by path; it does not
    /// apply to [`Self::listing`] or the folder tree. Navigating keeps it.
    #[must_use]
    pub fn sort(&self) -> Signal<EntrySort> {
        self.0.sort.clone()
    }

    /// Whether the entry list and the folder tree show the entries marked as
    /// [hidden](DirectoryEntry::is_hidden). They do until
    /// [`Self::set_show_hidden`] says otherwise, by the application or by the
    /// user, where the browser offers its [actions](super::FileBrowser::actions).
    #[must_use]
    pub fn show_hidden(&self) -> ReadSignal<bool> {
        self.0.show_hidden.read_only()
    }
    /// Shows or leaves out the entries marked as
    /// [hidden](DirectoryEntry::is_hidden), in the entry list and the folder
    /// tree. It asks the host for no new listing, and [`Self::listing`] still
    /// has every entry. The choice stays when the user opens another folder.
    ///
    /// While they are left out, the tree still shows the hidden folders on the
    /// way to the current one, and a folder whose matching entries are all
    /// hidden says so in the list. The selection is left as it is, so a selected
    /// entry may become hidden ([`Self::shown_entries`] has the visible ones).
    ///
    /// # Errors
    /// The signal writes' failures, such as `WriteDuringUpdate`; nothing has
    /// then changed. `Exhausted` if request generations run out while a folder
    /// that shows again needs its listing; the choice is then made.
    pub fn set_show_hidden(&self, shown: bool) -> Result<(), RuntimeError> {
        if self.0.show_hidden.get()? == shown {
            return self.0.show_hidden.check_writable();
        }
        self.0.show_hidden.set(shown)?;
        self.update_tree()?;
        self.suggest_again()?;
        self.dispatch()
    }

    /// Shows modification times in the modified column with `format`,
    /// replacing an earlier format. Without one the column shows UTC as
    /// `YYYY-MM-DD HH:MM`, since the library knows no time zone; an
    /// application that knows the user's installs a format for local time.
    ///
    /// The format must be pure, as an
    /// [entry predicate](Self::set_entry_predicate) must: it runs while
    /// derived values settle, once for each shown entry with a time when the
    /// rows are built, and must not call this controller or write signals.
    /// Its text is presentation only; sorting compares the times.
    ///
    /// # Errors
    /// Same as [`Self::set_entry_predicate`]; the earlier format then stays.
    pub fn set_time_format(
        &self,
        format: impl Fn(std::time::SystemTime) -> String + 'static,
    ) -> Result<(), RuntimeError> {
        self.install(&self.0.parts.format, Some(Rc::new(format)))
    }
    /// Removes the time format, so the modified column shows UTC again.
    ///
    /// # Errors
    /// Same as [`Self::set_time_format`].
    pub fn clear_time_format(&self) -> Result<(), RuntimeError> {
        self.install(&self.0.parts.format, None)
    }
    /// The entry list's selection, by row key; see [`Self::path_of`].
    pub fn selection(&self) -> ListSelection {
        self.0.selection.clone()
    }

    /// The paths of the selected entries, in the order of their row keys,
    /// which is neither display order nor the order they were selected in
    /// (see [`Self::shown_entries`] for display order): the active entry in
    /// [`SelectionMode::Single`], the selected set in
    /// [`SelectionMode::Multiple`]. Placeholder rows, such as the loading row,
    /// have no path and are left out.
    ///
    /// # Errors
    /// The selection signals' read failures: [`RuntimeError::Closed`] after the
    /// runtime shut down and [`RuntimeError::BorrowConflict`] for a reentrant
    /// read.
    pub fn selected_paths(&self) -> Result<Vec<PathBuf>, RuntimeError> {
        let selection = &self.0.selection;
        let keys: Vec<String> = match selection.mode() {
            SelectionMode::Single => selection.active().get()?.into_iter().collect(),
            SelectionMode::Multiple => selection.selected().get()?.iter().cloned().collect(),
        };
        Ok(keys.iter().filter_map(|key| self.path_of(key)).collect())
    }

    /// The path a row key names, in the entry list or the folder tree, or
    /// `None` for a placeholder row or a key the browser never gave out.
    #[must_use]
    pub fn path_of(&self, key: &str) -> Option<PathBuf> {
        self.0.parts.path(key)
    }

    /// Makes the entry at `path` the active and only selected one, and
    /// returns whether it did. It does nothing and returns `false` unless the
    /// entry list shows the entry: an entry of another folder, one a filter
    /// hides and a path the folder does not hold are left alone. A picker
    /// uses it to point at an entry it knows by path, such as a folder that
    /// was just created.
    ///
    /// # Errors
    /// The selection's write errors, such as `WriteDuringUpdate`.
    pub fn select_entry(&self, path: impl AsRef<Path>) -> Result<bool, RuntimeError> {
        let path = path.as_ref();
        if !self
            .shown_entries()
            .get()?
            .iter()
            .any(|entry| entry.path() == path)
        {
            return Ok(false);
        }
        let key = self.key_of(path);
        let selection = self.selection();
        selection.set_active(Some(key.clone()))?;
        selection.select([key])?;
        Ok(true)
    }

    /// Shows `directory` in the entry list and requests its listing.
    ///
    /// The filter and the entry selection are cleared. When the directory is
    /// inside a root, the tree expands the folders down to it and makes it
    /// active. A listing the browser already holds is shown until the new one
    /// arrives. A pending request for the folder left behind, which the tree
    /// does not show expanded, becomes stale. Navigating to the current folder
    /// only requests it again.
    ///
    /// # Errors
    /// The signal writes' failures, such as `WriteDuringUpdate`, and
    /// `Exhausted` if request generations run out; the folder shown, the filter
    /// and the selection are then left unchanged.
    pub fn navigate(&self, directory: impl AsRef<Path>) -> Result<(), RuntimeError> {
        let _ = self.show(directory.as_ref())?;
        self.dispatch()
    }
    /// Shows `directory` as [`Self::navigate`] does, and returns the ticket of
    /// its request, which [`Self::dispatch`] then hands to the host.
    pub(in crate::files) fn show(
        &self,
        directory: &Path,
    ) -> Result<crate::RequestTicket<PathBuf>, RuntimeError> {
        self.0.current.check_writable()?;
        self.stop_going()?;
        // The ticket comes first: when generations have run out, nothing
        // changes, so the browser never shows a folder loading that no
        // request will ever answer.
        let ticket = self.request(directory.to_owned())?;
        self.enter(directory)?;
        Ok(ticket)
    }
    /// Makes `directory` the current folder, asking for nothing.
    fn enter(&self, directory: &Path) -> Result<(), RuntimeError> {
        let left = self.0.current.get()?;
        if left == directory {
            return Ok(());
        }
        self.0.selection.clear()?;
        self.0.filter.set(String::new())?;
        self.0.current.set(directory.to_owned())?;
        // The tree shows other hidden folders when the ones above the current
        // folder differ.
        if !self.0.show_hidden.get()?
            && self.hidden_above(&left)? != self.hidden_above(directory)?
        {
            self.update_tree()?;
        }
        self.select_in_tree(directory)
    }

    /// Shows the parent of the current folder, when it has one. Returns whether
    /// it navigated.
    ///
    /// # Errors
    /// Same as [`Self::navigate`].
    pub fn navigate_up(&self) -> Result<bool, RuntimeError> {
        let current = self.0.current.get()?;
        match parent_folder(&current) {
            Some(parent) => self.navigate(parent).map(|()| true),
            None => Ok(false),
        }
    }

    /// Requests the current folder again; its listing replaces the one shown
    /// when it arrives, and an older pending request becomes stale.
    ///
    /// # Errors
    /// Same as [`Self::navigate`].
    pub fn refresh(&self) -> Result<(), RuntimeError> {
        let _ = self.request(self.0.current.get()?)?;
        self.dispatch()
    }

    /// Applies the host's answer to a request, or drops it as stale.
    ///
    /// The listing is applied when its request is still the latest for its
    /// directory and the browser still wants that directory; the entries are
    /// then sorted for display, repeated paths and the directory itself are
    /// left out, and the folder tree and entry list show the result with their
    /// expansion and selection kept by key. For the current folder, selected
    /// entries and an active entry the new listing no longer has leave the
    /// selection, so [`Self::selected_paths`] never reports a removed entry.
    /// A failed listing is shown as an error row and selects nothing.
    /// Anything else, including a response to another controller's request,
    /// returns [`ListingDelivery::Stale`] and changes nothing.
    ///
    /// # Errors
    /// The signal reads' and writes' failures, such as `WriteDuringUpdate`.
    /// The request then stays pending, so a later response for it can still
    /// apply. After the listing is applied, handing out the requests it makes
    /// necessary (folders its tree now shows expanded) can still fail with
    /// `Exhausted` when request generations run out; the listing stays applied
    /// and the error is returned.
    pub fn deliver(&self, response: DirectoryResponse) -> Result<ListingDelivery, RuntimeError> {
        let DirectoryResponse { request, listing } = response;
        let ticket = request.ticket;
        if self.0.requests.status(&ticket) != TicketStatus::Current {
            return Ok(ListingDelivery::Stale);
        }
        let directory = ticket.key().clone();
        let listing = Listing::new(&directory, listing);
        let present = self.present_keys(&directory, &listing)?;
        let mut map = (*self.0.listings.get()?.0).clone();
        map.insert(directory.clone(), listing);
        let listings = Listings(Rc::new(map));
        self.0.listings.set(listings)?;
        if let Some(present) = present {
            self.prune_selection(&present)?;
        }
        self.0.requests.complete(&ticket);
        self.0.parts.wanted.borrow_mut().remove(&directory);
        self.update_tree()?;
        self.listed(&directory)?;
        self.dispatch()?;
        Ok(ListingDelivery::Applied)
    }

    /// Gives the folder tree the listings and the choice of hidden folders as
    /// they are now.
    fn update_tree(&self) -> Result<(), RuntimeError> {
        let hidden = if self.0.show_hidden.get()? {
            HiddenFolders::All
        } else {
            HiddenFolders::Above(self.0.current.get()?)
        };
        let listings = self.0.listings.get()?;
        self.0
            .tree
            .set_source(self.0.parts.folders(listings, hidden))
    }
    /// The hidden folders listed on the way from a root to `directory`, which
    /// may be one itself.
    fn hidden_above(&self, directory: &Path) -> Result<Vec<PathBuf>, RuntimeError> {
        let listings = self.0.listings.get()?;
        let root = root_of(directory, self.roots());
        let hidden = |folder: &&Path| {
            let listing = parent_folder(folder).and_then(|parent| listings.0.get(parent));
            matches!(listing, Some(Listing::Loaded { folders, .. })
                if folders.iter().any(|listed| listed.hidden && listed.path == **folder))
        };
        let folders = folders_up(directory, root).filter(hidden);
        Ok(folders.map(Path::to_owned).collect())
    }

    /// The row keys a new listing of `directory` shows, when it is the
    /// current folder: every entry's key for a loaded listing, none for a
    /// failed one. `None` when the listing is for another folder.
    fn present_keys(
        &self,
        directory: &Path,
        listing: &Listing,
    ) -> Result<Option<BTreeSet<String>>, RuntimeError> {
        if self.0.current.get()? != directory {
            return Ok(None);
        }
        let mut paths = self.0.parts.paths.borrow_mut();
        Ok(Some(match listing {
            Listing::Loaded { entries, .. } => {
                entries.iter().map(|entry| paths.key(&entry.path)).collect()
            }
            Listing::Failed(_) => BTreeSet::new(),
        }))
    }

    /// Removes from the entry selection, and from the active row, the keys of
    /// entries the current folder's new listing no longer has. Entries that
    /// are still listed keep their keys, and so their selection.
    fn prune_selection(&self, present: &BTreeSet<String>) -> Result<(), RuntimeError> {
        let selection = &self.0.selection;
        if selection.mode() == SelectionMode::Multiple {
            let selected = selection.selected().get()?;
            let kept: Vec<String> = selected.intersection(present).cloned().collect();
            if kept.len() < selected.len() {
                selection.select(kept)?;
            }
        }
        if selection
            .active()
            .get()?
            .is_some_and(|key| !present.contains(&key))
        {
            selection.set_active(None)?;
        }
        Ok(())
    }

    pub(super) fn tree(&self) -> &TreeController {
        &self.0.tree
    }
    pub(super) fn entries(&self) -> ReadSignal<ListSource> {
        self.0.entries.clone()
    }
    pub(super) fn hooks(&self) -> Rc<Hooks> {
        self.0.parts.hooks.clone()
    }
    pub(super) fn roots(&self) -> &[PathBuf] {
        &self.0.parts.roots
    }
    pub(super) fn key_of(&self, path: &Path) -> String {
        self.0.parts.paths.borrow_mut().key(path)
    }

    /// Expands the folders above `directory` inside its root and makes it the
    /// tree's active node; a directory outside every root leaves the tree as it
    /// is.
    fn select_in_tree(&self, directory: &Path) -> Result<(), RuntimeError> {
        let Some(root) = root_of(directory, self.roots()) else {
            return Ok(());
        };
        let above: Vec<&Path> = folders_up(directory, Some(root)).skip(1).collect();
        for ancestor in above.into_iter().rev() {
            let key = self.key_of(ancestor);
            self.0.tree.set_expanded(&key, true)?;
        }
        let key = self.key_of(directory);
        self.0.tree.selection().set_active(Some(key))
    }

    /// Opens a directory entry or hands another entry to the application.
    fn activate(&self, cx: &mut EventContext, key: &str) -> Result<(), RuntimeError> {
        let Some(path) = self.path_of(key) else {
            return Ok(());
        };
        let CurrentListing::Loaded(entries) = self.0.listing.get()? else {
            return Ok(());
        };
        let Some(entry) = entries.iter().find(|entry| entry.path == path) else {
            return Ok(());
        };
        if entry.opens_as_directory() {
            return self.navigate(&path);
        }
        self.0.open.call(|open| open(cx, entry))
    }

    /// Makes a request for `directory` the latest one.
    fn request(&self, directory: PathBuf) -> Result<crate::RequestTicket<PathBuf>, RuntimeError> {
        let ticket = self.0.requests.issue(directory)?;
        self.0.queue.borrow_mut().push(DirectoryRequest {
            ticket: ticket.clone(),
        });
        Ok(ticket)
    }

    /// Requests the expanded folders the tree showed without a listing, forgets
    /// pending requests for directories no longer wanted, and hands queued
    /// requests to the host. Called from the controller's methods and the
    /// browser's update; it writes no signal.
    ///
    /// A failure to read the tree's expansion, the current folder or the
    /// listings is returned before anything changes. When request generations
    /// run out, the requests already made are still handed to the host and
    /// `Exhausted` is returned, so a folder never waits silently for a request
    /// that was never made.
    pub(in crate::files) fn dispatch(&self) -> Result<(), RuntimeError> {
        let expanded = self.0.tree.expanded().get()?;
        let current = self.0.current.get()?;
        let listings = self.0.listings.get()?;
        // A folder's listing is wanted while it is the current folder, or
        // while the tree shows it expanded: it and every folder above it, up
        // to its root, are expanded. A folder left expanded under a collapsed
        // ancestor is hidden and not wanted. A typed path may wait for any
        // folder.
        let wanted_here = |path: &Path, paths: &Paths| {
            if super::paths_equivalent(&current, path) || self.0.path.wants(path) {
                return true;
            }
            let Some(root) = root_of(path, self.roots()) else {
                return false;
            };
            folders_up(path, Some(root)).all(|folder| {
                let key = paths.known_key(folder);
                key.is_some_and(|key| expanded.contains(&key))
            })
        };
        let missing: Vec<PathBuf> = {
            let paths = self.0.parts.paths.borrow();
            let mut wanted = self.0.parts.wanted.borrow_mut();
            wanted.retain(|path| wanted_here(path, &paths));
            wanted
                .iter()
                .filter(|path| !listings.0.contains_key(*path) && !self.0.requests.is_pending(path))
                .cloned()
                .collect()
        };
        // Generations run out only after 2^64 requests; the failure is
        // returned once the requests already made are handed out.
        let requested = missing
            .into_iter()
            .try_for_each(|directory| self.request(directory).map(drop));
        {
            let paths = self.0.parts.paths.borrow();
            self.0.requests.retain(|path| wanted_here(path, &paths));
        }
        // A request made while the callback runs waits in the queue for the
        // loop, so a reentrant call never runs the callback twice at once.
        while let Ok(mut request) = self.0.request.try_borrow_mut() {
            let queued = std::mem::take(&mut *self.0.queue.borrow_mut());
            if queued.is_empty() {
                break;
            }
            for item in queued {
                request(item);
            }
        }
        requested
    }
}

impl std::fmt::Debug for FileBrowserController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileBrowserController")
            .field("roots", &self.0.parts.roots)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
