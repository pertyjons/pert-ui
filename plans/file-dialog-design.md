# File dialog: design note (slice 0)

Status: approved by the maintainer on 2026-11-19, with the ten points of
section 9. This is
slice 0 of [file-dialog.md](file-dialog.md). Nothing here is implemented;
every type, method and signature is a proposal. When a slice implements a
part, its contract moves into [contracts](../docs/contracts.md) and rustdoc,
and this note stops being the reference for it.

The note fixes what slice 1 would otherwise have to guess: the public API,
the session rules, what each mode accepts, what the file browser must expose,
and how the in-window dialog is sized. An independent Codex review of the
first draft (2026-11-19, static) found four blockers and eleven major gaps;
[section 12](#12-review-record) lists them and where each is answered.

## 1. What the existing code decides

Read from the code on 2026-11-19; these facts shape the design.

- `FileBrowserController::new` requests the first root's listing during
  construction. Its request callback is called synchronously from the
  controller's methods and, by its documentation, must not call the
  controller or write signals.
- A `ListSelection`'s mode is a plain field fixed at construction and copied
  into every clone. `list_selection.rs` reads it when a gesture or a write is
  interpreted; `FileBrowserController::selected_paths` and its selection
  pruning read it through `mode()`.
- `selected_paths` reports paths in key order. Keys are `p` and a number
  given when a path is first met, compared as text, so `p10` sorts before
  `p2`; the order is unrelated to what the user sees.
- The entry list shows the current folder's listing filtered by the text
  filter. The unfiltered listing, whether the folder is loading or failed,
  and the entries in display order are private. The list's source is cached
  on the directory, the listing's allocation and the query.
- The loading, error, empty and no-match rows of the entry list are
  placeholder rows with keys. They can become the active row and be
  selected; activating one does nothing, because no entry has that key.
  Activating a directory navigates inside the browser and does not call
  `on_open`.
- Navigating to another folder clears the text filter and the entry
  selection. A listing delivered for the current folder removes selected and
  active keys the new listing no longer has; a failed listing removes them
  all. Changing the text filter does not change the selection, so a selected
  key can be hidden.
- The browser handles Backspace as "parent folder" only when the key reaches
  the browser component, that is, when focus is inside it.
- `Dialog` caps its panel at the window minus a margin. Inside, a scroll
  area with both axes measures the body with the available width and
  unbounded height, and arranges it at the larger of the viewport width and
  the body's minimum width. `FileBrowser` needs a bounded height.
- `DialogController::open` is refused with `DialogBusy` while a session is
  open, while its outcome is untaken, and after a finish until the mounted
  owner has observed the closure in an update. A finished session is not
  overwritten by a later owner removal. `Dialog` maps a modal conflict and
  lack of space to `Failed`, Escape to `Cancelled` and every other
  terminating reason to `Dismissed`.
- `Dialog::dismiss_surface` finishes its controller's session without
  checking that this mount owns the controller, and the runtime calls it for
  any removed or logically hidden component that has a surface child. A
  second mounted `Dialog` with the same controller, which stays closed and
  fails its updates, therefore ends the first one's session when it is
  removed. This is a defect in existing code, recorded in
  [TODO.md](../TODO.md); slice 1 depends on its repair (section 3, rule 7).
- `AlertDialog`'s affirmative button accepts the alert's own controller and
  runs no application code.
- Runtime shutdown removes the mounted roots before it marks the runtime
  closed. After that, signal reads return `RuntimeError::Closed`.

## 2. Public API

### 2.1 Controller

```rust
// Proposal. UI thread only; clones share the session.
pub struct FileDialogController { /* private */ }

impl FileDialogController {
    /// `roots` and `request` as for `FileBrowserController::new`.
    /// Requests no listing.
    pub fn new(
        ui: &impl StateOwner,
        roots: impl IntoIterator<Item = impl Into<PathBuf>>,
        request: impl FnMut(DirectoryRequest) + 'static,
    ) -> Result<Self, FileDialogError>;

    /// Starts a session with `request`'s configuration.
    pub fn open(&self, request: FileDialogRequest) -> Result<(), FileDialogError>;

    /// Hands a listing to the dialog's browser.
    pub fn deliver(&self, response: DirectoryResponse) -> Result<ListingDelivery, RuntimeError>;

    pub fn status(&self) -> ReadSignal<FileDialogStatus>;
    pub fn take_outcome(&self) -> Result<Option<FileDialogOutcome>, RuntimeError>;

    /// What the confirm button does; returns whether the session ended.
    pub fn accept(&self) -> Result<bool, RuntimeError>;
    /// Ends an open session as `Cancelled`; returns whether it was open.
    pub fn cancel(&self) -> Result<bool, RuntimeError>;

    /// The folder the dialog shows; the first root before the first session.
    pub fn current(&self) -> ReadSignal<PathBuf>;
}
```

- `new` allocates everything a session needs, since `open` has no state
  owner to allocate from: an idle browser controller (section 5), its entry
  selection, a private `DialogController`, and the signals the mounted
  dialog binds: title, captions, the filter list and the selected filter,
  the name text, the status message and whether the replace question is
  showing. `open` only writes them.
- The dialog does not hand out its browser controller. It installs the
  browser's single `on_open` callback and its entry predicate, and an
  application writing either would break the session. That callback holds
  the dialog controller weakly, so the browser it owns does not keep it
  alive. The dialog uses only the browser's public API, so an application
  can build the same thing by hand (section 5).
- Construction errors are the dialog's own (`FileDialogError::NoRoots`,
  `DuplicateRoot`, `Runtime`), so the browser is not part of the dialog's
  construction contract.
- `FileDialogStatus` is `Idle`, `Open` or `Finished`, a `Copy` value derived
  from the private dialog controller's status. The outcome is read with
  `take_outcome`.
- `accept` and `cancel` exist for the dialog's own buttons, for shortcuts an
  application adds and for tests. `accept` applies section 4 and never
  bypasses it. It returns `false` when the session is not open, when confirm
  is unavailable, when it refused, navigated or asked the replace question.

### 2.2 Request

```rust
// Proposal. Plain data; `Send`.
pub struct FileDialogRequest { /* private, validated */ }

impl FileDialogRequest {
    pub fn new(mode: FileDialogMode) -> Self;
    pub fn title(self, title: impl Into<String>) -> Self;
    pub fn accept_label(self, label: impl Into<String>) -> Self;
    pub fn context(self, key: impl Into<String>) -> Result<Self, FileDialogError>;
    pub fn filters(
        self,
        filters: impl IntoIterator<Item = FileFilter>,
    ) -> Result<Self, FileDialogError>;
    pub fn start_folder(self, folder: impl Into<PathBuf>) -> Self;
    pub fn suggested_name(self, name: impl Into<String>) -> Result<Self, FileDialogError>;
    pub fn append_extension(self, append: bool) -> Self;
}

#[non_exhaustive]
pub enum FileDialogMode { OpenFile, OpenFiles, ChooseFolder, SaveFile }
```

