//! A file dialog the library draws itself, over the file browser.
//!
//! [`FileDialogController`] owns one dialog's session: it is opened with a
//! [`FileDialogRequest`], shows a [`FileBrowser`] with a name field, a type
//! selector and confirm and cancel buttons, and retains a
//! [`FileDialogOutcome`] until the application takes it. [`FileDialog`]
//! presents it inside the owner's window. Like the browser, the dialog
//! performs no filesystem I/O: the host answers its [`DirectoryRequest`]s.
use crate::files::browser::{display_name, parent_folder, path_is_valid_folder, paths_equivalent};
use crate::shared::handler_slot::HandlerSlot;
use crate::{
    CurrentListing, DialogController, DialogOutcome, DialogStatus, DirectoryEntry,
    DirectoryRequest, DirectoryResponse, EntryKind, FileBrowserController, FileBrowserError,
    GeometryError, LinkTarget, ListSelection, ListingDelivery, ListingErrorKind, ReadSignal,
    RuntimeError, SelectionMode, Signal, StringRole, SurfaceDismissal, TextField, UiMessage,
    UiStrings,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod awaited;
mod memory;
mod operations;
mod view;
use awaited::Awaited;
pub use memory::{FileDialogMemory, FileDialogMemoryError};
pub use operations::{
    FileOperation, FileOperationError, FileOperationErrorKind, FileOperationRequest,
    FileOperationResponse, OperationDelivery,
};
pub use view::FileDialog;

/// What a file dialog asks the user for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FileDialogMode {
    /// One existing file.
    OpenFile,
    /// One or more existing files, reported in the order the list shows them.
    OpenFiles,
    /// One folder: the highlighted one, or the folder the dialog shows. The
    /// entry list shows folders only.
    ChooseFolder,
    /// A path to save to: a name typed into the name field, in the folder the
    /// dialog shows, or an existing file after the user agreed to replace it;
    /// see [`FileDialogRequest::replace_existing`].
    SaveFile,
}
impl FileDialogMode {
    /// The dialog's title, and what confirm says where it names no folder.
    fn role(self) -> StringRole {
        match self {
            Self::OpenFile | Self::OpenFiles => StringRole::FileDialogOpen,
            Self::ChooseFolder => StringRole::FileDialogChooseFolder,
            Self::SaveFile => StringRole::FileDialogSave,
        }
    }
}

/// Why a file dialog value was refused or a session could not start.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum FileDialogError {
    /// A session is open, its outcome has not been taken, or its mounted
    /// owner has not yet observed the closure in a flush.
    #[error("the file dialog is busy with a session")]
    Busy,
    /// No root folder was given.
    #[error("a file dialog needs at least one root folder")]
    NoRoots,
    /// A root or starting folder path was empty or drive-relative.
    #[error("the folder path {} is not valid", .0.display())]
    InvalidRoot(PathBuf),
    /// The same root folder was given twice.
    #[error("the root folder {} was given twice", .0.display())]
    DuplicateRoot(PathBuf),
    /// A context key that is empty, only whitespace, longer than
    /// [`FileDialogRequest::MAX_KEY_CHARS`] characters or holds a control
    /// character.
    #[error("a file dialog context is 1 to 64 visible characters")]
    InvalidContext,
    /// A filter whose identity breaks the rule of
    /// [`Self::InvalidContext`], whose label is blank or holds a control
    /// character, or with an extension that is empty, starts or ends with a
    /// dot, or holds a separator, `*`, `:`, whitespace or a control
    /// character; or a filter without extensions.
    #[error("the file filter is not valid")]
    InvalidFilter,
    /// Two filters of one request share an identity.
    #[error("the file filter {0:?} was given twice")]
    DuplicateFilter(String),
    /// A suggested name that is not one file name; see
    /// [`FileDialogRequest::suggested_name`].
    #[error("the suggested name is not one file name")]
    InvalidName,
    /// A place whose label is blank or holds a control character, or whose
    /// folder is the empty path.
    #[error("the place is not valid")]
    InvalidPlace,
    /// A dialog size below [`FileDialog::MINIMUM_SIZE`].
    #[error("the file dialog cannot be smaller than 480 by 320")]
    TooSmall,
    /// A row height or size that is not a valid length.
    #[error(transparent)]
    Geometry(#[from] GeometryError),
    /// The runtime refused a read or a write, for example during an update
    /// or after shutdown.
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
}
impl From<FileBrowserError> for FileDialogError {
    fn from(error: FileBrowserError) -> Self {
        match error {
            FileBrowserError::NoRoots => Self::NoRoots,
            FileBrowserError::InvalidRoot(path) | FileBrowserError::InvalidHome(path) => {
                Self::InvalidRoot(path)
            }
            FileBrowserError::DuplicateRoot(root) => Self::DuplicateRoot(root),
            FileBrowserError::Runtime(error) => Self::Runtime(error),
        }
    }
}

/// Whether `text` can label a file type or a place: not blank and free of
/// control characters.
fn valid_label(text: &str) -> bool {
    !text.trim().is_empty() && !text.chars().any(char::is_control)
}

/// Whether `text` can be a context key or a filter identity.
fn valid_key(text: &str) -> bool {
    text.chars().count() <= FileDialogRequest::MAX_KEY_CHARS && valid_label(text)
}

/// Whether `name` ends with a Windows-stripped dot/space or uses a reserved
/// DOS device stem (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`,
/// with or without an extension).
fn is_windows_reserved_name(name: &str) -> bool {
    if name.ends_with('.') || name.ends_with(' ') {
        return true;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Whether `name` is one file name: one normal path component without a
/// separator, and text the name field accepts ([`TextField::check`]), so the
/// dialog never judges a name the field refused to show. On Windows it also
/// rejects trailing dots/spaces and reserved DOS device stems. Names a
/// filesystem may still reject are the application's to discover when it writes.
fn valid_name(name: &str) -> bool {
    use std::path::Component;
    let separators: &[char] = if cfg!(windows) {
        &['/', '\\', ':', '\0']
    } else {
        &['/', '\0']
    };
    if cfg!(windows) && is_windows_reserved_name(name) {
        return false;
    }
    let mut components = Path::new(name).components();
    !name.is_empty()
        && !name.contains(separators)
        && TextField::check(name).is_ok()
        && matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
}

/// A folder the application offers as a shortcut beside a file dialog's
/// browser, from [`FileDialogController::places`].
///
/// The library has no places of its own: it cannot know the user's home or
/// documents folder, so the application supplies what it knows. The folder
/// need not be inside one of the controller's roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePlace {
    label: String,
    folder: PathBuf,
}
impl FilePlace {
    /// Creates a place shown as `label` that opens `folder`.
    ///
    /// # Errors
    /// [`FileDialogError::InvalidPlace`] for a label that is blank or holds
    /// a control character, and for the empty path.
    pub fn new(
        label: impl Into<String>,
        folder: impl Into<PathBuf>,
    ) -> Result<Self, FileDialogError> {
        let (label, folder) = (label.into(), folder.into());
        if !valid_label(&label) || !path_is_valid_folder(&folder) {
            return Err(FileDialogError::InvalidPlace);
        }
        Ok(Self { label, folder })
    }
    /// The text the place is shown as.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
    /// The folder the place opens.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

/// A file type the user can choose in a file dialog: an identity, a label
/// and the name extensions that belong to it.
///
/// A file passes the filter when its name, compared without regard to case,
/// ends with a dot and one of the extensions and has at least one character
/// before that dot; a name that is not valid Unicode is compared through its
/// lossy text. Folders are never filtered out.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::FileFilter;
/// use std::ffi::OsStr;
///
/// let archives = FileFilter::new("archives", "Archives", ["zip", "tar.gz"])?;
/// assert!(archives.matches(OsStr::new("Backup.TAR.GZ")));
/// assert!(!archives.matches(OsStr::new(".zip")));
/// assert!(FileFilter::new("bad", "Bad", ["*.zip"]).is_err());
/// # Ok::<(), pert_ui::FileDialogError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    id: String,
    label: String,
    /// Lowercased, without the leading dot; empty for a filter all files pass.
    extensions: Vec<String>,
}
impl FileFilter {
    /// Creates a filter for names ending in one of `extensions`, each given
    /// without its leading dot (`"txt"`, `"tar.gz"`). `id` identifies the
    /// filter in a [`FileDialogSelection`] and, later, in remembered choices;
    /// `label` is what the selector shows.
    ///
    /// # Errors
    /// [`FileDialogError::InvalidFilter`] for an identity that is not 1 to
    /// [`FileDialogRequest::MAX_KEY_CHARS`] characters, is only whitespace
    /// or holds a control character; for a blank label; without any
    /// extension; and for an extension that is empty, starts or ends with a
    /// dot, or holds `/`, `\`, `*`, `:`, whitespace or a control character.
    /// A label that is blank or holds a control character is refused too.
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, FileDialogError> {
        let extensions: Vec<String> = extensions
            .into_iter()
            .map(|extension| extension.into().to_lowercase())
            .collect();
        let valid = |extension: &String| {
            !extension.is_empty()
                && !extension.starts_with('.')
                && !extension.ends_with('.')
                && !extension.chars().any(|c| {
                    matches!(c, '/' | '\\' | '*' | ':') || c.is_whitespace() || c.is_control()
                })
        };
        if extensions.is_empty() || !extensions.iter().all(valid) {
            return Err(FileDialogError::InvalidFilter);
        }
        Self::build(id.into(), label.into(), extensions)
    }
    /// Creates a filter every file passes, such as "All files".
    ///
    /// # Errors
    /// [`FileDialogError::InvalidFilter`] for an invalid identity, or a label
    /// that is blank or holds a control character, as [`Self::new`].
    pub fn all(id: impl Into<String>, label: impl Into<String>) -> Result<Self, FileDialogError> {
        Self::build(id.into(), label.into(), Vec::new())
    }
    fn build(id: String, label: String, extensions: Vec<String>) -> Result<Self, FileDialogError> {
        if !valid_key(&id) || !valid_label(&label) {
            return Err(FileDialogError::InvalidFilter);
        }
        Ok(Self {
            id,
            label,
            extensions,
        })
    }
    /// The filter's identity.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The text the selector shows.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
    /// The extensions, lowercased and without their leading dots; empty for
    /// a filter every file passes.
    #[must_use]
    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }
    /// Whether a file called `name` passes the filter.
    #[must_use]
    pub fn matches(&self, name: &OsStr) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        let name = name.to_string_lossy().to_lowercase();
        self.extensions.iter().any(|extension| {
            name.len() > extension.len() + 1
                && name.ends_with(extension.as_str())
                && name[..name.len() - extension.len()].ends_with('.')
        })
    }
}

