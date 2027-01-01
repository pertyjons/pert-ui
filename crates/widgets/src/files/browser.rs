//! An in-app file browser over a directory source the host supplies.
//!
//! The browser never touches the filesystem. It asks the host for directory
//! listings with [`DirectoryRequest`]s, the host lists them wherever it likes,
//! normally on a worker thread, and hands each [`DirectoryResponse`] back to
//! [`FileBrowserController::deliver`] on the UI thread, typically through a
//! [`Mailbox`](crate::Mailbox). [`list_directory`] is an optional helper the host
//! can call on its worker.
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

mod actions;
mod controller;
mod view;

pub(in crate::files) use actions::action_key;
pub use controller::FileBrowserController;
pub use view::FileBrowser;

/// What a [`DirectoryEntry`] is, as its directory listing reports it.
///
/// The kind comes from the entry itself, without following a symbolic link,
/// so a link is always reported as a link; [`LinkTarget`] says what it pointed
/// to when it was listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntryKind {
    /// A directory. The browser lists it on request and shows it in its folder
    /// tree.
    Directory,
    /// A regular file.
    File,
    /// A symbolic link, with what it resolved to when listed.
    Symlink(LinkTarget),
    /// Anything else, such as a device, socket or pipe, and an entry whose
    /// type could not be read.
    Other,
}

/// What a symbolic link resolved to when its directory was listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LinkTarget {
    /// The link leads to a directory. Activating it in the entry list opens
    /// that directory under the link's own path; the folder tree does not
    /// expand links, so a link back to an ancestor never makes it recurse.
    Directory,
    /// The link leads to a regular file.
    File,
    /// The link leads to something else.
    Other,
    /// The link leads nowhere: its target is missing or unreadable.
    Broken,
}

/// The broad reason a directory or an entry could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ListingErrorKind {
    /// The path does not exist (any longer).
    NotFound,
    /// The process may not read it.
    PermissionDenied,
    /// The path is not a directory.
    NotADirectory,
    /// Any other failure; the message says more.
    Other,
}

/// Why a directory, or one entry in it, could not be read: a kind for
/// decisions, a message for people and, when known, the path that failed.
///
/// The browser shows it rather than discarding it: a failed directory listing
/// becomes an error row under its folder and in the entry list, never an empty
/// folder, and an unreadable entry stays in the list with its message. The
/// browser shows [`Self::message`], since the row already stands for the
/// path; `Display` writes the path, when there is one, before the message,
/// as `path: message`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingError {
    kind: ListingErrorKind,
    message: String,
    path: Option<PathBuf>,
}
impl ListingError {
    /// Creates an error with a kind and a user-visible message, naming no
    /// path; add one with [`Self::with_path`].
    pub fn new(kind: ListingErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            path: None,
        }
    }
    /// Names the directory or entry that could not be read, replacing any
    /// earlier path. [`list_directory`] names the path of every error it
    /// returns.
    #[must_use]
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }
    /// The path that could not be read, if the error names one.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    /// The broad reason.
    #[must_use]
    pub fn kind(&self) -> ListingErrorKind {
        self.kind
    }
    /// The user-visible message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}
impl fmt::Display for ListingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(path) = &self.path {
            write!(f, "{}: ", path.display())?;
        }
        f.write_str(&self.message)
    }
}
impl std::error::Error for ListingError {}
impl From<std::io::Error> for ListingError {
    /// The kind of the I/O error and its text, naming no path.
    fn from(error: std::io::Error) -> Self {
        let kind = match error.kind() {
            std::io::ErrorKind::NotFound => ListingErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied => ListingErrorKind::PermissionDenied,
            std::io::ErrorKind::NotADirectory => ListingErrorKind::NotADirectory,
            _ => ListingErrorKind::Other,
        };
        Self::new(kind, error.to_string())
    }
}