- Builders replace earlier values. Everything is fixed for the session the
  request opens.
- **Texts are fixed strings, not `TextSource`s.** This is a deliberate
  exception to the caption convention: the request is plain data that the
  operating-system dialog service will also take, and a binding cannot
  travel there. A text the application gives is used as given for the
  session. A text it does not give comes from the installed string table and
  follows a later table change, also during the session.
- `accept_label` wins over every default caption, including `ChooseFolder`'s
  caption that names the folder (section 4.5).
- `context` is the memory key (slice 2); in slice 1 it is validated and has
  no effect. A context key and a filter identity are 1 to 64 Unicode scalar
  values, with no control character and not only whitespace.
- `filters` rejects two filters with the same identity. An empty list means
  no type filter and no filter selector. The first filter is selected when
  the session starts, until slice 2 remembers the choice.
- `start_folder` is where the session starts. Precedence: the request's
  folder, then the context's remembered folder (slice 2), then the first
  root.
- `suggested_name` is the initial text of the name field in `SaveFile`,
  validated by the name rule of section 4.4; other modes ignore it. It is
  Unicode text, as everything typed into the name field is.
- `append_extension` is on by default (section 4.4).

### 2.3 Filter

```rust
// Proposal.
pub struct FileFilter { /* private, validated */ }

impl FileFilter {
    /// `id` is the filter's identity for memory and for the outcome.
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        extensions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, FileDialogError>;
    /// A filter every file passes.
    pub fn all(id: impl Into<String>, label: impl Into<String>) -> Result<Self, FileDialogError>;
}
```

- An extension is given without its leading dot. It is not empty and
  contains no `/`, `\`, `*`, whitespace or control character, and does not
  start or end with a dot; `new` needs at least one. `tar.gz` is valid.
- A file passes when its name, lowercased with `str::to_lowercase`, ends
  with a dot and a lowercased extension, and has at least one character
  before that dot. A name that is not valid Unicode is compared through its
  lossy text, which keeps a valid suffix intact.
- The filter restricts files only. Entries that open as directories always
  show, so the user can navigate.

### 2.4 Outcome

```rust
// Proposal.
#[non_exhaustive]
pub enum FileDialogOutcome {
    Accepted(FileDialogSelection),
    Cancelled,
    Dismissed(SurfaceDismissal),
    Failed(FileDialogFailure),
}

pub struct FileDialogSelection { /* private */ }
impl FileDialogSelection {
    pub fn paths(&self) -> &[PathBuf];        // never empty
    pub fn into_paths(self) -> Vec<PathBuf>;
    pub fn filter(&self) -> Option<&str>;     // the selected filter's identity
}

#[non_exhaustive]
pub enum FileDialogFailure {
    /// The surface could not be shown: a modal conflict, or no space for it.
    Surface(SurfaceDismissal),
    /// The session was reserved but could not be started (section 3, rule 1).
    Start(RuntimeError),
    // Slice 3a adds the own window's refusals, for example an unsupported host.
}
```

- The selection reports the filter selected at acceptance, so a save dialog
  offering several formats tells the application which one the user chose.
- The four classes follow `Dialog`'s mapping: `Cancelled` for the cancel
  button, Escape and `cancel()`; `Failed(Surface(..))` for a modal conflict
  and for lack of space, which `Dialog` rechecks while a surface is shown, so
  it can also end a session that was visible; `Dismissed` for every other
  end without a response.
- A listing that fails is shown in the dialog. It is not an outcome.

### 2.5 Presentation

```rust
// Proposal.
pub struct FileDialog { /* private */ }

impl FileDialog {
    /// A dialog in the owner's presentation root, modal to its window.
    pub fn in_window(controller: &FileDialogController, anchor: Element) -> Self;
    /// A dialog confined to the owner's region, modal to that view.
    pub fn in_view(controller: &FileDialogController, anchor: Element) -> Self;
    pub fn size(self, size: Size) -> Result<Self, FileDialogError>;
    pub fn row_height(self, height: f32) -> Result<Self, FileDialogError>;
}
```

- The modal scope is chosen by the constructor, not by a builder, so slice
  3b's `FileDialog::new` (own window, application-modal, decision 8) cannot
  be combined with another scope. `new` uses the same controller, request
  and outcome; `FileDialogFailure` is the only type that grows.
- `anchor` is ordinary content, typically the view the dialog belongs to,
  exactly as for `Dialog::new`. The mounted `FileDialog` is the session's
  owner.
- A mounted `FileDialog` keeps its controller and its row height for life,
  as `FileBrowser` does: a new description under the same key cannot replace
  either, and an application that wants another controller gives the element
  another key. A new description's size and modal scope apply from the next
  session, including one that is open but not yet presented.
- `size` defaults to 720 × 480 logical pixels and rejects a size below
  480 × 320 with `FileDialogError::TooSmall`. `row_height` defaults to 24
  logical pixels; geometry refusals arrive as `FileDialogError::Geometry`.
- Inspection: the owner reports `SemanticRole::Dialog` named by the title.
  The confirm button, the cancel button, the name field and the filter
  selector are exposed parts of the dialog's content element, named
  `accept`, `cancel`, `name` and `filter`; a test finds the content under
  the owner's `dialog` segment and then the part, as for `AlertDialog`.

### 2.6 Errors

`FileDialogError` is a `thiserror` enum, `#[non_exhaustive]`: `Busy`,
`NoRoots`, `DuplicateRoot(PathBuf)`, `InvalidContext`, `InvalidFilter`,
`DuplicateFilter`, `InvalidName`, `TooSmall`, `Geometry(GeometryError)` and
`Runtime(RuntimeError)`. Request and description validation fails when the
value is built; `open` returns only `Busy` and `Runtime`.

## 3. Session rules

1. **Opening has one commit point.** `open` first reserves the session by
   opening the private dialog controller. That call is the busy check and the
   phase check, and when it refuses, nothing has changed. Only then does
   `open` write the session's configuration and navigate the browser to the
   starting folder, which hands the host its listing request. Those writes
   are subject to the same phase rule the reservation already passed. If one
   of them fails all the same (request generations exhausted, a reentrant
   borrow), the session ends as `Failed(Start(error))`, the error is also
   returned, and nothing is rolled back. The request callback runs inside
   `open` and, as the browser already requires, must not call the controller.
