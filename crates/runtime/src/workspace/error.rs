//! Why a document or one of its entries is refused, and what a restore reports.

use super::{Workspace, WorkspacePath};

/// A schema violation in a workspace document.
///
/// Every variant rejects the whole document: an unknown format is never applied
/// in part, and old data is never reinterpreted. Structure drift, where the
/// application's own tree changed between sessions, is not an error here; it is
/// reported per entry in a [`WorkspaceReport`].
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum WorkspaceError {
    /// The document was written by another schema revision.
    #[error("workspace schema version {found} is not supported (this build writes {supported})")]
    UnsupportedVersion {
        /// The revision the document declares.
        found: u32,
        /// The revision this build supports.
        supported: u32,
    },
    /// The text does not follow the document grammar.
    #[error("malformed workspace document: {0}")]
    Malformed(String),
    /// More entries than [`Workspace::MAX_ENTRIES`].
    #[error(
        "workspace document holds more than {} entries",
        Workspace::MAX_ENTRIES
    )]
    TooManyEntries,
    /// More bytes than [`Workspace::MAX_DOCUMENT_BYTES`].
    #[error(
        "workspace document is larger than {} bytes",
        Workspace::MAX_DOCUMENT_BYTES
    )]
    TooLarge,
    /// An encoded path longer than [`Workspace::MAX_PATH_BYTES`].
    #[error("workspace path is longer than {} bytes", Workspace::MAX_PATH_BYTES)]
    PathTooLong,
    /// Text longer than [`Workspace::MAX_STRING_BYTES`].
    #[error("workspace text is longer than {} bytes", Workspace::MAX_STRING_BYTES)]
    TextTooLong,
    /// A control character in text, a key or a path segment.
    #[error("workspace text contains a control character")]
    ControlCharacter,
    /// A value name or kind tag outside 1 to [`ViewState::MAX_NAME_BYTES`](crate::ViewState::MAX_NAME_BYTES)
    /// bytes of `A-Za-z0-9_-`, or an empty map key.
    #[error("`{0}` is not a valid workspace name")]
    InvalidName(String),
    /// A map inside a map.
    #[error("workspace maps hold scalars only")]
    NestedMap,
    /// An infinite or NaN number, which is rejected rather than clamped.
    #[error("workspace numbers must be finite")]
    NotFinite,
    /// An empty path or an empty path segment.
    #[error("workspace paths need at least one nonempty segment")]
    EmptyPath,
    /// Two entries addressed the same path.
    #[error("two workspace entries address `{0}`")]
    DuplicatePath(String),
    /// Two entries of one map value used the same key.
    #[error("two workspace map entries use the key `{0}`")]
    DuplicateKey(String),
    /// The runtime refused the capture or restore itself: it is closed, or the
    /// call came from a phase that forbids it, or a setting was rejected.
    #[error(transparent)]
    Runtime(#[from] crate::RuntimeError),
    /// A participant could not build its state, so the capture or restore
    /// failed as a whole instead of leaving that participant out.
    ///
    /// Returned by [`Runtime::capture_workspace`](crate::Runtime::capture_workspace)
    /// and [`Runtime::restore_workspace`](crate::Runtime::restore_workspace)
    /// when [`Component::workspace_state`](crate::Component::workspace_state)
    /// fails, for example because a key the participant must record is too
    /// long for workspace text or holds a control character. Rename the key
    /// or turn the participant's persistence off where it has that option.
    ///
    /// The message names the path; the cause is the error's
    /// [`source`](std::error::Error::source), so a report that walks the
    /// chain prints it once.
    #[error("workspace participant `{path}` could not build its state")]
    Participant {
        /// The participant's address, written as [`WorkspacePath`] displays
        /// it; segments that are not valid workspace text are written as they
        /// are.
        path: String,
        /// Why its state could not be built.
        #[source]
        source: Box<WorkspaceError>,
    },
}
crate::error::leaf_conversions!(WorkspaceError => WorkspaceError::Runtime);