/// One entry of a directory listing.
///
/// The path is the entry's identity: the browser keys its rows by path, never
/// by display name or position, so two entries whose names look alike stay
/// distinct and a path that is not valid UTF-8 is kept exactly. The name is
/// the last path component, shown lossily converted when it is not UTF-8.
///
/// Its size and modification time are optional: each is `None` when the host
/// does not know it, never a stand-in such as zero, so an empty file
/// (`Some(0)`) is distinct from an unknown size. The browser shows them in
/// its size and modified columns and sorts by them, an unknown value after
/// every known one.
///
/// An entry can be [marked as hidden](Self::with_hidden): one the platform
/// keeps out of ordinary listings. The browser shows it only while it
/// [shows hidden entries](FileBrowserController::show_hidden).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryEntry {
    path: PathBuf,
    name: OsString,
    kind: EntryKind,
    error: Option<ListingError>,
    size: Option<u64>,
    modified: Option<SystemTime>,
    hidden: bool,
}
impl DirectoryEntry {
    /// Creates an entry for `path`, named by its last component, or by the
    /// whole path when it has none, such as `/`.
    pub fn new(path: impl Into<PathBuf>, kind: EntryKind) -> Self {
        let path = path.into();
        let name = path
            .file_name()
            .map_or_else(|| path.as_os_str().to_owned(), ToOwned::to_owned);
        Self {
            path,
            name,
            kind,
            error: None,
            size: None,
            modified: None,
            hidden: false,
        }
    }
    /// Gives the entry its size in bytes, replacing an earlier one. A
    /// directory's size is normally left unknown, as [`list_directory`]
    /// leaves it; a size a host gives one is shown and sorted by like any
    /// other.
    #[must_use]
    pub fn with_size(mut self, bytes: u64) -> Self {
        self.size = Some(bytes);
        self
    }
    /// Gives the entry its last modification time, replacing an earlier one.
    #[must_use]
    pub fn with_modified(mut self, modified: SystemTime) -> Self {
        self.modified = Some(modified);
        self
    }
    /// Marks the entry as one the platform keeps out of ordinary listings, or
    /// takes the mark away. An entry is not hidden until it is marked:
    /// [`list_directory`] marks what it lists, and a host that makes its own
    /// entries decides itself. A name that starts with a dot marks nothing here.
    #[must_use]
    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
    /// Creates an entry whose type could not be read. It is listed with kind
    /// [`EntryKind::Other`] and shows `error`, so it is never silently dropped.
    pub fn unreadable(path: impl Into<PathBuf>, error: ListingError) -> Self {
        let mut entry = Self::new(path, EntryKind::Other);
        entry.error = Some(error);
        entry
    }
    /// The entry's path, its identity.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// The entry's name, its last path component.
    #[must_use]
    pub fn name(&self) -> &std::ffi::OsStr {
        &self.name
    }
    /// What the entry is.
    #[must_use]
    pub fn kind(&self) -> EntryKind {
        self.kind
    }
    /// Why the entry could not be read, for an [unreadable](Self::unreadable)
    /// entry.
    #[must_use]
    pub fn error(&self) -> Option<&ListingError> {
        self.error.as_ref()
    }
    /// The entry's size in bytes, or `None` when it is not known.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.size
    }
    /// When the entry was last modified, or `None` when it is not known.
    #[must_use]
    pub fn modified(&self) -> Option<SystemTime> {
        self.modified
    }
    /// Whether the entry is marked as [hidden](Self::with_hidden).
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }
    /// Whether activating the entry opens it as a directory: a directory, or a
    /// link that led to one.
    #[must_use]
    pub fn opens_as_directory(&self) -> bool {
        matches!(
            self.kind,
            EntryKind::Directory | EntryKind::Symlink(LinkTarget::Directory)
        )
    }
}

/// Directory entries, shared rather than copied: what
/// [`FileBrowserController::shown_entries`] holds in the order the list
/// shows, and what a loaded [`CurrentListing`] holds in name order.
///
/// It dereferences to a slice. Two lists are equal when they share one
/// allocation or are both empty, so a signal holding one does not compare
/// entries one by one; lists built separately from equal entries are not
/// equal.
#[derive(Clone, Debug)]
pub struct EntryList(pub(crate) std::rc::Rc<[DirectoryEntry]>);
impl Default for EntryList {
    /// An empty list.
    fn default() -> Self {
        Self(std::rc::Rc::from(Vec::new()))
    }
}
impl PartialEq for EntryList {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0) || (self.0.is_empty() && other.0.is_empty())
    }
}
impl std::ops::Deref for EntryList {
    type Target = [DirectoryEntry];
    fn deref(&self) -> &[DirectoryEntry] {
        &self.0
    }
}

/// What a [`FileBrowserController`] knows about the folder it shows, from
/// [`FileBrowserController::listing`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum CurrentListing {
    /// No listing has arrived for the folder yet.
    Loading,
    /// The folder's entries: directories first, each group by name ignoring
    /// case. Filters and the entry list's [sort](FileBrowserController::sort)
    /// do not apply here; [`FileBrowserController::shown_entries`] has the
    /// order the user sees.
    Loaded(EntryList),
    /// Why the folder could not be listed.
    Failed(ListingError),
}