/// The configuration of one file dialog session, given to
/// [`FileDialogController::open`].
///
/// It is plain data, fixed for the session it opens: what is asked for, the
/// texts, the file types offered and where to start. Builders replace earlier
/// values. The title and the confirm caption are fixed strings rather than
/// bindings, because a request is meant to travel, later also to an
/// operating-system dialog; a text that is not given comes from the installed
/// string table and follows a later change of it.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{FileDialogMode, FileDialogRequest, FileFilter};
///
/// let request = FileDialogRequest::new(FileDialogMode::SaveFile)
///     .title("Export drawing")
///     .filters([
///         FileFilter::new("png", "PNG image", ["png"])?,
///         FileFilter::new("svg", "SVG drawing", ["svg"])?,
///     ])?
///     .suggested_name("drawing")?;
/// assert_eq!(request.mode(), FileDialogMode::SaveFile);
/// # Ok::<(), pert_ui::FileDialogError>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct FileDialogRequest {
    mode: FileDialogMode,
    title: Option<String>,
    accept_label: Option<String>,
    context: Option<String>,
    filters: Vec<FileFilter>,
    start: Option<PathBuf>,
    name: String,
    append_extension: bool,
    replace_existing: bool,
    show_hidden: Option<bool>,
}
impl FileDialogRequest {
    /// The most characters a context key or a filter identity can have.
    pub const MAX_KEY_CHARS: usize = 64;

    /// Creates a request with the mode's default texts, no file types, no
    /// suggested name and no starting folder or context; see
    /// [`Self::start_folder`] for where such a session starts.
    pub fn new(mode: FileDialogMode) -> Self {
        Self {
            mode,
            title: None,
            accept_label: None,
            context: None,
            filters: Vec::new(),
            start: None,
            name: String::new(),
            append_extension: true,
            replace_existing: true,
            show_hidden: None,
        }
    }
    /// Names the dialog. Without it the title is the mode's text from the
    /// string table.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    /// Captions the confirm button, replacing every default caption,
    /// including [`FileDialogMode::ChooseFolder`]'s, which names the folder
    /// it will accept. The question about replacing a file keeps its own
    /// caption.
    pub fn accept_label(mut self, label: impl Into<String>) -> Self {
        self.accept_label = Some(label.into());
        self
    }
    /// Names the purpose of the dialog, such as `"open-project"`. A
    /// controller with a [`FileDialogMemory`] remembers the folder and the
    /// file type per purpose; requests without a context share one unnamed
    /// purpose. Without a memory the key has no effect.
    ///
    /// # Errors
    /// [`FileDialogError::InvalidContext`] unless the key is 1 to
    /// [`Self::MAX_KEY_CHARS`] characters, not only whitespace and free of
    /// control characters.
    pub fn context(mut self, key: impl Into<String>) -> Result<Self, FileDialogError> {
        let key = key.into();
        if !valid_key(&key) {
            return Err(FileDialogError::InvalidContext);
        }
        self.context = Some(key);
        Ok(self)
    }
    /// Offers file types. The first is selected when the session starts,
    /// unless the controller's [`FileDialogMemory`] remembers another of
    /// them for the request's context, and the selected one restricts which
    /// files the list shows. Without
    /// filters, the default, every file shows and the dialog has no selector.
    /// [`FileDialogMode::ChooseFolder`] ignores them.
    ///
    /// # Errors
    /// [`FileDialogError::DuplicateFilter`] when two filters share an
    /// identity.
    pub fn filters(
        mut self,
        filters: impl IntoIterator<Item = FileFilter>,
    ) -> Result<Self, FileDialogError> {
        let filters: Vec<FileFilter> = filters.into_iter().collect();
        let mut seen = BTreeSet::new();
        for filter in &filters {
            if !seen.insert(filter.id()) {
                return Err(FileDialogError::DuplicateFilter(filter.id().to_owned()));
            }
        }
        self.filters = filters;
        Ok(self)
    }
    /// The folder the session starts in. It need not be inside a root. An
    /// explicit starting folder is used as given: it takes precedence over a
    /// folder the controller's [`FileDialogMemory`] remembers, and no other
    /// folder is tried when its listing fails. Without one the session
    /// starts in the remembered folder, else in the controller's first root.
    /// To prefer a remembered folder over a default of the application's,
    /// set this only when [`FileDialogMemory::last_folder`] is `None`.
    /// # Errors
    /// [`FileDialogError::InvalidRoot`] for an empty path (or on Windows a
    /// bare drive-relative path such as `C:`).
    pub fn start_folder(mut self, folder: impl Into<PathBuf>) -> Result<Self, FileDialogError> {
        let folder = folder.into();
        if !path_is_valid_folder(&folder) {
            return Err(FileDialogError::InvalidRoot(folder));
        }
        self.start = Some(folder);
        Ok(self)
    }
    /// The name field's initial text in [`FileDialogMode::SaveFile`]; other
    /// modes ignore it.
    ///
    /// # Errors
    /// [`FileDialogError::InvalidName`] unless `name` is one file name: not
    /// empty, one normal path component (so not `.` or `..`), and without
    /// `/` or a control character, or on Windows `\` or `:`.
    pub fn suggested_name(mut self, name: impl Into<String>) -> Result<Self, FileDialogError> {
        let name = name.into();
        if !valid_name(&name) {
            return Err(FileDialogError::InvalidName);
        }
        self.name = name;
        Ok(self)
    }
    /// Whether [`FileDialogMode::SaveFile`] completes a typed name that has
    /// no extension with the selected filter's first one: with the filter
    /// `txt`, `report` becomes `report.txt` and `.env` becomes `.env.txt`,
    /// while `report.`, `a.tar.gz` and `photo.png` stay as typed. On by
    /// default.
    pub fn append_extension(mut self, append: bool) -> Self {
        self.append_extension = append;
        self
    }
    /// Whether [`FileDialogMode::SaveFile`] may choose an existing file, after
    /// asking about replacing it. On by default; other modes ignore it.
    ///
    /// Off, for an action that never overwrites, the dialog never asks: it
    /// says that the name is taken and stays open, whether the name was typed
    /// or the file activated. It compares names as its listing spells them, on
    /// Windows and macOS without regard to case, and the listing may be out of
    /// date. A folder that treats other spellings as one name, or a file made
    /// meanwhile, can still hold the accepted path, so create the file with
    /// [`create_new`](std::fs::OpenOptions::create_new).
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{FileDialogMode, FileDialogRequest};
    ///
    /// let export = FileDialogRequest::new(FileDialogMode::SaveFile).replace_existing(false);
    /// assert!(!export.replaces_existing());
    /// ```
    pub fn replace_existing(mut self, replace: bool) -> Self {
        self.replace_existing = replace;
        self
    }
    /// Whether the session starts with [hidden](DirectoryEntry::is_hidden) files
    /// and folders shown. Without it the session starts with what the
    /// controller's [`FileDialogMemory`] remembers, and leaves them out when
    /// that remembers nothing; without a memory it starts as the controller's
    /// last session ended, and the first leaves them out. The user can change
    /// it at any time.
    ///
    /// A hidden file counts as an existing one also while it is left out, so
    /// saving under its name asks before replacing it.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{FileDialogMode, FileDialogRequest};
    ///
    /// // Settings files usually start with a dot.
    /// let settings = FileDialogRequest::new(FileDialogMode::OpenFile).show_hidden(true);
    /// assert_eq!(settings.shows_hidden(), Some(true));
    /// ```
    pub fn show_hidden(mut self, shown: bool) -> Self {
        self.show_hidden = Some(shown);
        self
    }
    /// What the request asks for.
    #[must_use]
    pub fn mode(&self) -> FileDialogMode {
        self.mode
    }
    /// The title, when the request gives one.
    #[must_use]
    pub fn title_text(&self) -> Option<&str> {
        self.title.as_deref()
    }
    /// The confirm caption, when the request gives one.
    #[must_use]
    pub fn accept_text(&self) -> Option<&str> {
        self.accept_label.as_deref()
    }
    /// The context key, when the request gives one.
    #[must_use]
    pub fn context_key(&self) -> Option<&str> {
        self.context.as_deref()
    }
    /// The file types offered, in order.
    #[must_use]
    pub fn filter_list(&self) -> &[FileFilter] {
        &self.filters
    }
    /// The starting folder, when the request gives one.
    #[must_use]
    pub fn start(&self) -> Option<&Path> {
        self.start.as_deref()
    }
    /// The suggested name; empty without one.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether a typed name without an extension is completed.
    #[must_use]
    pub fn appends_extension(&self) -> bool {
        self.append_extension
    }
    /// Whether a save may choose an existing file; see
    /// [`Self::replace_existing`].
    #[must_use]
    pub fn replaces_existing(&self) -> bool {
        self.replace_existing
    }
    /// Whether the session starts with hidden files shown, when the request
    /// says so; see [`Self::show_hidden`].
    #[must_use]
    pub fn shows_hidden(&self) -> Option<bool> {
        self.show_hidden
    }
}

