# Text editor

Open a single plain text document in a CPU-rendered desktop window.

```sh
cargo run --locked -p pert-ui-example-text-editor
```

The file dialog starts in the working directory. **Save** asks for a name
the first time. **Save as** chooses another destination. A dot beside the
name marks unsaved changes. Cancel the discard prompt to keep editing.
The status line reports the logical line, grapheme column (both starting
at one), and UTF-8 bytes. Word wrap changes the view only.

| Action | Shortcut |
|---|---|
| New, Open, Save, Save as | Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S |
| Undo, Redo | Ctrl+Z, Ctrl+Shift+Z |
| Cut, Copy, Paste, Select all | Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+A |

On macOS use Command in place of Ctrl. The editor also has a clipboard
context menu.

## How it works

- [main.rs](src/main.rs) binds `Document::edit` to a signal. A new file gets
  a fresh signal so it starts with empty undo history. Changing wrap keeps
  the signal and widget key. The selection callback updates the status
  line even when navigation leaves the text unchanged.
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