/// The browser's request for the listing of one directory, handed to the
/// host's request callback.
///
/// It is `Send`, so the host can pass it to a worker thread. Answer it with
/// [`DirectoryRequest::respond`] and give the response to
/// [`FileBrowserController::deliver`] on the UI thread. Each request carries a
/// generation: a response is applied only while its request is still the
/// latest for a directory the browser still wants, and is otherwise dropped as
/// stale. A request also names the controller that made it, so a response
/// delivered to another controller is stale even when its directory and
/// generation coincide with one of that controller's requests. Two requests
/// are equal when they come from the same controller for the same directory
/// and generation. The bookkeeping is the general
/// [`RequestTracker`](crate::RequestTracker) contract, which other components
/// that load data through their host can use as well.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "a request the host never answers leaves its directory loading"]
pub struct DirectoryRequest {
    /// The ticket from the controller's [`RequestTracker`](crate::RequestTracker),
    /// which carries the directory, the generation and the requesting
    /// controller's identity.
    pub(crate) ticket: crate::RequestTicket<PathBuf>,
}
impl DirectoryRequest {
    /// The directory to list.
    #[must_use]
    pub fn directory(&self) -> &Path {
        self.ticket.key()
    }
    /// The request's generation, unique within its controller and increasing.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.ticket.generation()
    }
    /// Answers the request with a listing or the reason the directory could not
    /// be listed.
    pub fn respond(self, listing: Result<Vec<DirectoryEntry>, ListingError>) -> DirectoryResponse {
        DirectoryResponse {
            request: self,
            listing,
        }
    }
}

/// The host's answer to a [`DirectoryRequest`], delivered with
/// [`FileBrowserController::deliver`]. It is `Send`, so it can travel through a
/// [`UiSender`](crate::UiSender).
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "a response does nothing until it is delivered"]
pub struct DirectoryResponse {
    request: DirectoryRequest,
    listing: Result<Vec<DirectoryEntry>, ListingError>,
}
impl DirectoryResponse {
    /// The request this answers.
    pub fn request(&self) -> &DirectoryRequest {
        &self.request
    }
    /// The listing, as the host gave it.
    ///
    /// # Errors
    /// Why the directory could not be listed, for a failure response.
    pub fn listing(&self) -> Result<&[DirectoryEntry], &ListingError> {
        self.listing.as_deref()
    }
}

/// What [`FileBrowserController::deliver`] did with a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ListingDelivery {
    /// The listing replaced what the browser showed for its directory.
    Applied,
    /// The response was dropped: a newer request for the directory superseded
    /// it, or the browser no longer wanted the directory, because the user left
    /// it or collapsed its folder, or the request was never this controller's.
    Stale,
}

/// Why a [`FileBrowserController`] could not be created, or a folder it was
/// given not used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FileBrowserError {
    /// No root folder was given.
    #[error("a file browser needs at least one root folder")]
    NoRoots,
    /// A root folder path was empty or drive-relative.
    #[error("the root folder {} is not a valid folder path", .0.display())]
    InvalidRoot(PathBuf),
    /// The same root folder was given twice.
    #[error("the root folder {} was given twice", .0.display())]
    DuplicateRoot(PathBuf),
    /// A home folder path was empty or drive-relative.
    #[error("the home folder {} is not a valid folder path", .0.display())]
    InvalidHome(PathBuf),
    /// The runtime refused to create the controller's state.
    #[error(transparent)]
    Runtime(#[from] crate::RuntimeError),
}