/// What the user chose in a file dialog: one or more paths and the file type
/// that was selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDialogSelection {
    paths: Vec<PathBuf>,
    filter: Option<String>,
    remembered: bool,
}
impl FileDialogSelection {
    /// The chosen paths; never empty. Several files are in the order the
    /// list showed them. The path of a listed entry is the one its listing
    /// delivered, unchanged; a new save target is the dialog's folder joined
    /// with the typed name.
    #[must_use]
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
    /// The chosen paths, owned.
    #[must_use]
    pub fn into_paths(self) -> Vec<PathBuf> {
        self.paths
    }
    /// The identity of the file type selected when the user confirmed, or
    /// `None` when the request offered none and for
    /// [`FileDialogMode::ChooseFolder`], which shows no selector. A save
    /// dialog offering several formats learns the chosen one here.
    #[must_use]
    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }
    /// Whether the controller's [`FileDialogMemory`] took the folder the
    /// dialog showed. It is `false` without a memory, and with one when the
    /// folder's path cannot be stored (see the memory's rules for paths); a
    /// host that persists the memory can then tell the user that this folder
    /// will not be offered again.
    #[must_use]
    pub const fn folder_remembered(&self) -> bool {
        self.remembered
    }
}

/// Why a file dialog session ended without being shown to its end.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FileDialogFailure {
    /// The dialog's surface could not be shown: another modal occupies its
    /// scope, or there is no room for it. The second can also end a session
    /// that was visible.
    Surface(SurfaceDismissal),
    /// The session was reserved but its starting state could not be written
    /// or its first listing requested; [`FileDialogController::open`]
    /// returned the same error.
    Start(RuntimeError),
}

/// How a file dialog session ended. Retained by the controller until
/// [`FileDialogController::take_outcome`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FileDialogOutcome {
    /// The user confirmed a choice.
    Accepted(FileDialogSelection),
    /// The user declined: the cancel button, Escape or
    /// [`FileDialogController::cancel`].
    Cancelled,
    /// The session ended without a response, for example because its owner
    /// was removed or hidden.
    Dismissed(SurfaceDismissal),
    /// The session could not be shown or started.
    Failed(FileDialogFailure),
}

/// Whether a file dialog has a session; from
/// [`FileDialogController::status`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDialogStatus {
    /// No session is open and no outcome waits.
    Idle,
    /// A session is open: requested or showing.
    Open,
    /// A session ended and its outcome waits for
    /// [`FileDialogController::take_outcome`].
    Finished,
}

/// Why confirm was refused in place; the status line shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Refusal {
    Unusable,
    NotAllFiles,
    InvalidName,
    AmbiguousName,
    /// An existing file has the name, and the request replaces none.
    NameTaken,
    /// The host could not create the folder; its message says why.
    CreateFailed(String),
}
impl Refusal {
    fn text(&self, strings: &UiStrings) -> String {
        let role = match self {
            Self::Unusable => StringRole::FileDialogUnusable,
            Self::NotAllFiles => StringRole::FileDialogNotAllFiles,
            Self::InvalidName => StringRole::FileDialogInvalidName,
            Self::AmbiguousName => StringRole::FileDialogAmbiguousName,
            Self::NameTaken => StringRole::FileDialogNameTaken,
            Self::CreateFailed(reason) => {
                return strings.format(UiMessage::FileDialogCreateFailed { reason });
            }
        };
        strings.text(role).to_owned()
    }
}

/// Where the user is in the session.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// Choosing in the browser.
    Choosing,
    /// Asked whether this existing file may be replaced.
    Asked(PathBuf),
    /// Typing a new folder's name.
    Naming,
    /// Waiting for the host to create the folder.
    Creating,
}
impl Step {
    /// Whether the user is creating a folder.
    fn is_folder(&self) -> bool {
        matches!(self, Self::Naming | Self::Creating)
    }
}

/// The handler the host takes file operations with.
type OperationHandler = dyn FnMut(FileOperationRequest) -> Result<(), FileOperationError>;

/// What confirm does in the dialog's present state.
#[derive(Clone, Debug, PartialEq)]
enum Decision {
    /// The confirm button is disabled.
    Unavailable,
    Refuse(Refusal),
    Navigate(PathBuf),
    Accept(Vec<PathBuf>),
    /// Ask before replacing this existing file.
    Ask(PathBuf),
}

fn is_folder(entry: &DirectoryEntry) -> bool {
    entry.opens_as_directory()
}
fn is_file(entry: &DirectoryEntry) -> bool {
    entry.error().is_none()
        && matches!(
            entry.kind(),
            EntryKind::File | EntryKind::Symlink(LinkTarget::File)
        )
}

impl FileDialogRequest {
    /// What saving under the name of a listed `entry` does.
    fn replaces(&self, entry: &DirectoryEntry) -> Decision {
        if is_folder(entry) {
            Decision::Navigate(entry.path().to_owned())
        } else if !is_file(entry) {
            Decision::Refuse(Refusal::Unusable)
        } else if self.replace_existing {
            Decision::Ask(entry.path().to_owned())
        } else {
            Decision::Refuse(Refusal::NameTaken)
        }
    }
}

/// The state confirm is judged from.
struct Facts<'a> {
    request: &'a FileDialogRequest,
    listing: &'a [DirectoryEntry],
    current: &'a Path,
    /// The shown entry on the active row.
    active: Option<&'a DirectoryEntry>,
    /// The shown entries that are selected, in display order.
    selected: Vec<&'a DirectoryEntry>,
    name: &'a str,
    /// The listed file the name field's text was copied from, while it stands.
    origin: Option<&'a DirectoryEntry>,
    filter: Option<&'a FileFilter>,
}
impl Facts<'_> {
    fn decide(&self) -> Decision {
        match self.request.mode {
            FileDialogMode::OpenFile => match self.active {
                None => Decision::Unavailable,
                Some(entry) if is_folder(entry) => Decision::Navigate(entry.path().to_owned()),
                Some(entry) if is_file(entry) => Decision::Accept(vec![entry.path().to_owned()]),
                Some(_) => Decision::Refuse(Refusal::Unusable),
            },
            FileDialogMode::OpenFiles => match self.selected.as_slice() {
                [] => Decision::Unavailable,
                entries if entries.iter().all(|entry| is_file(entry)) => Decision::Accept(
                    entries
                        .iter()
                        .map(|entry| entry.path().to_owned())
                        .collect(),
                ),
                [entry] if is_folder(entry) => Decision::Navigate(entry.path().to_owned()),
                _ => Decision::Refuse(Refusal::NotAllFiles),
            },
            FileDialogMode::ChooseFolder => match self.active {
                Some(entry) if is_folder(entry) => Decision::Accept(vec![entry.path().to_owned()]),
                _ => Decision::Accept(vec![self.current.to_owned()]),
            },
            FileDialogMode::SaveFile => self.save(),
        }
    }
    /// The listed entries called `name`, on Windows and macOS without regard to
    /// case when none is called exactly that.
    fn named(&self, name: &str) -> Vec<&DirectoryEntry> {
        let exact: Vec<&DirectoryEntry> = self
            .listing
            .iter()
            .filter(|entry| entry.name() == OsStr::new(name))
            .collect();
        if !exact.is_empty() || !cfg!(any(windows, target_os = "macos")) {
            return exact;
        }
        // A name that is not valid Unicode equals no typed text, even folded:
        // its lossy form would tie the text to another file.
        let folded = name.to_lowercase();
        self.listing
            .iter()
            .filter(|entry| {
                let listed = entry.name().to_str();
                listed.is_some_and(|listed| listed.to_lowercase() == folded)
            })
            .collect()
    }
    fn save(&self) -> Decision {
        if self.name.is_empty() {
            return Decision::Unavailable;
        }
        if let Some(origin) = self.origin {
            return self.request.replaces(origin);
        }
        if !valid_name(self.name) {
            return Decision::Refuse(Refusal::InvalidName);
        }
        if let [folder] = self.named(self.name)[..]
            && is_folder(folder)
        {
            return Decision::Navigate(folder.path().to_owned());
        }
        let incomplete =
            self.request.append_extension && Path::new(self.name).extension().is_none();
        let extension = self.filter.and_then(|filter| filter.extensions().first());
        let resolved = match extension {
            Some(extension) if incomplete => format!("{}.{extension}", self.name),
            _ => self.name.to_owned(),
        };
        match self.named(&resolved)[..] {
            // The completed name is judged as the typed one was.
            [] if !valid_name(&resolved) => Decision::Refuse(Refusal::InvalidName),
            [] => Decision::Accept(vec![self.current.join(resolved)]),
            [entry] => self.request.replaces(entry),
            _ => Decision::Refuse(Refusal::AmbiguousName),
        }
    }
}