impl From<WorkspaceError> for crate::RuntimeError {
    /// Carries a workspace capture, decode or restore failure out of an application callback with `?`, as
    /// [`RuntimeError::Application`](crate::RuntimeError::Application) holding
    /// the whole error, downcastable through
    /// [`ApplicationError::downcast_ref`](crate::ApplicationError::downcast_ref).
    /// [`WorkspaceError::Runtime`] becomes the runtime error it holds, so a runtime
    /// failure keeps one form. This is the error policy's callback-boundary
    /// exception; see [`RuntimeError`](crate::RuntimeError).
    fn from(error: WorkspaceError) -> Self {
        match error {
            WorkspaceError::Runtime(error) => error,
            error => Self::Application(crate::ApplicationError::new(error)),
        }
    }
}
/// Why a participant refused state addressed to it.
///
/// A rejection is reported, never silently ignored, and never partially
/// applied: a participant validates before it writes anything.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RestoreRejection {
    /// A named value is missing or holds another kind of value.
    #[error("`{0}` is missing or holds another kind of value")]
    Value(String),
    /// A named value this participant does not know, which a newer build may
    /// have written.
    #[error("`{0}` is not a value this component knows")]
    UnknownValue(String),
    /// The value no longer addresses anything, such as a tab key or a column key
    /// the application has removed.
    #[error("`{0}` no longer exists in this component")]
    Unresolved(String),
    /// The value lies outside what this participant accepts.
    #[error("`{0}` is outside the valid range")]
    OutOfRange(String),
    /// A gesture owns the value right now. Restoring under a drag or a held key
    /// would fight the user for it, so the entry is reported instead.
    #[error("a gesture is in progress")]
    Busy,
    /// The component could not build its own current state, which is needed
    /// to check the entry's kind, so nothing was offered to it. A mounted
    /// participant's failure fails an explicit
    /// [`Runtime::restore_workspace`](crate::Runtime::restore_workspace) as a
    /// whole; this rejection reports it for an entry that was retained and
    /// applied when its view mounted later.
    ///
    /// The cause is the error's [`source`](std::error::Error::source), not
    /// part of its message.
    #[error("the component could not build its current state")]
    State(#[source] WorkspaceError),
    /// The component does not restore state, although something was addressed
    /// to it. A participant must override
    /// [`Component::restore_workspace_state`](crate::Component::restore_workspace_state).
    #[error("this component does not restore workspace state")]
    Unsupported,
    /// Applying an already validated entry failed in the runtime, for example
    /// with `Closed` after shutdown or `BorrowConflict` for a reentrant read.
    /// The participant leaves its previous state in place.
    ///
    /// The cause is the error's [`source`](std::error::Error::source), not
    /// part of its message.
    #[error("the runtime refused the restored state")]
    Runtime(#[source] crate::RuntimeError),
}

/// Why an entry was not offered to a participant.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum IgnoredEntry {
    /// A deferred entry matched several components in a completed mount. No
    /// participant receives it. Correct the container's path markings before
    /// restoring again; an explicit restore into such a tree returns
    /// [`WorkspaceError::DuplicatePath`] before changing state.
    AmbiguousPath,
    /// A component is mounted at the path, but it is not a participant.
    NotAParticipant,
    /// A different kind of component now occupies the path.
    KindMismatch {
        /// The kind the document carried.
        found: String,
        /// The kind mounted at that path now.
        mounted: String,
    },
}

/// What a restore did with every entry in a document.
///
/// The report is returned rather than logged, because the library does not log,
/// and discarding it discards the only record that something did not apply.
/// Entries whose view is not mounted yet are `pending`: they are retained and
/// applied when a matching path mounts, at most once each, and
/// [`Runtime::workspace_report`](crate::Runtime::workspace_report) reflects them
/// once they do.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct WorkspaceReport {
    applied: Vec<WorkspacePath>,
    pub(crate) pending: Vec<WorkspacePath>,
    ignored: Vec<(WorkspacePath, IgnoredEntry)>,
    rejected: Vec<(WorkspacePath, RestoreRejection)>,
}

/// What became of an entry whose path is mounted.
pub(crate) enum EntryOutcome {
    Applied,
    Ignored(IgnoredEntry),
    Rejected(RestoreRejection),
}
impl From<IgnoredEntry> for EntryOutcome {
    fn from(reason: IgnoredEntry) -> Self {
        Self::Ignored(reason)
    }
}
impl From<RestoreRejection> for EntryOutcome {
    fn from(reason: RestoreRejection) -> Self {
        Self::Rejected(reason)
    }
}

impl WorkspaceReport {
    pub(crate) fn note(&mut self, path: WorkspacePath, outcome: EntryOutcome) {
        match outcome {
            EntryOutcome::Applied => self.applied.push(path),
            EntryOutcome::Ignored(reason) => self.ignored.push((path, reason)),
            EntryOutcome::Rejected(reason) => self.rejected.push((path, reason)),
        }
    }
    /// Paths whose state a participant accepted.
    pub fn applied(&self) -> impl Iterator<Item = &WorkspacePath> {
        self.applied.iter()
    }
    /// Paths that are not mounted yet and may still apply.
    pub fn pending(&self) -> impl Iterator<Item = &WorkspacePath> {
        self.pending.iter()
    }
    /// Paths that will never apply to the current tree, with the reason.
    pub fn ignored(&self) -> impl Iterator<Item = (&WorkspacePath, &IgnoredEntry)> {
        self.ignored.iter().map(|(path, reason)| (path, reason))
    }
    /// Paths a participant refused, with its reason.
    pub fn rejected(&self) -> impl Iterator<Item = (&WorkspacePath, &RestoreRejection)> {
        self.rejected.iter().map(|(path, reason)| (path, reason))
    }
    /// Whether every entry applied.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.pending.is_empty() && self.ignored.is_empty() && self.rejected.is_empty()
    }
}
