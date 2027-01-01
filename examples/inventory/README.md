# Inventory

An inventory table edited in place like a spreadsheet.

```sh
cargo run --release --locked -p pert-ui-example-inventory
```

Drag across cells or hold Shift while clicking or using the arrows to select
a rectangle. Escape clears it. Control-click toggles individual rows. Copy,
paste, duplicate and delete still operate on rows. Editing changes one cell.

Press Enter or F2, double-click or type to edit a cell. Enter keeps the value,
Escape cancels, and Tab and Shift+Tab move between editable cells. A refused
value stays open for correction. `-- --items N` sets the number of generated
items, by default 10,000.

| Action | Shortcut |
|---|---|
| Add item, Duplicate, Delete | Ctrl+N, Ctrl+D, Delete |
| Undo, Redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y |
| Copy rows, Paste rows | Ctrl+C, Ctrl+V |

On macOS use Command in place of Ctrl.

## How it works

- [lib.rs](src/lib.rs) mounts the table and starts the window or the
  session without one.
- [model.rs](src/model.rs) is the application-owned store, which checks a
  group of edits before any of it applies, with undo and redo.
- [app.rs](src/app.rs) builds the table with one editor per column, the
  filters and the shared commands. Its stable sort uses `TableSort::apply`
  on the column comparison so ties retain store order in either direction.
- [session.rs](src/session.rs) drives the application without a window. Run
  `cargo run --locked -p pert-ui-example-inventory -- --headless`.