/// The session's configuration as the mounted dialog reads it. Compared by
/// allocation: every session installs a new one.
#[derive(Clone)]
struct Config(Rc<FileDialogRequest>);
impl PartialEq for Config {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A listed file the name field's text was copied from.
struct Origin {
    text: String,
    path: PathBuf,
}

/// What one session keeps between its opening and its outcome.
#[derive(Default)]
struct Session {
    /// The memory the session started from and writes to when accepted.
    memory: Option<FileDialogMemory>,
    /// The entry list's sort when the session started, so an accept writes
    /// the sort only when the session changed it.
    sort: crate::EntrySort,
    /// Whether hidden entries showed when the session started, for the same
    /// reason.
    show_hidden: bool,
    /// The listed file the name field's text was copied from.
    origin: Option<Origin>,
    /// The accepted selection.
    selection: Option<FileDialogSelection>,
    /// Why the session failed to start.
    failure: Option<RuntimeError>,
}

/// The dialog's own requests for listings and what follows their answers.
#[derive(Default)]
struct Waits {
    /// The opening's search for the remembered folder.
    search: Awaited<Search>,
    /// A created folder to make active when the listing shows it.
    created: Awaited<PathBuf>,
}

struct Inner {
    /// Distinguishes this controller's mounted content from another's.
    id: u64,
    dialog: DialogController,
    browser: FileBrowserController,
    first_root: PathBuf,
    config: Signal<Config>,
    /// The selected filter's identity; empty without filters.
    filter: Signal<String>,
    name: Signal<String>,
    message: Signal<Option<Refusal>>,
    step: Signal<Step>,
    memory: RefCell<Option<FileDialogMemory>>,
    places: Signal<Vec<FilePlace>>,
    /// The memory's recent folders as the session found them.
    recent: Signal<Vec<PathBuf>>,
    folder_name: Signal<String>,
    /// The host's capability to perform file operations, if it has one.
    operations: HandlerSlot<OperationHandler>,
    new_folder: RefCell<crate::Permission>,
    /// Counts changes of the capability and the permission, so the mounted
    /// content reads them again.
    capability: Signal<u64>,
    /// The one operation the dialog waits for.
    operation_requests: crate::RequestTracker<()>,
    waits: Waits,
    session: RefCell<Session>,
    status: ReadSignal<FileDialogStatus>,
    texts: Texts,
    can_confirm: ReadSignal<bool>,
}

/// The texts the mounted dialog shows, derived from the session and the
/// installed string table.
#[derive(Clone)]
struct Texts {
    title: ReadSignal<String>,
    accept: ReadSignal<String>,
    cancel: ReadSignal<String>,
    message: ReadSignal<String>,
    question: ReadSignal<String>,
    choices: ReadSignal<Vec<crate::Choice<String>>>,
    shortcuts: ReadSignal<Rc<Shortcuts>>,
}

impl Texts {
    fn new(
        strings: &ReadSignal<UiStrings>,
        config: &Signal<Config>,
        step: &Signal<Step>,
        message: &Signal<Option<Refusal>>,
        browser: &FileBrowserController,
        places: &Signal<Vec<FilePlace>>,
        recent: &Signal<Vec<PathBuf>>,
    ) -> Result<Self, RuntimeError> {
        Ok(Self {
            accept: accept_caption(strings, config, step, browser)?,
            title: ReadSignal::combine((config, strings), |(config, strings)| {
                let given = config.0.title.clone();
                given.unwrap_or_else(|| strings.text(config.0.mode.role()).to_owned())
            })?,
            cancel: ReadSignal::combine((step, strings), |(step, strings)| {
                let role = match step {
                    Step::Choosing => StringRole::DialogCancel,
                    Step::Asked(_) | Step::Naming | Step::Creating => StringRole::FileDialogBack,
                };
                strings.text(role).to_owned()
            })?,
            message: ReadSignal::combine((message, strings), |(message, strings)| {
                message
                    .as_ref()
                    .map_or_else(String::new, |refusal| refusal.text(strings))
            })?,
            question: ReadSignal::combine((step, strings), |(step, strings)| match step {
                Step::Asked(candidate) => strings.format(UiMessage::FileDialogReplaceQuestion {
                    name: &display_name(candidate),
                }),
                _ => String::new(),
            })?,
            choices: config.map(|config: &Config| {
                config
                    .0
                    .filters
                    .iter()
                    .map(|filter| crate::Choice::new(filter.id().to_owned(), filter.label()))
                    .collect::<Vec<_>>()
            })?,
            shortcuts: ReadSignal::combine(
                (places, recent, strings),
                |(places, recent, strings)| {
                    Rc::new(Shortcuts {
                        places_heading: strings.text(StringRole::FileDialogPlaces).to_owned(),
                        places: places.clone(),
                        recent_heading: strings.text(StringRole::FileDialogRecent).to_owned(),
                        recent: recent.clone(),
                    })
                },
            )?,
        })
    }
}

/// What the confirm button says: what confirm does in the present step, and by
/// default, while the user chooses a folder, which one it accepts.
fn accept_caption(
    strings: &ReadSignal<UiStrings>,
    config: &Signal<Config>,
    step: &Signal<Step>,
    browser: &FileBrowserController,
) -> Result<ReadSignal<String>, RuntimeError> {
    let choosing = browser.clone();
    ReadSignal::combine(
        (
            config,
            strings,
            step,
            &browser.shown_entries(),
            &browser.selection().active(),
            &browser.current(),
        ),
        move |(config, strings, step, shown, active, current)| {
            match step {
                Step::Asked(_) => return strings.text(StringRole::FileDialogReplace).to_owned(),
                Step::Naming | Step::Creating => {
                    return strings.text(StringRole::FileDialogCreate).to_owned();
                }
                Step::Choosing => {}
            }
            let request = &config.0;
            if let Some(label) = &request.accept_label {
                return label.clone();
            }
            if request.mode != FileDialogMode::ChooseFolder {
                return strings.text(request.mode.role()).to_owned();
            }
            let folder = active_entry(&choosing, shown, active.as_deref())
                .filter(|entry| is_folder(entry))
                .map_or(current.as_path(), DirectoryEntry::path);
            strings.format(UiMessage::FileDialogChoose {
                name: &display_name(folder),
            })
        },
    )
}

/// Whether confirm is available, by the first checks of [`Facts::decide`]: it
/// never needs the listing searched for a name.
fn confirm_available(
    status: &ReadSignal<FileDialogStatus>,
    step: &Signal<Step>,
    config: &Signal<Config>,
    browser: &FileBrowserController,
    name: &Signal<String>,
    folder_name: &Signal<String>,
) -> Result<ReadSignal<bool>, RuntimeError> {
    // The shown paths, rebuilt only when the shown entries change, so a
    // moved selection is judged by lookups.
    let shown_paths = browser.shown_entries().map(|shown| {
        Rc::new(
            shown
                .iter()
                .map(|entry| entry.path().to_owned())
                .collect::<HashSet<PathBuf>>(),
        )
    })?;
    let judging = browser.clone();
    let selection = browser.selection();
    ReadSignal::combine(
        (
            status,
            step,
            config,
            &browser.listing(),
            &shown_paths,
            &selection.active(),
            &selection.selected(),
            name,
            folder_name,
        ),
        move |(status, step, config, listing, shown, active, selected, name, folder_name)| {
            if *status != FileDialogStatus::Open {
                return false;
            }
            let listed = matches!(listing, CurrentListing::Loaded(_));
            let is_shown = |key: &String| {
                judging
                    .path_of(key)
                    .is_some_and(|path| shown.contains(&path))
            };
            match step {
                Step::Asked(_) => true,
                // The host has the request already.
                Step::Creating => false,
                Step::Naming => listed && !folder_name.is_empty(),
                Step::Choosing if !listed => false,
                Step::Choosing => match config.0.mode {
                    FileDialogMode::ChooseFolder => true,
                    FileDialogMode::SaveFile => !name.is_empty(),
                    FileDialogMode::OpenFile => active.as_ref().is_some_and(is_shown),
                    FileDialogMode::OpenFiles => selected.iter().any(is_shown),
                },
            }
        },
    )
}

/// A step of the opening's search for a remembered folder that may be gone.
#[derive(Clone, Copy, Debug)]
enum Search {
    /// The remembered folder or one above it; whether that is the first root
    /// or it was tried before.
    Folder { root_tried: bool },
    /// The first root, after the folders above the remembered one.
    FirstRoot,
}

/// What the list beside the browser shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Shortcuts {
    places_heading: String,
    places: Vec<FilePlace>,
    recent_heading: String,
    recent: Vec<PathBuf>,
}
impl Shortcuts {
    fn is_empty(&self) -> bool {
        self.places.is_empty() && self.recent.is_empty()
    }
}

/// The selected shown entries in display order. Keys of hidden entries and
/// placeholder rows name no shown entry and are left out.
fn selected_entries<'a>(
    browser: &FileBrowserController,
    shown: &'a [DirectoryEntry],
    selected: &BTreeSet<String>,
) -> Vec<&'a DirectoryEntry> {
    let paths: BTreeSet<PathBuf> = selected
        .iter()
        .filter_map(|key| browser.path_of(key))
        .collect();
    shown
        .iter()
        .filter(|entry| paths.contains(entry.path()))
        .collect()
}

/// The shown entry on the active row, if an entry is there.
fn active_entry<'a>(
    browser: &FileBrowserController,
    shown: &'a [DirectoryEntry],
    active: Option<&str>,
) -> Option<&'a DirectoryEntry> {
    let path = browser.path_of(active?)?;
    shown.iter().find(|entry| entry.path() == path)
}