/// Lists `directory` with [`std::fs`], for a host to call on its own worker
/// thread when it answers a [`DirectoryRequest`].
///
/// **This blocks** on filesystem I/O, possibly for a long time on a network or
/// removable drive, so never call it on the UI thread. Every entry is
/// reported: an entry whose type cannot be read is listed as
/// [`DirectoryEntry::unreadable`], and a symbolic link as
/// [`EntryKind::Symlink`] with the kind of its target, found by following it
/// once. The order is the operating system's; the browser sorts what it shows.
///
/// Each entry carries its modification time and, unless it is a directory,
/// its size, read without following a link: a link reports its own, as its
/// kind does. An entry whose metadata cannot be read is still listed, without
/// them, and an unreadable entry has neither.
///
/// An entry is [hidden](DirectoryEntry::is_hidden) by the platform's own rule:
/// on Windows when it has the hidden attribute, on macOS when its name starts
/// with a dot or it has the hidden flag, and elsewhere when its name starts with
/// a dot.
///
/// ```no_run
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::list_directory;
///
/// let entries = list_directory(std::path::Path::new("."))?;
/// for entry in &entries {
///     println!("{} {:?}", entry.name().to_string_lossy(), entry.kind());
/// }
/// # Ok::<(), pert_ui::ListingError>(())
/// ```
///
/// # Errors
/// Returns the [`ListingError`] of a directory that cannot be opened or read
/// to the end, naming `directory` as its [`ListingError::path`]. An unreadable
/// entry's error names the entry's path.
pub fn list_directory(directory: &Path) -> Result<Vec<DirectoryEntry>, ListingError> {
    let failed = |error: std::io::Error| ListingError::from(error).with_path(directory);
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        let kind = match entry.file_type() {
            Ok(kind)
                if kind.is_symlink() || (kind.is_dir() && is_directory_junction(&entry, &path)) =>
            {
                EntryKind::Symlink(link_target(&path))
            }
            Ok(kind) if kind.is_dir() => EntryKind::Directory,
            Ok(kind) if kind.is_file() => EntryKind::File,
            Ok(_) => EntryKind::Other,
            Err(error) => {
                let error = ListingError::from(error).with_path(&path);
                let hidden = is_hidden(&entry.file_name(), entry.metadata().ok().as_ref());
                entries.push(DirectoryEntry::unreadable(path, error).with_hidden(hidden));
                continue;
            }
        };
        // `DirEntry::metadata` does not follow a link. A failure leaves the
        // entry without size and time rather than unlisted.
        let metadata = entry.metadata().ok();
        let hidden = is_hidden(&entry.file_name(), metadata.as_ref());
        let mut listed = DirectoryEntry::new(path, kind).with_hidden(hidden);
        if let Some(metadata) = metadata {
            if kind != EntryKind::Directory {
                listed = listed.with_size(metadata.len());
            }
            if let Ok(modified) = metadata.modified() {
                listed = listed.with_modified(modified);
            }
        }
        entries.push(listed);
    }
    Ok(entries)
}

/// Whether the platform keeps an entry with this name and metadata out of
/// ordinary listings.
fn is_hidden(name: &std::ffi::OsStr, metadata: Option<&std::fs::Metadata>) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0002;
        let _ = name;
        metadata.is_some_and(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        let flagged = {
            use std::os::macos::fs::MetadataExt;
            const UF_HIDDEN: u32 = 0x8000;
            metadata.is_some_and(|metadata| metadata.st_flags() & UF_HIDDEN != 0)
        };
        #[cfg(not(target_os = "macos"))]
        let flagged = {
            let _ = metadata;
            false
        };
        flagged || name.as_encoded_bytes().starts_with(b".")
    }
}

/// What the link at `path` leads to, found by following it.
fn link_target(path: &Path) -> LinkTarget {
    match std::fs::metadata(path) {
        Ok(target) if target.is_dir() => LinkTarget::Directory,
        Ok(target) if target.is_file() => LinkTarget::File,
        Ok(_) => LinkTarget::Other,
        Err(_) => LinkTarget::Broken,
    }
}

/// A column of a [`FileBrowser`]'s entry list, which the list can be sorted
/// by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntryColumn {
    /// The entry's name, compared ignoring case and then exactly.
    #[default]
    Name,
    /// The entry's [size](DirectoryEntry::size).
    Size,
    /// The entry's [modification time](DirectoryEntry::modified).
    Modified,
}
impl EntryColumn {
    /// The columns in the order a row shows them.
    pub(super) const ORDER: [Self; 3] = [Self::Name, Self::Size, Self::Modified];
    /// The word a sort column is stored as, which also names its text in a
    /// row and its title. Every column has one, so a column added later cannot
    /// be stored without a word of its own.
    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Modified => "modified",
        }
    }
    const fn title(self) -> crate::StringRole {
        match self {
            Self::Name => crate::StringRole::FileBrowserNameColumn,
            Self::Size => crate::StringRole::FileBrowserSizeColumn,
            Self::Modified => crate::StringRole::FileBrowserModifiedColumn,
        }
    }
}

