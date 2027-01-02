# Finding a file faster in the file browser and dialog

Status: Active

Four additions to `FileBrowser` and `FileDialog`: show and hide hidden files,
refresh from the keyboard, find an entry by typing its name, and type a path.
Recent files and back/forward history are a [second round](#second-round).

Every new name below is a proposal. Source facts are from `3d2366cf` (0.4.5),
read in `crates/widgets/src/files/` and `crates/widgets/src/collections/`.

## What exists

- The dialog already has places from the application, up to 12 recent folders,
  a name filter, sorting, a New folder step and Backspace for the parent folder.
- `list_directory` returns every entry, and `DirectoryEntry` cannot say that
  one is hidden.
- `FileBrowserController::refresh` exists, but neither the browser nor the
  dialog has a button or key for it.
- `VirtualList::on_text_input` delivers typed text to a focused list. The
  browser does not use it, and `Tree` does not offer it.
- The path is a `Breadcrumb` and cannot be edited. The dialog's name field
  takes one file name and refuses separators.

## Design

### Actions beside the path

A new builder, `FileBrowser::actions(impl Into<Permission>)`, adds three icon
buttons at the right of the path: edit the path, show hidden files and refresh.
It also turns on their keys. `FileDialog` always uses it. An embedded browser
has neither buttons nor keys by default, since Ctrl+H may already be one of the
application's commands. As with `folder_filter`, whether the row exists is fixed
when the browser mounts.

| Action | Linux, Windows | macOS |
|---|---|---|
| Edit the path | Ctrl+L | Cmd+L |
| Show hidden files | Ctrl+H | Cmd+Shift+. (Cmd+H hides the application) |
| Refresh | F5 | Cmd+R |

Keys bubble to the browser only from inside it. The dialog's `Picker` must
handle the same keys, so that they also work from the name field and buttons.
They do nothing during the replace question. In the dialog, a refresh ends the
search for a remembered folder, as opening a folder does in `go_to`.

### Hidden files

- `DirectoryEntry::with_hidden(bool)` and `is_hidden()`, false by default. A
  host that builds its own entries sets the flag.
- `list_directory` sets it, also for an entry it could not read: a leading dot
  on Unix, the hidden attribute on Windows. On macOS a leading dot or the hidden
  file flag counts. All three are reachable from `std` without `unsafe`.
- `FileBrowserController::show_hidden() -> ReadSignal<bool>` and
  `set_show_hidden(bool)`. This is a method and not a writable signal, because
  the folder tree gets its rows through `TreeController::set_source`, which must
  change together with the list.
- No new listing is requested: the listings keep all entries and only the rows
  are filtered. `listing()` still reports everything, as it does for filters.
- The tree leaves hidden folders out, except those on the way to the current
  folder, so the active row never disappears. `can_expand` counts only the
  folders that would be shown.
- A folder with only hidden entries says so, with a string role of its own,
  instead of "This folder is empty" or "No entries match the filter".
- A selected entry that becomes hidden keeps its key in the selection, as with
  an entry predicate. The dialog judges what is shown, so it is not accepted.
  Saving under the name of a hidden file must still ask before replacing it;
  the name is looked up in the unfiltered listing today.

**Defaults.** An embedded browser starts with hidden files shown, as now, so
nothing disappears from an application that has no switch. The dialog starts
with them hidden. This changes what existing dialogs show and goes in the
changelog.

**Memory.** A session starts from `FileDialogRequest::show_hidden(bool)` if
given, then from the memory, then hidden. Without a memory it starts as the last
session ended, as the sort does. Like the sort, the choice is written
by an accepted session only if it changed there, and holds for every context.
`FileDialogMemory::SCHEMA_VERSION` becomes 3, with one new line. Versions 1 and
2 are still read by their own grammar and remember no choice.

### Find by typing

- `VirtualList::find_by_typing(bool)` and the same on `Tree`, off by default.
  The browser turns it on for its list and its tree. It uses `ListItems::text`,
  so loading and error rows never match.
- Typed text moves the active row to the next row that starts with it, ignoring
  case, and wraps around. More text within one second extends the search. The
  same letter repeated steps through the rows that start with it.
- It moves as an arrow key does, with the same selection and scrolling. Another
  navigation key, a pressed row, lost focus or a new source without the active
  row ends the search. A source that still has that row does not, or a list that
  updates often could not be searched.
- Space toggles the active row today, and a handled key delivers no text. While
  a search is running, Space must belong to it, so that `New folder` can be found.
- Backspace still opens the parent folder.
- A list with an `on_text_input` handler keeps giving the text to the handler. A
  table uses that to begin a cell edit.

### Type a path

- The edit button or key opens a field below the breadcrumb, with the current
  folder in it, selected. It is a `QuickPick`, which keeps focus in the field while
  Up and Down move the highlight, shows messages and closes on Escape without
  closing the dialog. The first draft replaced the breadcrumb with a field; that
  would have needed a list of its own.
- The first row is the typed path, resolved. Under it are the folders in the
  directory typed so far whose names continue the text. Hidden folders are
  suggested when they are shown or when the typed name starts with a dot.
- Enter opens the highlighted row. For a file it opens the folder that holds it and
  makes the file active; confirm is a separate step, since the dialog accepts only
  what its list shows. A typed hidden file turns hidden files on. A file that the
  list leaves out gives a message.
- A path that does not exist or cannot be read brings the field back with a message
  and the text, and **does not move the browser**.
- A relative path starts at the current folder. `.` and `..` are resolved in the
  text, as the parent folder is. `~` needs a home folder from the application,
  `set_home(path)`, because the library does not look up the user's home. Without
  it `~` is an ordinary name.

The browser still does no I/O. A typed path is a third reason to want a listing:
the folder the field waits for. Enter asks for the typed path. `NotADirectory` then
leads to its parent, and only a successful answer navigates. Suggestions use
listings already held and request a folder at most once while its name stands.
Changed text, Escape, another navigation or a closed dialog makes the answers stale.

## Slices

Each slice is a commit of its own with rustdoc, tests, changelog, a patch version
and regenerated `api/`. Run targeted tests in each slice and the full gates once
before merging.

1. **Actions and refresh.** Done in 0.4.6. The row with the refresh button, the keys, and their
   routing in the dialog. Check that an application's own command on the same key
   still runs when the browser has no actions, and that focus in the name field
   works.
2. **Hidden files.** Done in 0.4.7. The flag, `list_directory`, the controller, tree, dialog
   request and memory version 3.
3. **Find by typing.** Done in 0.4.8. `VirtualList` and `Tree`, then the browser.
4. **Type a path.** Done in 0.4.9. First the request and answer rules in the controller, tested
   without a field. Then the field and its suggestions. Reuse `option_list` or
   the quick pick's list; if neither fits without a focus of its own, stop and
   revise this section before writing a third list.
5. **Gallery, guide and review.** Done, apart from the full gates, which run before
   the push. The maintainer checked the text editor example by hand on Linux on
   2027-01-02. The
   gallery's Files page has hidden entries and typed paths. Two independent reviews
   were repaired. Windows and macOS are NATIVE-07 in [TODO.md](../TODO.md).

## Checks

- A folder with `.config/`, `.a.txt` and `b.txt` shows only `b.txt` in the dialog,
  in the list and the tree. The switch shows all three and hides them again, with
  no listing request in between.
- A dialog that starts in `/home/ada/.config` shows its path, its contents and its
  row in the tree.
- A hidden entry that was selected is not in the outcome. Saving as `.a.txt` while
  it is hidden asks before replacing it.
- Memory documents of versions 1, 2 and 3 are read. An unchanged choice is not
  written, and a `hidden` line in version 2 is refused.
- Typing `re` reaches `README.md`. `new f` reaches `New folder`. After a pause the
  same letter starts over. In an empty or loading folder typing does nothing.
- A typed folder, file, missing path and unreadable path each give the result
  above. A late answer after Escape, after more typing and after the dialog has
  closed changes nothing.
- A name that is not valid UTF-8 can be reached by clicking, and typing never
  turns it into another path.
- A narrow dialog keeps the buttons and shortens the path, and the field stays
  inside the window.

## Platforms

Linux can be checked here. The hidden attribute on Windows, the hidden flag on
macOS, drive letters and network paths in the field, and the macOS keys need those
platforms. CI runs the headless tests there; hand checks go in
[TODO.md](../TODO.md) as missing evidence.

## Decisions

Settled by the maintainer on 2027-01-01.

1. An embedded browser keeps showing hidden files by default. The dialog starts
   with them hidden.
2. `find_by_typing` is public on `VirtualList` and `Tree`, since an application's
   own lists need the same thing.
3. `~` is supported from the first version, with a home folder from the
   application.

## Second round

Not designed here. It gets its own section or plan when the first round is done.

- **Recent files** in `FileDialogMemory`, per context, which the application can
  also read for an Open recent menu, add to and remove from. Needs another schema
  version, a rule for files that are gone, and a decision on what counts as opened.
- **Back and forward** with buttons and keys. Alt+Left and Alt+Right are taken in
  a reorderable tree, which the browser's is not. `HistoryNavigator` exists and
  should be tried first.

Not planned: thumbnails in a grid and searching subfolders. Rename, delete,
preview, pinned folders and dragging files out wait for an application that needs
them.