/// Application-owned state of a file dialog: its session, the browser it
/// shows and the outcome it retains.
///
/// Create it once, with the roots and the request callback a
/// [`FileBrowserController`] takes, mount a [`FileDialog`] that uses it, and
/// call [`Self::open`] with a [`FileDialogRequest`] whenever the user should
/// choose something. Creating it asks the host for nothing; each session
/// requests the listing of its starting folder. Hand the host's
/// [`DirectoryResponse`]s to [`Self::deliver`].
///
/// # Sessions
///
/// A session ends exactly once and the first ending wins, so accepting and
/// then removing the dialog in one input stays accepted. The outcome belongs
/// to the controller, not to a mounted component: read [`Self::status`] where
/// the application reacts and call [`Self::take_outcome`], which returns the
/// outcome once. [`Self::open`] is refused as
/// [`FileDialogError::Busy`] during a session, until its outcome is taken,
/// and after an ending until the mounted dialog has observed it in a flush.
/// After the runtime has shut down nothing can be read, so take an outcome
/// the application must act on before then.
///
/// A session opened while no [`FileDialog`] uses the controller is reserved
/// and shows nothing until one mounts or [`Self::cancel`] ends it. Removing
/// the mounted dialog, or logically hiding it or an ancestor, ends an open
/// session as [`FileDialogOutcome::Dismissed`]; a natively hidden window only
/// suspends it. A listing that fails is shown in the dialog and ends nothing.
///
/// # What confirm accepts
///
/// Confirm is the confirm button, Enter in the name field or
/// [`Self::accept`]; activating a file (Enter or a double click) confirms
/// that file. It is unavailable while the shown folder is loading or failed.
/// An entry counts when the list shows it: one hidden by the type filter or
/// the filter text is ignored, as are the list's placeholder rows.
///
/// - [`FileDialogMode::OpenFile`]: the active entry. A file is accepted, a
///   folder opened; anything else (a broken link, a device, an unreadable
///   entry) is refused with a message and the session continues.
/// - [`FileDialogMode::OpenFiles`]: the selected entries. All files are
///   accepted in display order; one folder alone is opened; any other mix is
///   refused. Activating a file accepts that file alone.
/// - [`FileDialogMode::ChooseFolder`]: the active folder, or without one the
///   folder shown.
/// - [`FileDialogMode::SaveFile`]: the name field. A name copied from a
///   listed file by making it active stands for exactly that file. A typed
///   name must be one file name; the name of a listed folder opens it;
///   otherwise the name is completed as
///   [`FileDialogRequest::append_extension`] describes and looked up in the
///   folder's unfiltered listing. No entry: the folder joined with the name
///   is accepted. A file: the dialog asks before replacing it, and Replace
///   accepts that file's own path; a request that
///   [replaces no file](FileDialogRequest::replace_existing) refuses the name
///   instead. An unusable entry, or a name several
///   entries share, is refused.
///
/// The listing may be out of date, so an accepted path says what the user
/// chose, not what the filesystem holds.
///
/// # Memory and places
///
/// With a [`FileDialogMemory`] ([`Self::with_memory`]) a session starts in
/// the folder, and with the file type, of the last accepted session of its
/// request's [context](FileDialogRequest::context), unless the request names
/// a [starting folder](FileDialogRequest::start_folder). A remembered folder
/// may be gone: when its listing fails as
/// [`NotFound`](crate::ListingErrorKind::NotFound) or
/// [`NotADirectory`](crate::ListingErrorKind::NotADirectory) the dialog
/// requests its parent instead, then that folder's parent, and after the
/// last ancestor the first root, unless that was among them. Only the answer
/// to the request the search itself made continues it. Any other failure,
/// such as a folder the user may not read, is shown and ends the search, and
/// so does the user opening a folder, the one shown included, so an answer
/// that arrives late never moves the browser. A session with a memory also
/// starts with its entry list [sort](FileBrowserController::sort), or by name
/// ascending when the memory has none, and with its choice to show hidden
/// files, unless the request [makes it](FileDialogRequest::show_hidden), or
/// without them when the memory has none; without a memory the browser keeps
/// what the last session left. An accepted session is
/// written to the memory before its outcome can be taken, its sort and its
/// choice of hidden files only when the session changed them; no other ending
/// writes.
///
/// The dialog lists the memory's recent folders, as they were when the
/// session opened, and the application's [places](Self::places) beside the
/// browser; activating one opens its folder.
///
/// # Creating a folder
///
/// The dialog performs no file operation itself. With a handler from
/// [`Self::on_file_operation`] it shows a New folder button, in every mode,
/// once the folder it shows is listed: the user types a name, which must be
/// one file name, and confirm hands the host a [`FileOperationRequest`] for
/// that folder. While the host works, confirm is unavailable, so nothing is
/// sent twice. Back returns to the browser, and so does opening another
/// folder; either makes a later answer stale. The host's answer arrives
/// through [`Self::deliver_operation`]: after a success the folder is listed
/// again and the new folder made active when that listing shows it (hidden
/// files are shown for a new folder that is hidden), and a
/// failure is shown with the name kept. An answer the dialog no longer
/// waits for changes nothing. Starting to name a folder ends the search for
/// a remembered folder. Creating a folder never ends a session and writes
/// nothing to the memory.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     DirectoryEntry, Element, EntryKind, FileDialog, FileDialogController, FileDialogMode,
///     FileDialogOutcome, FileDialogRequest, FileDialogStatus, Label, Runtime, Viewport,
/// };
/// use std::{cell::RefCell, path::PathBuf, rc::Rc};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(900.0, 700.0, 1.0)?)?;
/// // A real host sends requests to a worker; this one keeps them.
/// let requests = Rc::new(RefCell::new(Vec::new()));
/// let queue = requests.clone();
/// let dialog = FileDialogController::new(&ui, ["/projects"], move |request| {
///     queue.borrow_mut().push(request)
/// })?;
/// ui.mount_tree(Element::new(
///     "open",
///     FileDialog::in_window(&ui, &dialog, Element::new("view", Label::new("Document"))),
/// ))?;
/// assert!(requests.borrow().is_empty());
///
/// dialog.open(FileDialogRequest::new(FileDialogMode::ChooseFolder))?;
/// ui.flush(ui.now())?;
/// let request = requests.borrow_mut().remove(0);
/// dialog.deliver(request.respond(Ok(vec![
///     DirectoryEntry::new("/projects/demo", EntryKind::Directory),
/// ])))?;
///
/// // The user confirms the folder shown.
/// assert!(dialog.accept()?);
/// assert_eq!(dialog.status().get()?, FileDialogStatus::Finished);
/// let Some(FileDialogOutcome::Accepted(selection)) = dialog.take_outcome()? else {
///     panic!("the session was accepted");
/// };
/// assert_eq!(selection.paths(), [PathBuf::from("/projects")]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
#[must_use]
pub struct FileDialogController(Rc<Inner>);
impl std::fmt::Debug for FileDialogController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileDialogController")
            .field("status", &self.0.status.get())
            .finish_non_exhaustive()
    }
}
impl FileDialogController {
    /// Creates an idle controller whose browser starts at `roots`, in order.
    /// It requests no listing until a session opens.
    ///
    /// `request` runs on the UI thread whenever the dialog needs a directory
    /// listed: during [`Self::open`] and this controller's other methods, and
    /// during the dialog's update. It must return promptly and must not
    /// block, perform I/O, write signals or call this controller; hand the
    /// request to a worker and deliver its answer with [`Self::deliver`].
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner).
    ///
    /// # Errors
    /// [`FileDialogError::NoRoots`] without a root,
    /// [`FileDialogError::InvalidRoot`] for one that is empty (or on Windows a
    /// drive without its separator, such as `C:`),
    /// [`FileDialogError::DuplicateRoot`] for a root given twice, and the
    /// runtime's refusal to create state as [`FileDialogError::Runtime`].
    pub fn new(
        ui: &impl crate::StateOwner,
        roots: impl IntoIterator<Item = impl Into<PathBuf>>,
        request: impl FnMut(DirectoryRequest) + 'static,
    ) -> Result<Self, FileDialogError> {
        thread_local! {
            static NEXT_ID: Cell<u64> = const { Cell::new(0) };
        }
        let roots: Vec<PathBuf> = roots.into_iter().map(Into::into).collect();
        let first_root = roots.first().cloned().ok_or(FileDialogError::NoRoots)?;
        let selection = ListSelection::new(ui, SelectionMode::Single);
        let browser = FileBrowserController::new_idle(ui, selection, roots, request)?;
        browser.set_show_hidden(false)?;
        let dialog = DialogController::new(ui);
        let config = ui.signal(Config(Rc::new(FileDialogRequest::new(
            FileDialogMode::OpenFile,
        ))));
        let filter = ui.signal(String::new());
        let name = ui.signal(String::new());
        let message = ui.signal(None::<Refusal>);
        let step = ui.signal(Step::Choosing);
        let status = dialog.status().map(|status| match status {
            DialogStatus::Idle => FileDialogStatus::Idle,
            DialogStatus::Open => FileDialogStatus::Open,
            DialogStatus::Finished(_) => FileDialogStatus::Finished,
        })?;
        let folder_name = ui.signal(String::new());
        let capability = ui.signal(0_u64);
        let places = ui.signal(Vec::<FilePlace>::new());
        let recent = ui.signal(Vec::<PathBuf>::new());
        let strings = ui.ui_settings().strings_binding()?;
        let texts = Texts::new(
            &strings, &config, &step, &message, &browser, &places, &recent,
        )?;
        let can_confirm =
            confirm_available(&status, &step, &config, &browser, &name, &folder_name)?;
        let controller = Self(Rc::new(Inner {
            id: NEXT_ID.with(|next| next.replace(next.get().wrapping_add(1))),
            dialog,
            browser,
            first_root,
            config,
            filter,
            name,
            message,
            step,
            folder_name,
            operations: HandlerSlot::default(),
            new_folder: RefCell::new(crate::Permission::from(true)),
            capability,
            operation_requests: crate::RequestTracker::new(),
            waits: Waits::default(),
            memory: RefCell::new(None),
            places,
            recent,
            session: RefCell::default(),
            status,
            texts,
            can_confirm,
        }));
        // The browser this controller owns holds it only weakly.
        let weak = Rc::downgrade(&controller.0);
        controller
            .0
            .browser
            .on_open(move |_, entry| match weak.upgrade() {
                Some(inner) => Self(inner).activated(entry),
                None => Ok(()),
            });
        Ok(controller)
    }

    /// Gives the controller a memory, replacing an earlier one: sessions
    /// then start where the last accepted session of their context was, and
    /// accepted sessions are recorded in it, by the rules on
    /// [`FileDialogMemory`]. It applies to every clone of the controller and
    /// from the next [`Self::open`]: a session that is open keeps, and when
    /// accepted writes to, the memory it started with. Call it where the
    /// controller is created.
    /// Any number of controllers may share one memory.
    pub fn with_memory(self, memory: &FileDialogMemory) -> Self {
        *self.0.memory.borrow_mut() = Some(memory.clone());
        self
    }

    /// Shows modification times in the dialog's entry list with `format`,
    /// replacing an earlier format; see
    /// [`FileBrowserController::set_time_format`], whose rules apply. Without
    /// one the list shows UTC as `YYYY-MM-DD HH:MM`. It applies to every
    /// clone of the controller and to every session.
    ///
    /// # Errors
    /// The runtime's refusal to record the change, such as a phase write
    /// error or `Closed` after shutdown; the earlier format then stays.
    pub fn set_time_format(
        &self,
        format: impl Fn(std::time::SystemTime) -> String + 'static,
    ) -> Result<(), RuntimeError> {
        self.0.browser.set_time_format(format)
    }

    /// Removes the time format, so the entry list shows UTC again.
    ///
    /// # Errors
    /// Same as [`Self::set_time_format`].
    pub fn clear_time_format(&self) -> Result<(), RuntimeError> {
        self.0.browser.clear_time_format()
    }

    /// Gives the dialog the user's home folder, which a typed path reaches as
    /// `~`, as [`FileBrowserController::set_home`] does. It applies to every
    /// clone of the controller and to every session.
    ///
    /// # Errors
    /// [`FileDialogError::InvalidRoot`] for a path that is empty (or on Windows
    /// a drive without its separator, such as `C:`).
    pub fn set_home(&self, home: impl Into<PathBuf>) -> Result<(), FileDialogError> {
        Ok(self.0.browser.set_home(home)?)
    }

    /// Gives the dialog the host's capability to perform file operations,
    /// replacing an earlier handler; with it the dialog offers a New folder
    /// button. It applies to every clone of the controller.
    ///
    /// `handler` receives each [`FileOperationRequest`] and hands it to
    /// whatever performs it, typically a worker; it must not call back into
    /// this controller. It returns `Err` when it could not take the request,
    /// which the dialog shows at once, the name still in its field. The
    /// answer comes later through [`Self::deliver_operation`].
    ///
    /// # Errors
    /// The runtime's refusal to record the capability, such as a phase write
    /// error or `Closed` after shutdown.
    pub fn on_file_operation(
        self,
        handler: impl FnMut(FileOperationRequest) -> Result<(), FileOperationError> + 'static,
    ) -> Result<Self, RuntimeError> {
        self.capability_changes()?;
        self.0.operations.set(Some(Box::new(handler)));
        Ok(self)
    }

    /// Restricts creating folders; allowed by default. Restrictions compose:
    /// each call adds to the earlier ones ([`Permission::and`](crate::Permission::and)),
    /// so a later call never lifts an earlier denial. The New folder button
    /// shows only while a handler is installed and the permission reads
    /// true, and the permission is read again when a request is handed to
    /// the host and when its answer arrives: a request is not sent, and an
    /// answer is [`OperationDelivery::Stale`], once it reads false. Revoking
    /// it while the user names a folder, or while the host works on one,
    /// takes the dialog back to its browser. It applies to every clone of
    /// the controller and to a mounted dialog.
    ///
    /// # Errors
    /// The runtime's refusal to record the change, such as a phase write
    /// error or `Closed` after shutdown; the permission is then unchanged.
    pub fn new_folder_permission(
        self,
        permission: impl Into<crate::Permission>,
    ) -> Result<Self, RuntimeError> {
        self.capability_changes()?;
        let earlier = self.0.new_folder.take();
        self.0.new_folder.replace(earlier.and(permission));
        Ok(self)
    }
    /// Has the mounted content read the capability and the permission again.
    fn capability_changes(&self) -> Result<(), RuntimeError> {
        self.0
            .capability
            .update(|revision| *revision = revision.wrapping_add(1))
    }
    /// Whether the host can create folders and the application allows it.
    pub(crate) fn may_create(&self) -> Result<bool, RuntimeError> {
        Ok(self.0.operations.is_installed() && self.0.new_folder.borrow().get()?)
    }
    fn is_open(&self) -> Result<bool, RuntimeError> {
        Ok(self.0.status.get()? == FileDialogStatus::Open)
    }
    /// The folder's entries, once it is listed.
    fn listed(&self) -> Result<Option<crate::EntryList>, RuntimeError> {
        Ok(match self.0.browser.listing().get()? {
            CurrentListing::Loaded(entries) => Some(entries),
            CurrentListing::Loading | CurrentListing::Failed(_) => None,
        })
    }

    /// Applies the host's answer to a [`FileOperationRequest`].
    ///
    /// The answer is applied while the dialog still waits for that request:
    /// the session it was made in is open, the user has not gone back or
    /// opened another folder, and creating folders is still permitted. A
    /// created folder is then shown: the dialog requests the listing of the
    /// folder again and, when that very listing arrives, makes the new folder
    /// active if the list shows it as a folder. A failure is shown with the
    /// name still in its field. Any other answer is
    /// [`OperationDelivery::Stale`] and changes nothing: it neither selects
    /// nor opens a folder, also when the operation succeeded.
    ///
    /// # Errors
    /// The runtime's read and write errors, such as a phase write error. The
    /// request then stays awaited, so the same response can be delivered
    /// again. `Exhausted` if request generations run out when the folder is
    /// listed again; the answer is applied then, and only the listing is
    /// missing.
    pub fn deliver_operation(
        &self,
        response: FileOperationResponse,
    ) -> Result<OperationDelivery, RuntimeError> {
        let inner = &self.0;
        let ticket = &response.request.ticket;
        if inner.operation_requests.status(ticket) != crate::TicketStatus::Current
            || !self.is_open()?
            || inner.step.get()? != Step::Creating
        {
            return Ok(OperationDelivery::Stale);
        }
        let current = inner.browser.current().get()?;
        if !self.may_create()? || response.request.parent() != current {
            self.end_folder()?;
            return Ok(OperationDelivery::Stale);
        }
        // The writes come first: a refused one leaves the ticket current.
        match &response.result {
            Err(error) => {
                self.creation_failed(error)?;
                inner.operation_requests.complete(ticket);
            }
            Ok(()) => {
                inner.step.set(Step::Choosing)?;
                inner.message.set(None)?;
                inner.operation_requests.complete(ticket);
                // Only the answer to this request points at the new folder.
                let listing = inner.browser.show(&current)?;
                let created = response.request.operation.target();
                inner.waits.created.wait(listing, created);
                inner.browser.dispatch()?;
            }
        }
        Ok(OperationDelivery::Applied)
    }
    /// The New folder button: asks for the new folder's name. A folder is
    /// created in a folder the dialog has listed, so the button waits for
    /// the listing; pressing it ends the opening's search for a remembered
    /// folder, since the user has chosen to work where the dialog is.
    pub(crate) fn begin_folder(&self) -> Result<(), RuntimeError> {
        let inner = &self.0;
        if !self.is_open()?
            || inner.step.get()? != Step::Choosing
            || !self.may_create()?
            || self.listed()?.is_none()
        {
            return Ok(());
        }
        inner.folder_name.set(String::new())?;
        inner.message.set(None)?;
        inner.step.set(Step::Naming)?;
        inner.waits.search.forget();
        Ok(())
    }
    /// Leaves folder creation: a request the host still holds becomes stale.
    pub(crate) fn end_folder(&self) -> Result<(), RuntimeError> {
        if self.0.step.get()?.is_folder() {
            self.0.step.set(Step::Choosing)?;
            self.0.message.set(None)?;
        }
        self.0.operation_requests.cancel(&());
        Ok(())
    }
    /// The host could not create the folder: back to its name, saying why.
    fn creation_failed(&self, error: &FileOperationError) -> Result<(), RuntimeError> {
        self.0.step.set(Step::Naming)?;
        let reason = error.message().to_owned();
        self.0.message.set(Some(Refusal::CreateFailed(reason)))
    }
    /// Confirm while a folder is being named: validates the name and hands
    /// the request to the host.
    fn create_folder(&self) -> Result<(), RuntimeError> {
        let inner = &self.0;
        if !self.may_create()? {
            return self.end_folder();
        }
        let name = inner.folder_name.get()?;
        if name.is_empty() || self.listed()?.is_none() {
            return Ok(());
        }
        if !valid_name(&name) {
            return inner.message.set(Some(Refusal::InvalidName));
        }
        let parent = inner.browser.current().get()?;
        // The writes come first: a refused one issues no ticket.
        inner.message.set(None)?;
        inner.step.set(Step::Creating)?;
        let ticket = match inner.operation_requests.issue(()) {
            Ok(ticket) => ticket,
            Err(error) => {
                inner.step.set(Step::Naming)?;
                return Err(error);
            }
        };
        let request = FileOperationRequest {
            ticket: ticket.clone(),
            operation: FileOperation::CreateFolder { parent, name },
        };
        let handed = inner.operations.try_call(|handler| handler(request));
        let handed = handed.unwrap_or_else(|| {
            let unavailable = FileOperationErrorKind::Unavailable;
            Err(FileOperationError::new(unavailable, String::new()))
        });
        // A refusal counts only while this request is still the awaited one.
        if let Err(error) = handed
            && inner.operation_requests.status(&ticket) == crate::TicketStatus::Current
        {
            inner.operation_requests.cancel(&());
            self.creation_failed(&error)?;
        }
        Ok(())
    }
    /// Makes a created folder active when the listing its creation asked for
    /// has it as a folder. That listing ends the wait whatever it holds, so
    /// a failed or changed folder is shown as it is and nothing is created
    /// again.
    fn reveal(&self, created: &Path) -> Result<(), RuntimeError> {
        let browser = &self.0.browser;
        let Some(entries) = self.listed()? else {
            return Ok(());
        };
        let found = entries.iter().find(|entry| entry.path() == created);
        if let Some(folder) = found.filter(|entry| is_folder(entry)) {
            // The user asked for this folder, so it must not vanish.
            if folder.is_hidden() {
                browser.set_show_hidden(true)?;
            }
            browser.select_entry(created)?;
        }
        Ok(())
    }

    /// The places the dialog offers beside its browser, which the
    /// application writes or binds; empty at first. Activating a place opens
    /// its folder. The list is application data: it is not stored in a
    /// [`FileDialogMemory`]. A change shows in an open session as well. A
    /// place given twice, with the same label and folder, is shown once.
    #[must_use]
    pub fn places(&self) -> Signal<Vec<FilePlace>> {
        self.0.places.clone()
    }

    /// Starts a session configured by `request`.
    ///
    /// The session is reserved first, and a refusal there changes nothing
    /// and requests nothing. Then the session's state is written and the
    /// browser navigates to the starting folder
    /// ([`FileDialogRequest::start_folder`], else the folder the memory
    /// remembers for the request's context, else the first root), which
    /// hands the host its listing request before this call returns. Should
    /// one of those steps fail after the reservation, nothing is rolled back:
    /// the session ends as [`FileDialogFailure::Start`] and the same error is
    /// returned.
    ///
    /// # Errors
    /// [`FileDialogError::Busy`] as described on the type;
    /// [`FileDialogError::Runtime`] for the runtime's refusal, such as
    /// `Closed` after shutdown, a phase write error inside an update, layout
    /// or paint, or `Exhausted` when request generations have run out.
    pub fn open(&self, request: FileDialogRequest) -> Result<(), FileDialogError> {
        self.0.dialog.open().map_err(|error| match error {
            RuntimeError::DialogBusy => FileDialogError::Busy,
            error => FileDialogError::Runtime(error),
        })?;
        self.0.session.replace(Session::default());
        self.0.waits.search.forget();
        self.0.waits.created.forget();
        // An operation of the earlier session is no longer waited for.
        self.0.operation_requests.cancel(&());
        if let Err(error) = self.start(request) {
            self.0.session.borrow_mut().failure = Some(error.clone());
            // The reservation stands, so the session ends rather than vanishes.
            let _ = self.0.dialog.cancel();
            return Err(error.into());
        }
        Ok(())
    }
    /// Writes a reserved session's starting state and requests its folder.
    fn start(&self, request: FileDialogRequest) -> Result<(), RuntimeError> {
        let inner = &self.0;
        let selection = inner.browser.selection();
        selection.set_mode(if request.mode == FileDialogMode::OpenFiles {
            SelectionMode::Multiple
        } else {
            SelectionMode::Single
        })?;
        selection.clear()?;
        inner.browser.filter().set(String::new())?;
        // The session keeps the memory it starts from: one given to the
        // controller later is the next session's.
        let memory = inner.memory.borrow().clone();
        // With a memory the session starts from its sort, the default when it
        // has none, never from one a session that was not accepted left;
        // without a memory the browser keeps the sort it has.
        if let Some(memory) = &memory {
            inner
                .browser
                .sort()
                .set(memory.last_sort().unwrap_or_default())?;
        }
        let sort = inner.browser.sort().get()?;
        let remembered = memory
            .as_ref()
            .map(|memory| memory.last_show_hidden().unwrap_or(false));
        if let Some(shown) = request.show_hidden.or(remembered) {
            inner.browser.set_show_hidden(shown)?;
        }
        let show_hidden = inner.browser.show_hidden().get()?;
        {
            let mut session = inner.session.borrow_mut();
            session.memory.clone_from(&memory);
            session.sort = sort;
            session.show_hidden = show_hidden;
        }
        let context = request.context.as_deref();
        let last_filter = memory
            .as_ref()
            .and_then(|memory| memory.last_filter(context));
        // A folder is not of a file type, so that mode selects none. A
        // remembered type the request no longer offers selects the first.
        inner.filter.set(
            request
                .filters
                .iter()
                .find(|filter| Some(filter.id()) == last_filter.as_deref())
                .or_else(|| request.filters.first())
                .filter(|_| request.mode != FileDialogMode::ChooseFolder)
                .map_or_else(String::new, |filter| filter.id().to_owned()),
        )?;
        inner.recent.set(
            memory
                .as_ref()
                .map_or_else(Vec::new, FileDialogMemory::recent_folders),
        )?;
        inner
            .name
            .set(if request.mode == FileDialogMode::SaveFile {
                request.name.clone()
            } else {
                String::new()
            })?;
        inner.message.set(None)?;
        inner.step.set(Step::Choosing)?;
        // Only a remembered folder is searched for: it may be gone since.
        let remembered = match (&request.start, &memory) {
            (None, Some(memory)) => memory.last_folder(context),
            _ => None,
        };
        let start = request
            .start
            .clone()
            .unwrap_or_else(|| inner.first_root.clone());
        inner.config.set(Config(Rc::new(request)))?;
        self.apply_predicate()?;
        match remembered {
            Some(folder) => {
                let root_tried = paths_equivalent(&folder, &inner.first_root);
                self.seek(&folder, Search::Folder { root_tried })
            }
            None => inner.browser.navigate(start),
        }
    }
    /// The file type selected in the session, if it offers any.
    fn selected_filter(&self) -> Result<Option<FileFilter>, RuntimeError> {
        let id = self.0.filter.get()?;
        let config = self.0.config.get()?;
        Ok(config
            .0
            .filters
            .iter()
            .find(|filter| filter.id() == id)
            .cloned())
    }
    /// Shows the files of the selected type, or folders only when a folder
    /// is asked for.
    fn apply_predicate(&self) -> Result<(), RuntimeError> {
        let mode = self.0.config.get()?.0.mode;
        let filter = self.selected_filter()?;
        self.0.browser.set_entry_predicate(move |entry| {
            is_folder(entry)
                || (mode != FileDialogMode::ChooseFolder
                    && filter
                        .as_ref()
                        .is_none_or(|filter| filter.matches(entry.name())))
        })
    }

    /// Applies the host's answer to one of the dialog's listing requests, as
    /// [`FileBrowserController::deliver`] does: a response is applied while
    /// it answers this controller's latest request for a directory the
    /// browser still wants, and is otherwise [`ListingDelivery::Stale`]. A
    /// response that arrives after its session ended is ordinary browser
    /// data under that rule; it never ends or accepts a session, and it
    /// moves one only as the search for a remembered folder that the type
    /// describes.
    ///
    /// # Errors
    /// Same as [`FileBrowserController::deliver`].
    pub fn deliver(&self, response: DirectoryResponse) -> Result<ListingDelivery, RuntimeError> {
        let asked = response.request().ticket.clone();
        let missing = response.listing().is_err_and(|error| {
            matches!(
                error.kind(),
                ListingErrorKind::NotFound | ListingErrorKind::NotADirectory
            )
        });
        let inner = &self.0;
        if !self.is_open()? || inner.step.get()? != Step::Choosing {
            // A path typed before this must not move the browser any more.
            inner.browser.stop_going()?;
        }
        let delivery = inner.browser.deliver(response)?;
        if delivery != ListingDelivery::Applied {
            return Ok(delivery);
        }
        // What the dialog waited for is over with this answer, and goes on
        // only where the dialog still shows the folder.
        let searched = inner.waits.search.answered(&asked);
        let created = inner.waits.created.answered(&asked);
        let shown = self.is_open()? && inner.browser.current().get()? == *asked.key();
        if let Some(step) = searched.filter(|_| shown && missing) {
            self.search_on(asked.key(), step)?;
        }
        if let Some(created) = created.filter(|_| shown) {
            self.reveal(&created)?;
        }
        // A copied name's tie to its file ends when a listing of the folder
        // no longer has the file; the file appearing again does not restore it.
        if let Some(entries) = self.listed()? {
            let mut session = inner.session.borrow_mut();
            session
                .origin
                .take_if(|origin| !entries.iter().any(|entry| entry.path() == origin.path));
        }
        Ok(delivery)
    }

    /// Shows `folder` as a step of the opening's search.
    fn seek(&self, folder: &Path, step: Search) -> Result<(), RuntimeError> {
        let inner = &self.0;
        let listing = inner.browser.show(folder)?;
        inner.waits.search.wait(listing, step);
        inner.browser.dispatch()
    }
    /// Continues the opening's search past `folder`, which is gone, with the
    /// folder above it, and after the last of those with the first root.
    fn search_on(&self, folder: &Path, step: Search) -> Result<(), RuntimeError> {
        let Search::Folder { root_tried } = step else {
            return Ok(());
        };
        let first_root = &self.0.first_root;
        match parent_folder(folder) {
            Some(parent) => {
                let root_tried = root_tried || parent == first_root;
                self.seek(parent, Search::Folder { root_tried })
            }
            None if !root_tried => self.seek(first_root, Search::FirstRoot),
            None => Ok(()),
        }
    }
    /// Opens `folder` from the list of places and recent folders.
    pub(crate) fn go_to(&self, folder: &Path) -> Result<(), RuntimeError> {
        let inner = &self.0;
        if !self.is_open()? || matches!(inner.step.get()?, Step::Asked(_)) {
            return Ok(());
        }
        inner.waits.search.forget();
        // Leaving the folder ends a folder creation in it.
        self.end_folder()?;
        inner.message.set(None)?;
        inner.browser.navigate(folder)
    }

    /// Whether a session is open or an outcome waits.
    #[must_use]
    pub fn status(&self) -> ReadSignal<FileDialogStatus> {
        self.0.status.clone()
    }

    /// The folder the dialog shows: the first root before the first session.
    #[must_use]
    pub fn current(&self) -> ReadSignal<PathBuf> {
        self.0.browser.current()
    }

    /// Takes the ended session's outcome and makes the controller idle.
    /// Returns `None` while idle or open, and once a mounted dialog's
    /// [`FileDialog::on_outcome`] callback has taken it: whichever takes
    /// first has the outcome. The outcome, with an accepted
    /// selection, is released only when the take succeeds.
    ///
    /// # Errors
    /// The status signal's read and write errors, such as `Closed` after
    /// shutdown or a phase write error; the outcome then stays.
    pub fn take_outcome(&self) -> Result<Option<FileDialogOutcome>, RuntimeError> {
        let Some(outcome) = self.0.dialog.take_outcome()? else {
            return Ok(None);
        };
        let (selection, failure) = {
            let mut session = self.0.session.borrow_mut();
            (session.selection.take(), session.failure.take())
        };
        Ok(Some(match (outcome, selection, failure) {
            (DialogOutcome::Accepted, Some(selection), _) => FileDialogOutcome::Accepted(selection),
            (_, _, Some(error)) => FileDialogOutcome::Failed(FileDialogFailure::Start(error)),
            (DialogOutcome::Failed(reason), ..) => {
                FileDialogOutcome::Failed(FileDialogFailure::Surface(reason))
            }
            (DialogOutcome::Dismissed(reason), ..) => FileDialogOutcome::Dismissed(reason),
            // Acceptance always stores a selection first; without one the
            // session reports that the user chose nothing.
            (DialogOutcome::Cancelled | DialogOutcome::Accepted, ..) => {
                FileDialogOutcome::Cancelled
            }
        }))
    }

    /// Ends an open session as [`FileDialogOutcome::Cancelled`]. Returns
    /// whether a session was open.
    ///
    /// # Errors
    /// The status signal's read and write errors.
    pub fn cancel(&self) -> Result<bool, RuntimeError> {
        self.0.dialog.cancel()
    }

    /// Does what the confirm button does, by the rules on the type, and
    /// returns whether that ended the session. It returns `false` when no
    /// session is open, when confirm is unavailable, and when it refused,
    /// opened a folder or asked about replacing a file.
    ///
    /// # Errors
    /// The runtime's read and write errors, such as a phase write error; a
    /// failed write ends nothing, and an accepted selection is then
    /// discarded with the session still open.
    pub fn accept(&self) -> Result<bool, RuntimeError> {
        let inner = &self.0;
        if !self.is_open()? {
            return Ok(false);
        }
        match inner.step.get()? {
            Step::Choosing => {}
            Step::Asked(candidate) => return self.finish(vec![candidate]),
            Step::Naming => return self.create_folder().map(|()| false),
            // The host has the request already.
            Step::Creating => return Ok(false),
        }
        let Some(listing) = self.listed()? else {
            return Ok(false);
        };
        let config = inner.config.get()?;
        let shown = inner.browser.shown_entries().get()?;
        let current = inner.browser.current().get()?;
        let selection = inner.browser.selection();
        let active_key = selection.active().get()?;
        let selected_keys = selection.selected().get()?;
        let name = inner.name.get()?;
        let filter = self.selected_filter()?;
        // A name's origin stands while the field still shows the copied text
        // and the listing still has its path; the entry judged is the
        // listing's present one, which may have become something else.
        let origin = match &inner.session.borrow().origin {
            Some(origin) if origin.text == name => {
                listing.iter().find(|entry| entry.path() == origin.path)
            }
            _ => None,
        };
        let decision = Facts {
            request: &config.0,
            listing: &listing,
            current: &current,
            active: active_entry(&inner.browser, &shown, active_key.as_deref()),
            selected: selected_entries(&inner.browser, &shown, &selected_keys),
            name: &name,
            origin,
            filter: filter.as_ref(),
        }
        .decide();
        self.follow(&config.0, decision)
    }
    fn follow(
        &self,
        request: &FileDialogRequest,
        decision: Decision,
    ) -> Result<bool, RuntimeError> {
        let inner = &self.0;
        match decision {
            Decision::Unavailable => {}
            Decision::Refuse(refusal) => inner.message.set(Some(refusal))?,
            Decision::Navigate(folder) => {
                if request.mode == FileDialogMode::SaveFile {
                    inner.name.set(String::new())?;
                }
                inner.message.set(None)?;
                inner.browser.navigate(folder)?;
            }
            Decision::Ask(candidate) => {
                inner.message.set(None)?;
                inner.step.set(Step::Asked(candidate))?;
            }
            Decision::Accept(paths) => return self.finish(paths),
        }
        Ok(false)
    }
    /// Ends the session as accepted with `paths`.
    fn finish(&self, paths: Vec<PathBuf>) -> Result<bool, RuntimeError> {
        let filter = self.selected_filter()?.map(|filter| filter.id);
        let current = self.0.browser.current().get()?;
        let config = self.0.config.get()?;
        let sort = self.0.browser.sort().get()?;
        let show_hidden = self.0.browser.show_hidden().get()?;
        self.0.session.borrow_mut().selection = Some(FileDialogSelection {
            paths,
            filter,
            remembered: false,
        });
        let accepted = self.0.dialog.accept();
        let session = &mut *self.0.session.borrow_mut();
        if accepted != Ok(true) {
            // The selection and the ended session are kept together.
            session.selection = None;
            return accepted;
        }
        // The session is accepted; its memory is written before anything can
        // take the outcome.
        if let (Some(selection), Some(memory)) = (&mut session.selection, &session.memory) {
            let context = config.0.context_key();
            let view = memory::View {
                sort: Some(sort).filter(|sort| *sort != session.sort),
                show_hidden: Some(show_hidden).filter(|shown| *shown != session.show_hidden),
            };
            selection.remembered =
                memory.record(context, &current, selection.filter.as_deref(), view);
        }
        accepted
    }
    /// The browser reported an activated entry that is not a folder.
    fn activated(&self, entry: &DirectoryEntry) -> Result<(), RuntimeError> {
        let inner = &self.0;
        if !self.is_open()? || inner.step.get()? != Step::Choosing {
            return Ok(());
        }
        let config = inner.config.get()?;
        let mode = config.0.mode;
        if mode == FileDialogMode::ChooseFolder {
            return Ok(());
        }
        if !is_file(entry) {
            return inner.message.set(Some(Refusal::Unusable));
        }
        if mode == FileDialogMode::SaveFile {
            // The activated entry itself is the candidate, whatever the name
            // field can show of its name.
            self.name_from(entry)?;
            return self.follow(&config.0, config.0.replaces(entry)).map(drop);
        }
        self.finish(vec![entry.path().to_owned()]).map(|_| ())
    }
    /// Copies a listed file's name into the name field and remembers the
    /// entry as the text's origin.
    ///
    /// A name the field refuses ([`TextField::check`]), such as one with a
    /// control character or a Unicode line separator, is not copied: the
    /// field keeps its text and no origin is recorded.
    fn name_from(&self, entry: &DirectoryEntry) -> Result<(), RuntimeError> {
        let text = entry.name().to_string_lossy().into_owned();
        if TextField::check(&text).is_err() {
            return Ok(());
        }
        self.0.name.set(text.clone())?;
        self.0.session.borrow_mut().origin = Some(Origin {
            text,
            path: entry.path().to_owned(),
        });
        Ok(())
    }
    /// The cancel button: back from the replace question or from creating a
    /// folder, else cancel.
    fn back_or_cancel(&self) -> Result<(), RuntimeError> {
        match self.0.step.get()? {
            Step::Asked(_) => self.0.step.set(Step::Choosing),
            Step::Naming | Step::Creating => self.end_folder(),
            Step::Choosing => self.cancel().map(|_| ()),
        }
    }
    /// The user changed what confirm is judged from: the refusal shown no
    /// longer describes it, a newly selected type filters the list, and in
    /// a save dialog a file that became active names the target.
    fn observed(&self, change: view::Change) -> Result<(), RuntimeError> {
        let inner = &self.0;
        if !self.is_open()? {
            return Ok(());
        }
        if change.filter {
            self.apply_predicate()?;
        }
        // An edit ends a copied name's tie to its file, also when the text
        // later reads the same again; so does leaving the folder.
        let name = inner.name.get()?;
        let edited = |origin: &mut Origin| change.current || (change.name && origin.text != name);
        inner.session.borrow_mut().origin.take_if(edited);
        // The application withdrew the permission to create folders, or the
        // user left the folder one was being created in.
        if change.revoked || change.current {
            self.end_folder()?;
        }
        // The user went elsewhere: the opening's search is over.
        if change.current {
            let current = inner.browser.current().get()?;
            inner.waits.search.keep_only(&current);
        }
        if inner.message.get()?.is_some() {
            inner.message.set(None)?;
        }
        if change.active && inner.config.get()?.0.mode == FileDialogMode::SaveFile {
            let shown = inner.browser.shown_entries().get()?;
            let active = inner.browser.selection().active().get()?;
            let active = active_entry(&inner.browser, &shown, active.as_deref());
            if let Some(entry) = active.filter(|entry| is_file(entry)) {
                self.name_from(entry)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