/// How a [`FileBrowser`]'s entry list is ordered: by which column, and which
/// way. The default is by name, ascending.
///
/// Directories and links to directories always come first, whatever the
/// sort, and an entry whose value in the column is unknown comes after every
/// known one in either direction. Entries whose values are equal stay in
/// name order, ascending.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     DirectoryEntry, EntryColumn, EntryKind, EntrySort, FileBrowserController,
///     ListSelection, Runtime, SelectionMode, SortDirection,
/// };
/// use std::time::{Duration, SystemTime};
///
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let browser = FileBrowserController::new(
///     &ui,
///     ListSelection::new(&ui, SelectionMode::Single),
///     ["/r"],
///     |_| {},
/// )?;
/// // Newest first, as a press and a second press on the Modified title do.
/// browser.sort().set(EntrySort::new(EntryColumn::Modified, SortDirection::Descending))?;
/// // Times show in the application's format; the library's default is UTC.
/// browser.set_time_format(|time| {
///     let seconds = time
///         .duration_since(SystemTime::UNIX_EPOCH)
///         .map_or(0, |since| since.as_secs());
///     format!("{seconds} s")
/// })?;
/// let entry = DirectoryEntry::new("/r/a.txt", EntryKind::File)
///     .with_size(1200)
///     .with_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(60));
/// assert_eq!(entry.size(), Some(1200));
/// assert_eq!(browser.sort().get()?.column, EntryColumn::Modified);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntrySort {
    /// The column sorted by.
    pub column: EntryColumn,
    /// Which way.
    pub direction: crate::SortDirection,
}
impl EntrySort {
    /// Sorts by `column` in `direction`.
    pub const fn new(column: EntryColumn, direction: crate::SortDirection) -> Self {
        Self { column, direction }
    }
}
impl Default for EntrySort {
    /// By name, ascending.
    fn default() -> Self {
        Self::new(EntryColumn::Name, crate::SortDirection::Ascending)
    }
}

/// A size in bytes as the size column shows it by default: bytes below
/// 1000, otherwise in decimal kB, MB, GB, TB, PB or EB with one decimal
/// below 10 units and none above.
pub(crate) fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    // Lossy above 2^53 bytes, far beyond what the rounding below shows.
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    loop {
        // The rounding decides the unit, so 999.96 kB shows as 1.0 MB.
        let decimals = usize::from(value < 9.95);
        let shown = format!("{value:.decimals$}");
        if shown.parse::<f64>().is_ok_and(|rounded| rounded < 1000.0) || unit + 1 == UNITS.len() {
            return format!("{shown} {}", UNITS[unit]);
        }
        value /= 1000.0;
        unit += 1;
    }
}

/// A time as the modified column shows it by default, in UTC:
/// `YYYY-MM-DD HH:MM`. The library knows no time zone; an application that
/// wants local time installs its own format with
/// [`FileBrowserController::set_time_format`].
pub(crate) fn format_time_utc(time: SystemTime) -> String {
    let seconds = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => i128::from(after.as_secs()),
        Err(before) => {
            // A time before the epoch rounds down to its whole second.
            let before = before.duration();
            -i128::from(before.as_secs()) - i128::from(before.subsec_nanos() > 0)
        }
    };
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        of_day / 3600,
        of_day % 3600 / 60
    )
}

/// The proleptic Gregorian date `days` after 1970-01-01, by Howard
/// Hinnant's `civil_from_days`.
fn civil_from_days(days: i128) -> (i128, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i128::from(month <= 2);
    // Both are within their calendar ranges by construction.
    let small = |value: i128| u32::try_from(value).unwrap_or(1);
    (year, small(month), small(day))
}

/// Whether `entry` is a Windows NTFS directory junction or mount point, which
/// reports `is_dir() == true` and `is_symlink() == false` via `ReadDir`.
///
/// Inspects the cached `entry.metadata()` attributes first so ordinary
/// directories incur no extra filesystem call, then confirms via `read_link`
/// that the reparse point is a junction/mount point rather than a non-link
/// reparse directory such as a cloud placeholder or container layer.
fn is_directory_junction(entry: &std::fs::DirEntry, path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        entry
            .metadata()
            .is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
            && std::fs::read_link(path).is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = (entry, path);
        false
    }
}

