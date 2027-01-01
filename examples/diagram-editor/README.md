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

## Multi-selection properties

Run the standalone inspector with
`cargo run --locked -p pert-ui-example-diagram-editor -- --properties`.
It uses in-memory shapes and leaves diagram files alone. Append `--headless`
to run the same controls through the test driver.

1. Circle and Square start selected. Their visibility, widths and fills differ.
   Choose **Show** or **Hide** to set visibility. Both buttons stay in place
   during multi-selection so keyboard focus survives a change between mixed
   and shared values. Select one shape to use a checkbox.
2. Enter a width from 1 to 2000 pixels or a hex fill such as `#2468AC`.
   Press Enter to apply that field. Leaving a field keeps the proposal.
   An invalid proposal shows an error. Changing selection drops both proposals.
3. Include the locked Frame. It contributes to **Mixed** but never changes.
   Select it alone to see read-only values. **Empty** means no fill.

The [inspector](src/properties.rs) computes each property across the selection.
It keeps proposed text separate from the current value and checks the selection
revision before applying a change in one signal update.

## Canvas editing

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

- [lib.rs](src/lib.rs) mounts the editor and starts the window, the
  multi-selection properties or the headless session.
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