2. **One outcome.** A session ends exactly once and the first terminal
   transition wins: an accept followed by removal of the owner in the same
   input stays `Accepted`.
3. **The outcome and its payload are written and taken together.** Accepting
   stores the selection and then finishes the session; if finishing is
   refused, the stored selection is discarded, the error is returned and the
   session stays open. `take_outcome` releases the selection only after the
   private controller's outcome has been taken, so a refused take leaves both
   in place.
4. **Retention.** The outcome belongs to the controller, not to a mounted
   component, and stays until `take_outcome`. Reading it needs no callback
   and no notification, so removing the dialog cannot lose it.
5. **Busy.** `open` returns `FileDialogError::Busy` during a session, before
   its outcome is taken, and after a finish until the mounted owner has
   observed the closure in an update. With an owner that is logically
   hidden, and so not updated, that can last until it is shown or removed.
   Without a mounted owner there is nothing to wait for.
6. **No owner.** A session opened while no `FileDialog` uses the controller
   is reserved and its listing is requested; it shows nothing until an owner
   mounts or `cancel` ends it.
7. **Owners.** Removing the owner of an open session ends it as
   `Dismissed(OwnerRemoved)`, also before it reached layout. A second mounted
   owner stays closed and fails its updates with `DialogBusy` until the first
   unmounts, and removing or hiding that second owner does not touch the
   first one's session. That last clause is false today (section 1); slice 1
   adds the ownership check to `Dialog::dismiss_surface` with a regression
   test before it builds on `Dialog`.
8. **Visibility.** Logically hiding the owner or an ancestor of a presented
   session ends it as `Dismissed`. A natively hidden window (minimized,
   occluded, zero-sized) suspends the session and shows it again later.
   Native focus loss leaves it open.
9. **Admission.** A modal conflict or lack of space ends the session as
   `Failed(Surface(reason))`; the flush that discovers a conflict may return
   its error as well, as it does for `Dialog`.
10. **Shutdown.** A mounted owner is removed during shutdown, so its open
    session is dismissed, but once the runtime is closed `take_outcome` and
    reads of `status()` return `RuntimeError::Closed`. No outcome is readable
    after shutdown. An application that must act on an accept takes the
    outcome before it shuts down.
11. **Late listings.** `deliver` applies a response only while it answers
    the latest request of this controller for its directory and the browser
    still wants that directory; otherwise it is `Stale`. A response that
    arrives after its session ended, or during a later session, is ordinary
    browser data under that rule. It never ends, accepts or moves a session.
    Anything the dialog starts that must not outlive its session (the
    starting-folder search of slice 2, the new-folder continuation of slice
    4) carries the session's number and is ignored when it does not match.
12. **Listings between sessions.** The browser keeps the listings it has
    received. Every session navigates to its starting folder, which requests
    it again; a kept listing, loaded or failed, is shown until the fresh one
    arrives.

## 4. What each mode accepts

### 4.1 Terms

- *C* is the current folder. The *listing* is C's unfiltered listing:
  loading, failed or loaded.
- The *shown entries* are the loaded listing's entries that pass the type
  filter and the text filter, in display order. Placeholder rows are not
  entries.
- The *active entry* is the shown entry whose key is the entry list's active
  row, if there is one. The *selected entries* are the shown entries whose
  keys are in the selected set, in display order. A key that is hidden by a
  filter, or that belongs to a placeholder row, is ignored by both.
- An entry is a *folder* when it opens as a directory (a directory or a link
  to one), a *file* when it is a regular file or a link to one and carries
  no error, and otherwise *unusable* (a broken link, a link to something
  else, `EntryKind::Other`, an entry with an error).
- *Refuse* means: the dialog's status line says why, the session continues,
  and no outcome is written. *Unavailable* means: the confirm button is
  disabled and `accept()` does nothing.

Two events ask for acceptance. *Confirm* is the confirm button, `accept()`
or Enter in the name field. *Activation* is Enter or a double click on an
entry that does not open as a directory, reported by the browser with that
entry; activating a folder navigates inside the browser and never reaches
the dialog.

### 4.2 Confirm

Evaluated in this order; the first rule that applies decides.

1. The session is not open: nothing happens.
2. The replace question is showing: `Accepted` with its candidate (4.4).
3. The listing is loading or failed: unavailable, in every mode.
4. By mode:

| Mode | Looks at | Result |
|---|---|---|
| `OpenFile` | the active entry | None: unavailable. A file: `Accepted` with its path. A folder: navigate into it. Unusable: refuse. |
| `OpenFiles` | the selected entries | None: unavailable. All files: `Accepted` with their paths in display order. Exactly one, a folder: navigate into it. Anything else: refuse. |
| `ChooseFolder` | the active entry | A folder: `Accepted` with its path. None: `Accepted` with C. |
| `SaveFile` | the name field | Section 4.4. The active entry plays no part. |

In `OpenFiles` the active entry alone is not a selection: Control-arrow can
move it onto a row without selecting it, and confirm then acts on the
selected entries only.

### 4.3 Activation of an entry E

| Mode | Result |
|---|---|
| `OpenFile` | E is a file: `Accepted` with E's path. Unusable: refuse. |
| `OpenFiles` | E is a file: `Accepted` with E alone, whatever else is selected. Unusable: refuse. |
| `ChooseFolder` | Cannot occur; the list shows folders only (4.5). |
| `SaveFile` | E is a file: E becomes the name field's origin (4.4) and confirm runs. Unusable: refuse. |

### 4.4 `SaveFile`

The entry list shows what the type filter passes, for orientation. *N* is
the name field's text.

**Origin.** Making a file the active entry copies its name, as displayed,
into the name field and records that entry as the field's *origin*. The
origin is dropped as soon as the user edits the field or the folder changes.
While the origin stands, the candidate is that entry's own path, untouched,
so a listed file whose name is not valid Unicode, or one of two names that
render alike, is reported exactly.