/// Whether `path` is a non-empty folder path (and on Windows not a bare
/// drive-relative path such as `C:` without a root separator).
pub(crate) fn path_is_valid_folder(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if path.as_os_str().is_empty() {
            return false;
        }
        let mut components = path.components();
        if let Some(Component::Prefix(prefix)) = components.next()
            && matches!(prefix.kind(), Prefix::Disk(_))
            && !matches!(components.next(), Some(Component::RootDir))
        {
            return false;
        }
        true
    }
    #[cfg(not(windows))]
    {
        !path.as_os_str().is_empty()
    }
}

#[cfg(windows)]
fn components_match(a: std::path::Component<'_>, b: std::path::Component<'_>) -> bool {
    use std::path::{Component, Prefix};
    match (a, b) {
        (Component::Prefix(pa), Component::Prefix(pb)) => match (pa.kind(), pb.kind()) {
            (
                Prefix::Disk(da) | Prefix::VerbatimDisk(da),
                Prefix::Disk(db) | Prefix::VerbatimDisk(db),
            ) => da.eq_ignore_ascii_case(&db),
            (
                Prefix::UNC(sa, ha) | Prefix::VerbatimUNC(sa, ha),
                Prefix::UNC(sb, hb) | Prefix::VerbatimUNC(sb, hb),
            ) => {
                sa.to_string_lossy().to_lowercase() == sb.to_string_lossy().to_lowercase()
                    && ha.to_string_lossy().to_lowercase() == hb.to_string_lossy().to_lowercase()
            }
            _ => pa == pb,
        },
        (Component::Normal(na), Component::Normal(nb)) => {
            na.to_string_lossy().to_lowercase() == nb.to_string_lossy().to_lowercase()
        }
        (a, b) => a == b,
    }
}

/// Whether `a` and `b` name the same path, matching Windows drive letters,
/// `\\?\` verbatim prefixes and path components case-insensitively on Windows.
pub(crate) fn paths_equivalent(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut ca = a.components();
        let mut cb = b.components();
        loop {
            match (ca.next(), cb.next()) {
                (Some(x), Some(y)) if components_match(x, y) => continue,
                (None, None) => return true,
                _ => return false,
            }
        }
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

/// Whether `path` starts with `base`, matching Windows drive letters and
/// `\\?\` verbatim prefixes case-insensitively on Windows.
pub(crate) fn path_starts_with(path: &Path, base: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut cp = path.components();
        for cb in base.components() {
            match cp.next() {
                Some(c) if components_match(c, cb) => continue,
                _ => return false,
            }
        }
        true
    }
    #[cfg(not(windows))]
    {
        path.starts_with(base)
    }
}

/// The one of `roots` that `path` lies under, the innermost when several hold
/// it.
fn root_of<'a>(path: &Path, roots: &'a [PathBuf]) -> Option<&'a Path> {
    roots
        .iter()
        .filter(|root| path_starts_with(path, root))
        .max_by_key(|root| root.components().count())
        .map(PathBuf::as_path)
}

/// `path` and the folders above it, up to `root` or without one to the
/// filesystem root.
fn folders_up<'a>(path: &'a Path, root: Option<&'a Path>) -> impl Iterator<Item = &'a Path> {
    path.ancestors().take_while(move |folder| {
        !folder.as_os_str().is_empty() && root.is_none_or(|root| path_starts_with(folder, root))
    })
}

/// The folder above `path`, when it names one.
pub(crate) fn parent_folder(path: &Path) -> Option<&Path> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
}

/// The `entries` called `name`, on Windows and macOS without regard to case when
/// none is called exactly that.
pub(super) fn named<'a>(entries: &'a [DirectoryEntry], name: &OsStr) -> Vec<&'a DirectoryEntry> {
    let exact: Vec<&DirectoryEntry> = entries
        .iter()
        .filter(|entry| entry.name() == name)
        .collect();
    if !exact.is_empty() || !cfg!(any(windows, target_os = "macos")) {
        return exact;
    }
    // A name that is not valid Unicode equals no other, even folded: its lossy
    // form would tie it to another file.
    let folded = |name: &OsStr| name.to_str().map(str::to_lowercase);
    let Some(name) = folded(name) else {
        return exact;
    };
    entries
        .iter()
        .filter(|entry| folded(entry.name()).is_some_and(|listed| listed == name))
        .collect()
}

/// Shows a path's last component, or the whole path when it has none.
pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl fmt::Display for ListingErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFound => "not found",
            Self::PermissionDenied => "permission denied",
            Self::NotADirectory => "not a directory",
            Self::Other => "unreadable",
        })
    }
}

#[cfg(test)]
mod tests;
