# Interval editor

Arrange patterns on lanes and edit the notes inside them, in a desktop window
drawn by the GPU.

```sh
cargo run --release --locked -p pert-ui-example-interval-editor
```

The lanes above and the notes below are the same custom component over one
document. Each interval in a lane holds notes of its own. Double-click one to
open them below, where time counts from the start of the pattern.

| Action | Input |
|---|---|
| Open a pattern | Double-click it, or Enter for the selected one |
| Select, add to or remove from the selection | Click, Shift-click |
| Select across rows, also when locked | Drag from an empty cell. Shift-drag adds overlaps. Escape cancels. |
| Select all patterns on a lane | Click its name, or focus the button and press Enter |
| Scroll the lanes together | Wheel over the names or the grid, or drag the right thumb |
| Move the selection, also across rows | Drag an interval |
| Resize one interval | Drag its left or right edge |
| Cancel a drag, or clear the selection | Escape |
| Change how strongly notes are played | Drag a stem in the velocity row |
| See what something is | Rest the pointer on it |
| Scroll rows, pan time | Wheel, Shift-wheel or a horizontal wheel, the scrollbars |
| Drag the view both ways | Middle mouse button |
| Play or pause | Space, or the buttons on the menu bar |
| Previous and next step | Ctrl+Left and Ctrl+Right, or the buttons |
| First and last step | Home and End, or the buttons |
| Move the playhead | Press or drag on either ruler |
| Zoom time at the pointer | Ctrl-wheel or pinch |
| Undo, Redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y |
| Zoom in, Zoom out | Ctrl+=, Ctrl+- |
| Previous and next bars | Ctrl+, and Ctrl+. |

On macOS use Command in place of Ctrl. The **Edit** menu chooses where
positions snap, locks editing and moves the selected interval's lane down. A
step follows that choice. The tempo field on the menu bar takes 20 to 300 beats
per minute: click it to type, drag it sideways, or use the arrow keys.

An empty-cell click clears the selection on release. Shift-clicking empty
space keeps it. Changing the sheet, selection or grid geometry during a
selection drag cancels its preview.

Each **Overview** strip shows its intervals, playhead and visible time
range. Zoom in, then drag the outlined range or click outside it to pan
without seeking. Escape during a drag restores the previous horizontal
position and fitting or playback following. A document change ends a pan
at its current position. The scale below shows subdivisions and highlights selected
intervals. Drag on that scale to move the playhead. The lanes and the open
pattern have independent zoom and scroll positions.

The bar above the notes says which pattern is open and when it is played. Its
buttons let the view follow playback on that lane, show the notes other
patterns play at the same time, show the velocity, zoom, and fit the whole pattern.

While the open pattern is played, its notes and keys light up and the playhead
crosses it. While something else is played it has no playhead and turns gray;
the color returns just before its turn. A pattern made shorter keeps the notes
past its end, shaded and silent.

The lanes and zoomed notes scroll smoothly under the playhead, each at its
own scale. The pattern ruler, notes and velocity bars move together. Fitting
the whole pattern keeps it still. The Follow button controls which pattern
opens as playback moves along a lane. Scrolling by hand or dragging an
interval suspends scrolling in that view until the playhead approaches its
right edge. A step or a press on the ruler resumes following at once.
Playback stops at the end of the last interval. Intervals light up under the
playhead and dim behind it.

## How it works

The component knows rows, intervals and integer positions. Bars, note names,
colors and the document's rules come from the application, so another kind of
editor can reuse the grid, geometry and timeline modules.

- [grid.rs](src/grid.rs) handles scrolling, selection, gestures and painting.
  Both axes use `ScrollbarMetrics` and `ScrollbarGeometry` with double-precision
  positions. A drag previews locally and proposes one edit when released. It
  ends without a proposal on Escape, on losing focus or the pointer, when
  editing is locked and when the document changes underneath it.
  Hit testing gives `PartTooltip` the current interval identity and rectangle.
  The helper shares one panel across intervals and handles timing and dismissal.
  The grid also draws what belongs to time: the playhead's trail, alternating groups
  of bars and the soft edges where there is more to scroll to.
- [lanes.rs](src/lanes.rs) gives each lane a button keyed by its identity.
  A `ScrollArea` shares a vertical position signal with the painted grid.
  Each side clamps the request to its visible space. Only the grid draws a
  scrollbar. The piano keys still use custom painting for playback lighting.
- [geometry.rs](src/geometry.rs) holds the one calculation that painting, hit
  testing and the cursor share.
- [timeline.rs](src/timeline.rs) is an axis with its limits, the
  playhead and the ruler. Playback writes nothing per frame: every view works
  out the same position and axis from where playback began and the frame's
  time. Views that show playback light also sample a shared `Transition`.
  Only playback and unfinished fades ask for frames. Reduced motion skips
  the fade. A timeline can be
  linked to a stretch of another: the notes have their own axis under the
  lanes' playhead.
- [title.rs](src/title.rs) says what is open, and follows playback.
- [levels.rs](src/levels.rs) is the velocity row, a second small component over
  the same notes and selection.
- [look.rs](src/look.rs) draws the intervals: a color per lane, gradients,
  outer and inner shadows and the light of playback. On dense note rows,
  the inner rim emphasizes selected or lifted notes. Colors follow the theme so
  names stay readable in light and dark. It also draws the piano keys,
  and the notes of a pattern in little.
- [demo.rs](src/demo.rs) is the piece it opens with.
- [model.rs](src/model.rs) is the document: a sheet of lanes whose intervals
  hold sheets of notes, under one undo history. An edit applies completely or is
  refused, and names the revision it was made against.
- [timebase.rs](src/timebase.rs) decides what a position means: bars, beats,
  snapping and the allowed steps for `AxisMapping::ticks_from`.
- [main.rs](src/main.rs) connects them with menus, commands and a status line.
- [session.rs](src/session.rs) drives the application without a window. Run
  `cargo run --locked -p pert-ui-example-interval-editor -- --headless`.

The example does not create or delete intervals, save files or play
sound; playback only moves the playhead.
Intervals may overlap; the one drawn last is on top.