**The name rule.** A typed N is a valid name when it is not empty,
`Path::new(N).components()` yields exactly one `Component::Normal`, and it
contains no NUL, no `/`, and on Windows no `\` or `:`. On Unix `\` is an
ordinary character. This refuses `..`, `.`, `a/b`, absolute paths and
Windows' `C:foo`. Device names, trailing dots and other names a filesystem
may reject are left to the application, which learns of them when it writes.

**Confirm in `SaveFile`**, after rules 1 to 3 of section 4.2:

1. N is empty: unavailable.
2. An origin stands: the candidate is the origin's path; go to step 6 with
   that entry.
3. N is not a valid name: refuse.
4. N is exactly the name of one folder in the listing: navigate into it and
   clear N.
5. Resolve the name. With `append_extension` on, a selected filter that has
   extensions, and `Path::new(N).extension()` being `None`, the name is N, a
   dot and the filter's first extension; otherwise it is N. Then look the
   name up among the unfiltered listing's entries by exact `OsStr` equality
   of their names:
   - no entry: `Accepted` with C joined with the name;
   - more than one entry (a host may list two paths with one name): refuse
     as ambiguous;
   - one entry: step 6 with that entry.
6. With the entry: a folder, navigate into it; unusable, refuse; a file, ask
   the replace question with the entry's own path as candidate.

Extension examples with the selected filter `txt`: `report` becomes
`report.txt`; `.env` becomes `.env.txt`, because Rust reports no extension
for it; `report.` stays as typed, because its extension is the empty string;
`a.tar.gz` and `photo.png` stay as typed. A name whose extension the filter
does not list is allowed.

**The replace question** is asked inside the dialog, not in a nested alert:
the footer shows the question with the candidate's name, and the buttons
become Replace and Back. The candidate is fixed when the question appears
and is not recomputed. Replace is confirm (4.2, rule 2) and ends the session
as `Accepted` in the same event as the click; Back returns to editing. While
the question shows, the browser and the name field do not take input. A
navigation or a listing delivered meanwhile cannot change the candidate.
Escape cancels the session, as everywhere.

A nested `AlertDialog` was rejected: its affirmative button accepts only the
alert's own controller, so the file session could be committed only by a
later observation that removal of the owner would cancel.

The listing can be stale either way. A file may have appeared without the
dialog knowing, or vanished after the user confirmed replacing it. The
outcome says what the user chose, not what the filesystem holds.

### 4.5 `ChooseFolder`

The entry list shows folders only, so the active entry, when there is one,
is a folder. The confirm button's default caption names the folder it will
accept, from a string-table message with a placeholder for the name: the
active folder, or C. A request's `accept_label` replaces that caption and is
shown as given.

### 4.6 What happens to the dialog's own state

| Event | Text filter and selection | Name field | Status line | Replace question |
|---|---|---|---|---|
| Navigation to another folder, by any route | Cleared (browser) | Kept; origin dropped | Cleared | Cannot occur while it shows |
| Navigation to the same folder, refresh | Kept | Kept | Kept | Kept |
| Listing delivered for C | Keys the listing lacks leave the selection (browser) | Kept; origin dropped if its entry is gone | Kept | Kept, candidate unchanged |
| Text filter or type filter changed | Selection kept; hidden keys ignored (4.1) | Kept | Cleared | Cannot occur while it shows |
| Selection changed by the user | — | `SaveFile`: an active file sets name and origin | Cleared | Cannot occur while it shows |
| Edit of the name field | Kept | Origin dropped | Cleared | Cannot occur while it shows |

Routes of navigation are the folder tree, the breadcrumb, activating a
folder, confirm on a folder, and Backspace while focus is inside the
browser. Backspace elsewhere in the dialog does not navigate.

### 4.7 Path identity

An accepted path of a listed entry is the `PathBuf` the listing delivered,
unchanged. Paths are not normalized, resolved or rebuilt from display text.
Only a new save target, which no entry names, is built by joining C and the
typed name.

## 5. Additions to the file browser and the list selection

The dialog is composed from public API only. These additions are general;
each names what it makes possible beyond the dialog.

| Addition | Purpose | Beyond the dialog |
|---|---|---|
| `FileBrowserController::new_idle(ui, selection, roots, request)` | As `new`, without requesting the first root. The first `navigate` or `refresh` starts it. | A browser built before it is shown. `new` stays the way to start listing at once. |
| `set_entry_predicate(impl Fn(&DirectoryEntry) -> bool + 'static)` and `clear_entry_predicate()` | Hides entries of the entry list that fail the predicate; the folder tree is unaffected. | A browser that shows only the files its application can open. The text filter matches names only. |
| `listing() -> ReadSignal<CurrentListing>` | The current folder's state: `Loading`, `Loaded(entries)` in display order and unfiltered, or `Failed(ListingError)`. | Status bars, entry counts, enabling actions when a folder is ready. |
| `shown_entries() -> ReadSignal<ShownEntries>` | The entries the list shows, after predicate and text filter, in display order; empty while loading or failed. | Reading a selection in the order the user sees it. `selected_paths` keeps its order and its documentation says what that order is. |
| `ListSelection::set_mode(SelectionMode) -> Result<(), RuntimeError>` | Changes the mode for every clone. | A list with a "select several" toggle. |

**Idle controller.** Until its first `navigate` or `refresh`, an idle
controller has issued no request and `listing()` reports `Loading` for the
first root. A mounted browser asks for a folder only when its tree shows that
folder expanded; a closed dialog's tree is hidden and the first root is not
expanded, so mounting an idle browser requests nothing (assumed, section 11).

**Predicate.** It is stored by the controller, as its other callbacks are;
installing or clearing one is a signal-phase write that advances a revision
the entry derivation reads, so replacing `txt` by `png` in the same folder
and query rebuilds the rows. The predicate must be pure: its answer may
depend on the entry alone, and a captured value that changes does not
refresh the list until the predicate is installed again. It is evaluated
outside the controller's internal borrows and must not call the controller.
The rows the list shows and `shown_entries` come from one evaluation.

**Signal payloads.** `CurrentListing::Loaded` and `ShownEntries` hold shared
slices and compare by allocation, as the controller's listings already do,
so a delivery for another folder neither copies nor re-compares the current
folder's entries, and the current list source and its row revision are kept.

**`ListSelection::set_mode`.** The mode moves into state shared by the
clones, and `mode()` stops being `const`.

- The same mode: nothing happens.
- `Multiple` to `Single`: the selected set becomes the active item alone, or
  empty without one, and the range anchor becomes the active item. If that
  changes the set, it is an ordinary selection write with
  `ChangeOrigin::Application`, reported by every collection sharing the
  selection at its next update.
- `Single` to `Multiple`: the set is unchanged; the range anchor is the
  active item.
- A mode change that alters no key is not a selection change and is not
  reported; the application that called it knows.
- The phase check comes first: refused during update, layout or paint with
  every field intact.
- Gestures read the mode when they are interpreted. A press that a
  collection has deferred to release, or an armed reorder, is interpreted
  under the mode current at that moment. The dialog calls `set_mode` only in
  `open`, before the session is presented, so it never meets one; the general
  rule is written down and tested in slice 1 (section 11).
- `FileBrowserController::selected_paths` and its pruning read the shared
  mode at each call.

Alternatives considered for the selection mode, since the request decides
the mode per session and the browser controller keeps one selection:

- A browser controller per session. Rejected: `FileBrowser` keeps its
  controller for life, so the browser would be remounted under a new key each
  session. The tree's expansion and the received listings belong to the
  controller and would be lost; the split position belongs to the mounted
  pane and would be lost with it.
- Two browser controllers, one per mode. Rejected: two listing caches and two
  trees for one dialog.
- Fixing single or multiple selection on `FileDialogController::new`.
  Rejected: it contradicts decision 6, where the request carries the mode.

A hand-built picker (a `Dialog` holding a `FileBrowser`, a name field, a
`Select::bound` over its filters and buttons whose handlers finish its
`DialogController`) uses the same additions. Slice 1's change rationale
names that composition as the advanced path `FileDialog` makes ordinary, and
one facade-only test builds it and consumes its outcome after the widget is
gone.

## 6. Layout and size

```
bar        breadcrumb and text filter (the browser's own)
panes      folder tree | entry list
footer     name field (SaveFile), filter selector; or the replace question
actions    status line ......................... cancel, confirm
```

- Places are added by slice 2 as the dialog's own list beside the browser.
- The filter selector is a `Select::bound` over the session's filter list,
  which the controller holds in a signal, since the list changes per session.
- The content is a component of the dialog's own with hard limits: its
  minimum and maximum size both equal the configured size. A preferred size
  would not do, because the dialog's scroll area may arrange its body
  narrower than preferred. The content arranges bar, footer and actions at
  their natural heights and gives the browser the remaining height, which is
  the bounded height it needs. The configured size is the content's;
  `Dialog` adds its body padding and margin around it.
- When the window, or for `in_view` the owner's region, is smaller than the
  content plus that padding and margin, the dialog's scroll area scrolls the
  content; it is never squeezed below its size. Slice 1 tests this case by
  keyboard and asserts the browser's allocation, the scroll extent and that
  Tab to the confirm button brings it into view.
- The in-window dialog is not resizable by the user; `Dialog` has no resize
  affordance, and adding one is not part of this plan.
- The texts the dialog adds (mode titles, captions, the name-field label,
  refusal messages, the replace question, with named placeholders for a
  folder or file name) are new `StringRole`s present in every string table,
  the gallery's second language included.

## 7. Workspace

The in-window dialog's content is mounted while the dialog is closed, and
workspace capture includes mounted views whether or not they are visible. The
browser's addressable parts therefore take part under the owner's path and
the `dialog` segment in every state of the dialog: the split between tree and
list, and what the browser's region layout and scrolling parts already
record. The dialog adds no workspace state of its own, and session data (the
current folder, the selection, the name field, the selected filter, the
status line) is never captured; from slice 2 the durable part of it belongs
to `FileDialogMemory`. Slice 1 tests capture before the first session, restore
while closed, and that the split position is in effect when the dialog then
opens.

## 8. Tests for slice 1

A module of the `surfaces` area binary in `crates/pert-ui/tests`, using the
public facade. One test per numbered rule of section 3, per rule and row of
sections 4.2 to 4.6, and in addition:

- the `Dialog` repair of rule 7: removing, and hiding, the losing owner;
- `open` refused as busy in each of its three states changes nothing and
  requests nothing; `open` whose navigation fails ends as `Failed(Start)`;
- accept and `take_outcome` with a refused write keep the payload and the
  status together;
- request, filter and description validation, each rejection;
- filter matching: case, `tar.gz`, a name that is only an extension, and on
  Unix a name that is not valid Unicode;
- the extension examples of section 4.4 and the name rule per platform;
- a save over a listed file whose name is not valid Unicode returns the
  listed path (Unix);
- a placeholder row made active or selected, then confirm;
- `OpenFiles`: display order after selecting in another order; a selected
  entry hidden by the text filter; Control-arrow onto an unusable row with
  files selected;
- a listing delivered after the session ended, and during the next one;
- redescription during a session; a description with another controller
  under the same key keeps the mounted one;
- the small-window case of section 6, for `in_window` and `in_view`;
- in the `collections` binary: `ListSelection::set_mode` in both directions
  with clones, a mounted `VirtualList`, `Tree` and `Table`, the reported
  origin, a deferred press, and browser delivery and pruning after a switch;
  the idle controller; predicate replacement in one folder; a delivery for
  another folder keeping the current source and row revision;
- the hand-built composition of section 5;
- workspace capture and restore (section 7).

## 9. Where this note narrows or corrects the plan

For the maintainer to accept or reject with the note. Items 1 and 5 reduce
what the plan promised and need an explicit answer.

1. **No standalone content element in slice 1.** The plan offered the
   picker's content as an ordinary panel. A session without a modal surface
   needs an ownership rule of its own. The browser additions make a
   hand-built panel possible; a ready-made one can follow if it is wanted.
2. **Several files are reported in display order.** The plan's first text
   said the browser's key order, which compares numbered keys as text.
3. **The name field exists only in `SaveFile` and takes a name, not a
   path.** Typing a folder's name navigates into it; typing an absolute or
   relative path is refused.
4. **`ChooseFolder` lists folders only.**
5. **The in-window dialog has a fixed size the application sets.** The
   plan's Memory section keeps a remembered size for the in-window
   presentation too. Under this note only the own window's size is
   remembered, from slice 3b; decision 2 (the size lives in
   `FileDialogMemory`) still holds for it. If the maintainer wants the
   in-window size remembered, it needs a resize affordance on `Dialog`
   first, and an explicit `FileDialog::size` would then take precedence over
   the remembered one.
6. **The outcome carries the selected filter's identity.**
7. **`ListSelection::set_mode`** changes a shared type the plan did not name.
8. **The replace question is asked inside the dialog**, not in an
   `AlertDialog` as the plan said.
9. **The modal scope is chosen by constructor** (`in_window`, `in_view`),
   where the plan had a `view_modal` builder.
10. **A repair of `Dialog`** (section 3, rule 7) joins slice 1.

## 10. Rationale for the new API

`FileDialog` offers a new way to do something already possible: an
application can compose `Dialog` and `FileBrowser` itself. It makes that
composition the advanced path and the ordinary case one call, with the
acceptance rules, the save name handling and the retained outcome written
once. It retires nothing.

## 10a. As implemented in slice 1 (0.3.123)

The contract now lives in `FileDialogController`'s and `FileDialog`'s rustdoc
and in [contracts](../docs/contracts.md#file-dialog-sessions). Where the
implementation differs from the sections above, it is the reference:

- `FileDialog::in_window` and `in_view` take a state owner first
  (`in_window(ui, &controller, anchor)`): the type selector's open state
  needs one, and a leading owner is the constructor convention.
- A description with another controller under the same key is adopted, as
  `Dialog` does: the mounted controller's open session is dismissed with
  `OwnerRemoved` and the new controller's content is mounted. Section 2.5
  said the controller was kept for life; composing over `Dialog` through the
  public API cannot refuse the handoff, and adopting it keeps the content and
  the session's controller together. The row height stays fixed at mount.
- The replace question is shown in place of the browser, the name field and
  the selector, not in the footer beside them. Hiding them is what keeps
  them from taking input while the question shows.
- The content's parts other than the browser are internal structure, reached
  as exposed parts: `accept`, `cancel`, `name`, `filter`, `refusal`,
  `question`.
- `FileFilter::matches` and the request's getters are public, for the
  operating-system service and hand-built pickers.
- The loaded entries are an `EntryList`; `ShownEntries` did not become a type.
- The reaction to the user's changes (clearing a refusal, copying an active
  file's name, applying a newly selected type) runs through the content's
  after-settling notification. Nothing a session must not lose depends on it.

Found while implementing:

- A dialog's documented `dialog` segment reaches the workspace path of the
  browser's split position. The maintainer decided on 2026-11-19 that the
  segment is a stable part of such paths (plan decision 11).
- Reacting to an ended session needed a component the application wrote
  itself. The maintainer amended decision 5 on 2026-11-19:
  `FileDialog::on_outcome` hands the retained outcome over after settling.

Tested in slice 1: sections 3 (rules 1 to 9 and 11, except a failed start
and shutdown), 4.2 to 4.5, the extension examples, the Unix name cases, the
small-window case for both scopes, the hand-built composition and workspace
capture. Not tested: a start that fails after the reservation
(`FileDialogFailure::Start` needs exhausted request generations, which the
public API cannot produce), a refused write during accept or take, the
Windows name rule, a session opened under an already hidden ancestor, and
`set_mode` with `Tree` and `Table` (the mode is read only by `ListSelection`
itself, and `VirtualList` is tested).

Codex reviewed the implementation on 2026-11-19 (read-only, static) and
found five major defects and eight minor ones; all but one are repaired, most
with a regression test:

- a suggested or copied name with a control character, which the name field
  cannot show, could be accepted: such names are refused or not copied, and
  activating a file in a save dialog now asks about that entry directly;
- a copied name kept its tie to the listed file after an edit that was typed
  back: an observed edit, or a folder change, ends the tie;
- a copied name was judged by the entry as it was when copied: it is judged
  by the listing's present entry for that path;
- `Dialog` kept the replaced session's modality for an adopted controller
  whose session was already open (existing code, reached through the
  handoff): repaired in `Dialog::reconcile`;
- an extension with `:` could build a Windows stream name: `:` is refused in
  extensions and the completed name is validated;
- `ChooseFolder` reported a file type; `set_mode` skipped the phase check
  for an equal mode; a long confirm caption could take the whole action row;
  the availability of confirm searched the listing; a private string-table
  helper duplicated `UiSettings::strings_binding`.

Left as it is: a listing delivered for the shown folder that removes the
active or a selected entry clears a refusal, although section 4.6 says the
status line is kept. The content cannot tell that change from the user's.

Tests added after the review also pin two things section 11 assumed: a
session opened under a hidden owner stays open and unpresented until the
owner is shown, and the type selector operated by keyboard filters the list
and is reported. At review time a structural element's label did not name
a `Select`'s control, so the selector kept the address segment `type`.
Structural composites now pass their labels to the control as well.

Still without a test after the review: a start that fails after the
reservation, the Windows name rule, a listing that changes while the replace
question shows, restoring a moved split position while the dialog is closed,
and `set_mode` with `Tree`, `Table` and a deferred press. The fixes made
after the review have not been reviewed again. The regression tests added after the review were not each run
against the unrepaired code first; the `Dialog` ownership test was.

Codex reviewed the committed slice again on 2026-11-20 (read-only; it ran
the prebuilt test binaries) and found one blocker and eight smaller points,
repaired in 0.3.124:

- the dialog judged a suggested or copied name by `char::is_control`, the
  name field by `TextField::check`, so a name with a Unicode line separator
  was accepted without being shown: both now use the field's check;
- a copied name's tie to its file survived the file leaving the listing: an
  applied listing without the file ends it (unit test in `file_dialog.rs`,
  since the dialog offers no refresh);
- `on_outcome` could report a session another dialog owned, lost the order
  of endings and waited while its dialog was hidden: `DialogController`
  records the owner an ending had and requests the owner's notifier at the
  ending; the one-taker rule is documented;
- confirm availability walked the listing in the open modes: it looks keys up
  in a set rebuilt only when the shown entries change;
- three tests could pass with the regression their names exclude, and the
  workspace test did not pin the `dialog` segment: repaired.

The ordering and hidden-dialog tests were run against the code without the
request at the ending and failed there. Not done: restoring a moved split
while the dialog is closed is still untested, and these repairs have had no
further independent review. A second dialog mounted on a controller another
owns fails every flush with `DialogBusy` (existing `Dialog` rule), so no
callback is delivered until it is removed; the outcome stays takeable.

## 10b. As implemented in slice 2 (0.3.125)

The contract is in `FileDialogMemory`'s and `FileDialogController`'s rustdoc
and in [contracts](../docs/contracts.md#file-dialog-sessions). Decided while
implementing and accepted by the maintainer on 2026-11-20:

- **An explicit `start_folder` takes precedence over the remembered folder**
  and is not searched for. It keeps slice 1's meaning of the builder; an
  application that wants a default only until something is remembered sets it
  when `FileDialogMemory::last_folder` is `None`, as the gallery does.
- **The remembered folder is the folder the dialog showed at accept**, in
  every mode, also when `ChooseFolder` accepts an active subfolder.
- **`with_memory` is a builder on the controller**, applying to every clone
  from the next `open`; the memory itself is a shared handle
  (`Rc`, UI thread), and equality compares contents.
- **The document is line-based text** like the workspace's, reusing its
  scanner: `default`, `context "key"` and `recent "path"` lines with
  `folder=` and `filter=` fields. Capacities: 64 contexts, 12 recent folders,
  4096 bytes per path, 1 MiB per document. A path with a control character
  is treated like a non-Unicode one: not stored.
- **A folder that was not remembered is reported on the selection**
  (`FileDialogSelection::folder_remembered`), which is also `false` without
  a memory.
- **The recent folders shown are the session's snapshot**; another dialog's
  accept shows in the next session. Places are a signal on the controller
  (`places()`), validated as `FilePlace`.
- **No size in the memory** in this slice, per section 9 item 5; "cancel
  after resize" has therefore no test.
- **The gallery shows the encoded document** under the result instead of
  writing a file: it has no settings storage, and its workspace is likewise
  only stored by the check mode and the tools page.

Codex reviewed the slice on 2026-11-20 (read-only; it ran the prebuilt test
binaries) and found one blocker and ten other points; repaired before the
commit, with regression tests:

- the search read the shown folder's listing after any applied response, so
  another folder's listing, or a kept listing, could end or advance it: each
  step now waits for the answer to the one request it made, by generation,
  which also keeps a request the user made for the same folder out of it;
- a memory given to the controller during a session received that session's
  write: the session keeps the memory it started with;
- places and recent folders were keyed by position, so a reorder put another
  folder under a held press: each keeps a number while it is listed, and an
  identical place given twice is shown once;
- the first root ended the ancestor walk early when it was an ancestor: the
  walk goes on above it and does not request it a second time;
- the rustdoc advertised the list's scroll position as workspace state,
  which a structural scroll area does not record: the claim is removed and
  the headings are internal structure;
- recent folders were compared as text: they are compared as paths;
- the decoder accepted tokens that run together and a stray `\r`: both are
  malformed now;
- stale descriptions, and tests that claimed more than they asserted.

The review's point 8, the three scope decisions in the list above (explicit
start over memory, no size yet, the gallery showing the document rather than
storing it), was confirmed by the maintainer on 2026-11-20 as plan
decision 12.

Tested: the per-context round through two sessions, no write on cancel, the
remembered type and its fallback, precedence of an explicit start, the
ancestor search to the first root, a refusal of another kind, a search
overtaken by a place and by a reopened dialog, two dialogs sharing a memory
(disjoint contexts and one context), a non-Unicode folder, places and recent
folders in the content, document round trip, tolerated layout and every
rejection, capacity and eviction (unit tests in `memory.rs`), and a search
overtaken by opening the parent in the browser. Not tested: a workspace
capture with places shown, Tab traversal through the list (focus and Enter
on an item scrolled out of view are), Windows path prefixes in the ancestor
walk, and anything native. The repairs after the review have had no further
independent review.

## 10c. As implemented in slice 4 (0.3.126)

The contract is in `FileDialogController`'s rustdoc and in
[contracts](../docs/contracts.md#file-dialog-sessions). Decided while
implementing:

- **The capability is a handler** (`on_file_operation`) that returns
  `Result`: an error is the handoff failure the plan names, shown at once.
  The plan's "ticket the host answers" is `FileOperationRequest` over the
  general `RequestTracker`, with one outstanding request per controller.
- **`FileOperation` is a non-exhaustive enum** with `CreateFolder` only, so
  a later operation needs no new request type. The answer carries no path:
  the created folder is the parent joined with the name.
- **The name is typed in the footer row**, in place of the save name and the
  type selector, with the browser still shown; confirm reads Create and
  cancel reads Back, as for the replace question.
- **New folder is offered in every mode**, also when opening files.
- **Opening another folder ends the creation**, as Back does: the plan's
  "navigation generation" is kept by ending the interaction at the
  navigation, so a late answer is stale also after the user came back.
- **The permission composes** (`Permission::and`) across calls and is read
  again at handoff and at delivery; a change is seen by a mounted dialog.
- **New folder waits for the listing** of the folder shown, and starting to
  name a folder ends the opening's search for a remembered folder.
- **`FileBrowserController::select_entry` is public**, so a hand-built
  picker can point at an entry by path as the dialog does.
- **"Retry only refreshes"**: after a success the dialog is back in its
  browser, so a failed refresh is the browser's failed listing and no path
  leads to a second creation. The dialog adds no retry control of its own.

Codex reviewed the slice on 2026-11-20 (read-only; it ran formatting checks
only) and found two blockers and eleven further points, repaired before the
commit:

- `deliver_operation` completed its ticket before its writes, so a delivery
  the phase refused could never be repeated, and `create_folder` issued a
  ticket before its writes: the writes come first in both;
- the permission could be widened by a second call and was not read at
  handoff or delivery: it composes, and both places read it;
- any applied listing consumed the wait for the new folder, and a file at
  the new path was selected: the wait is bound to the request the creation
  made, and only a folder is made active;
- an answer was matched by the parent's path, so it applied in a later visit
  to the same folder: navigation ends the creation;
- a creation could overtake the search for a remembered folder: the button
  waits for the listing and naming ends the search;
- the handler ran under a borrow: it is taken out while it runs;
- focus did not follow the naming: it moves into the field and back;
- the gallery reported a refused handoff after creating the folder, could
  not open a folder it created and created under an unreadable parent: its
  host is one lookup now, with a kept answer on a full mailbox;
- request and response equality, a narrower promise on `FileOperation`'s
  name, a tighter action row so the refusal line keeps room, a compiled
  guide example and qualified changelog wording.

Tested: the button's presence by capability and permission, the round trip
with the folder made active, name validation, a host failure and a second
attempt, a refused handoff, answers after Back, after cancel and after
reopening, navigation ending a creation and a later visit, a failed refresh
followed by a real re-listing, revocation while naming and while pending,
composed permissions and one given to a mounted dialog, a delivery refused by
the phase and repeated, the listing bound to the creation's request, a file
or nothing at the new path, the button waiting for the listing, focus and
Enter and Escape while naming, and the gallery host's rules. Not tested: a
handler that installs its successor while it runs, the action row at the
minimum width with long captions, a response from another controller, and
anything native. The repairs after the review have had no further
independent review.

## 10d. As implemented in slice 5 (0.3.158)

The contract is in the rustdoc of `DirectoryEntry`, `EntrySort`,
`FileBrowserController::sort`, `FileBrowser` and `FileDialogMemory`, and in
[contracts](../docs/contracts.md#file-dialog-sessions). Decided while
implementing:

- **Size and time are builder values on `DirectoryEntry`**
  (`with_size`, `with_modified`), each `None` when unknown. `Some(0)` is an
  empty file, not an unknown size. A directory has no size. `list_directory`
  reads `DirEntry::metadata`, which does not follow links, and a failure
  there leaves both absent and the entry listed.
- **The sort is browser state** (`FileBrowserController::sort`, a
  `Signal<EntrySort>`), applied to `shown_entries` and the list, never to
  `listing()` or the tree. Directories stay first in either direction,
  unknown values follow the known ones in either direction, and equal values
  keep ascending name order. Navigation keeps the sort.
- **The titles are the browser's own row**, not a `Table`: `Table` publishes
  its rows imperatively through its controller, while the entry list is
  derived reactively from the listing, filter, predicate and sort. Reusing it
  would have meant a second copy of the rows and the selection; the private
  title row reuses `SortDirection` and the table's semantics instead. This
  adds no second way to show a sortable list: the public addition is the
  sort state.
- **Columns drop one at a time.** The name keeps at least 96 logical pixels.
  The modified column is left out first, then the size. A title whose column
  is left out stays in inspection without bounds, so the sort remains
  readable.
- **The time is UTC by default**, `YYYY-MM-DD HH:MM`, because the library
  has no time zone service; `set_time_format` installs the application's
  presentation, which never affects the order. The size is in decimal SI
  units and has no hook.
- **The memory holds one sort for all contexts**, schema version 2. A
  session with a memory starts from its sort, or by name when it has none,
  and writes it only when the user changed it during the session, so two
  dialogs sharing a memory do not undo each other's choice and a cancelled
  session's sort does not carry over. Version 1 is read
  by its own grammar and comes back without a sort; it is written back as
  version 2.
- **The pane key changed:** the titles and the list sit in a `Column` under
  the key `files` inside `panes`, so the list's address is
  `layout/panes/files/entries`. A `RegionLayout` there would have added
  dividers and viewports to the workspace and pushed the gallery's deepest
  path over its margin.
- **The titles work as `Table`'s header does:** a sort on release over the
  pressed title, and a keyboard path. The titles are one Tab stop, Left and
  Right pick a title and Enter or Space sorts, since the list keeps its
  arrows and Alt+arrows.
- **The dialog forwards the time format** (`FileDialogController::
  set_time_format`), since its browser is private; the sort it reads from
  the memory needs no accessor.

agy reviewed the slice on 2026-12-10 (read-only, static) and found no
blocker; repaired before the commit:

- a dialog whose memory held no sort kept the sort a cancelled session left,
  and then never wrote it: a memory without a sort starts sessions by name;
- the titles sorted on press, had no keyboard path and offered a zero-width
  title for selection: they sort on release over the pressed title, are a
  Tab stop with Left, Right, Enter and Space, and report bounds only for a
  visible title;
- an unreadable entry's size and time showed or hid with the string table:
  its row shows neither;
- the dialog could not show local time: it forwards `set_time_format`, and
  both controllers have `clear_time_format`;
- a version-1 `sort` line was reported as misplaced rather than unknown; the
  changelog named a workspace break that does not exist instead of the
  moved address; stale order and size wording in rustdoc; no doctests and no
  manual text for the new API; untested ties, live links and the
  `OpenFiles` order after a sort.

Tested: presses and releases on each title and both directions, a press
released over another title, the keyboard path and its ends, folders first
and unknown values last, ties in ascending name order for equal sizes and
times in both directions, selection and the active entry across sort
changes, `shown_entries` following the rows, the sort across navigation,
details shown, blank and absent for an unreadable entry, a time format
installed and cleared without changing the order, columns dropping by
width, `list_directory`'s sizes, times and the own metadata of a live and a
broken link, the remembered sort at session start, a write only on change,
cancel writing nothing, a memory without a sort and a cleared memory, the
sort kept without a memory, the dialog's time format, the `OpenFiles` order
after a sort, version 1 read by its own grammar and the misplaced or
misspelled sort line. Not tested: a time format that panics, the focus
ring's pixels, right-to-left layout of the columns, `list_directory` on
Windows and macOS, and anything native. agy rechecked the repairs and
found three minor points in the titles' input, repaired before the commit:
a held Enter or Space, or a held press, no longer lets the pointer or the
arrows change the title it will sort; a release that ends no press on the
titles is left to others; and the ring is drawn with the public
`Painter::focus_ring`. A folder the gallery creates keeps a blank time,
since its host keeps none.

## 11. Assumed, not yet tested

- That an idle browser mounted in a closed dialog requests nothing: the
  tree records a folder as wanted only while it has room to show it. Read
  from the controller's tests; not run for a closed dialog.
- That a content component with equal minimum and maximum limits is laid out
  by `Dialog`'s panel and scroll area as section 6 describes. Read from
  `DialogPanel::arrange` and the scroll area's measurement; not run.
- What a session opened under an already hidden ancestor does. `Dialog`
  dismisses on a visible-to-hidden transition; with none, the session may
  stay open and unpresented. Slice 1 pins it with a test and adds the row to
  section 3.
- How `VirtualList`, `Tree` and `Table` treat a mode change during a
  deferred press or an armed reorder. Slice 1 reads those paths and writes
  the rule in `set_mode`'s documentation.
- That every write `open` makes after the reservation is subject to exactly
  the phase rule the reservation passed.
- Names (`new_idle`, `set_entry_predicate`, `CurrentListing`,
  `ShownEntries`, `in_view`) are placeholders until slice 1's API review.
- The own window is outlined only as far as section 2.5 needs. Its protocol
  is slice 3a's design note.

## 12. Review record

Codex, 2026-11-19, `codex exec -s read-only` on the first draft; static
reading only. The blockers and the layout, cache and selection findings were
checked against the cited code before the note changed.

| Finding | Answer |
|---|---|
| Blocker: `open` promised a rollback it cannot give | Section 3, rule 1: reservation first, `Failed(Start)` after it |
| Blocker: removing a losing owner ends the winner's session | Section 1, section 3 rule 7, TODO.md; repaired in slice 1 |
| Blocker: a nested alert does not commit the file outcome | Section 4.4: the question is asked inside the dialog; rule 3 for the payload |
| Blocker: save could accept an unusable entry or change a path | Section 4.4: origin, exact lookup, ambiguity, kinds |
| Ownership, visibility and admission run together | Section 3, rules 5 to 10 |
| Controller and row height on redescription | Section 2.5: kept for life |
| Overlapping confirm rows | Sections 4.2 and 4.3: ordered rules, one table each |
| Placeholders, pruning, filters, Backspace, late deliveries | Sections 1, 3 rule 11, 4.1, 4.6 |
| Native names, separators, extension cases | Section 4.4 |
| No complete construction path; browser errors leaked | Sections 2.1, 2.6, 6 |
| Captions, bounds, minimum size | Sections 2.2, 2.5, 4.5 |
| `set_mode` changes a shared contract | Section 5 and its tests |
| Predicate without invalidation or evaluation rules | Section 5 |
| A preferred size does not fix the layout | Section 6 |
| Workspace claim too broad | Section 7 |
| Scope of settled decisions | Section 2.5 constructors, section 9 items 1 and 5 |
