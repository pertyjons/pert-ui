# Diagram editor

A diagram editor built around a custom canvas widget.

```sh
cargo run --release --locked -p pert-ui-example-diagram-editor
```

Select, drag, connect and rename nodes on the canvas, hold Space to pan, and
edit the selected node in the inspector. Files and the PNG export go to the
folder given with `-- --dir PATH`, by default `pert-ui-diagram-editor` in the
system's temporary folder. Closing with unsaved changes asks first.

| Action | Shortcut |
|---|---|
| New, Open, Save, Save as | Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S |
| Export PNG | Ctrl+E |
| Undo, Redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y |
| Select all, Duplicate | Ctrl+A, Ctrl+D |
| Zoom in, Zoom out, Zoom to fit | Ctrl+=, Ctrl+-, Ctrl+0 |
| Command palette | Ctrl+Shift+P |

In Select mode drag a single selected node's handles to resize it. Hold
Alt (Option on macOS) while moving one node to align its centre with another
node. Snapping samples Alt on each move. Handles hide below 24 pixels on
either axis so the body remains draggable. Guides show which axes snapped. During a move or resize the canvas
shows the position and size. Drag near an edge to scroll. Escape discards
the preview and stops scrolling.

Drag from empty space to enclose a group of nodes, or Shift-click to
extend the selection. **Edit → Align left** and **Edit → Align top** align
the group to its leftmost or topmost edge. Undo restores every position in
one step. Aligning nodes can make them overlap.

On macOS use Command in place of Ctrl.

## How it works

- [main.rs](src/main.rs) lists what the example shows and starts the window.
- [canvas.rs](src/canvas.rs) is the canvas, a custom container written only
  against `pert_ui::component`.
- [editor.rs](src/editor.rs) holds the application state, the undo history
  and the inspector's view model.
- [model.rs](src/model.rs) is the application's document and its text format.
- [app.rs](src/app.rs) builds the commands, menus, tool windows, files,
  export and close admission around the canvas. Its outline uses
  `DataSource::from_owner` to share the document and key each row by node ID.
- [session.rs](src/session.rs) drives the application without a window. Run
  `cargo run --locked -p pert-ui-example-diagram-editor -- --headless`.
