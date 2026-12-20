# Text editor

Open a single plain text document in a desktop window, drawn by the GPU.

```sh
cargo run --release --locked -p pert-ui-example-text-editor
```

The **File**, **Edit** and **View** menus sit across the top (press `F10` to
reach them from the keyboard), with the document name on the right. The file
dialog starts in the working directory. **Save** asks for a name the first
time. **Save as** chooses another destination. A dot beside the name marks
unsaved changes. Cancel the discard prompt to keep editing. The **View** menu
toggles word wrap and line numbers and switches between monospace/proportional typography and
dark/light themes without clearing undo history. The status line reports the
wrap mode, logical line, grapheme column (both starting at one), and UTF-8
bytes. The line with the caret is highlighted.

Type `First line Fi` to see a suggestion for `First`. The editor checks
the current paragraph and up to 32 preceding paragraphs, considering the first
256 words in each. Press Ctrl+Space to request suggestions manually. Use Up
and Down to choose, Enter or a click to accept, and Escape to dismiss.
Undo removes the completed suffix in one step. The example uses
`Document::completion_provider` with the `word_completions` adapter.
It keeps the default limit of eight suggestions and lets the available
space determine how many rows appear. Up and Down reach all eight when
the list is full, even in a short window.

**Edit › Find** opens a bar above the text. Press Enter in the search field
for the next match; search wraps to the top. **Match case** starts on.
Turn it off to compare the lowercase forms of individual Unicode characters.
**Match whole words** skips matches inside words.
Enter a number in the other field to go to that line.

| Action | Shortcut |
|---|---|
| New, Open, Save, Save as | Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S |
| Undo, Redo | Ctrl+Z, Ctrl+Shift+Z |
| Cut, Copy, Paste, Select all | Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+A |
| Find, Go to line | Ctrl+F, Ctrl+G |

On macOS use Command in place of Ctrl for the menu shortcuts above.
Ctrl+Space also requests completion on macOS. The editor also has a clipboard
context menu. Cut and Copy require a selection. The status line reports
file command failures and refused Edit menu actions.

## How it works

- [main.rs](src/main.rs) builds the `MenuBar` (`File`, `Edit`, `View`) and
  binds `Document::edit` to a signal. A new file gets a fresh signal so it
  starts with empty undo history. Changing wrap or font style keeps the
  signal and widget key. The selection callback updates the status line even
  when navigation leaves the text unchanged. Find and Go to line search the
  snapshot themselves and select the result through a `DocumentController`.
- [files.rs](src/files.rs) lists directories, reads files and writes
  snapshots on a worker. Completion returns through a UI mailbox. Save
  records the revision it actually wrote. Further edits stay dirty.
- [session.rs](src/session.rs) exercises the application with a temporary
  folder and no desktop. Run `cargo run --locked -p pert-ui-example-text-editor -- --headless`.

The example reads UTF-8 and converts CRLF and CR to LF. Saving writes LF.
Document limits are 16 MiB, 262,144 paragraphs and 16 KiB per paragraph.
Invalid input leaves the current document intact. Saving uses a temporary
file in the destination directory and replaces the target after writing.
Choose a regular file. Saving through symlinks is refused. The example
does not monitor external changes or preserve file metadata beyond basic
permissions. Use separate copies when trying it with important files.
