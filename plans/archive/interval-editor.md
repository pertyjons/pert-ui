# Interval editor example

A standalone example application, `examples/interval-editor/`, whose custom
component edits intervals on rows along a continuous axis. Pertylizer
Studio asked for such an editor for its piano roll and arrangement, after
duplicating row layout, hit testing and drag handling. It was declined as
library API, because domain-specific editors belong in the host. This shows
how a host can build one from the public facade, and Studio can copy from it. Nothing here becomes library API.

Status: Done (2026-12-21, accepted by the maintainer after a manual test).

The maintainer confirmed that the [example](../../examples/interval-editor/README.md)
meets its teaching purpose as it stands. No further features are planned.
The slice outcomes below distinguish completed work from proposals dropped
at closure.

## What it demonstrates

One window with two views of the same component over one document, stacked in
a split, each with a ruler:

- **Lanes**: a few tall rows with labelled intervals.
- **Pitches**: many low rows, more than fit, so the rows scroll.

The lower view shows the notes inside one interval of the lanes, on an axis of
its own (decision 18). The document, selection, snapping, row names, colors and bar/beat
numbering belong to the application. The component knows rows, intervals and
positions, and has no musical terms.

## Files

| File | Responsibility |
|---|---|
| `timeline.rs` | An axis with its limits, the playhead, the link between two, and the ruler |
| `grid.rs` | `IntervalGrid`: input, gestures, painting, part help, inspection |
| `geometry.rs` | Visible rows, interval rectangles and hit testing; pure, unit tested |
| `timebase.rs` | Bars, beats, snapping and ruler marks: the application's meaning of a tick |
| `model.rs` | Document, identities, validated edits, undo history |
| `main.rs` | Application: views, ruler, menus, snapping, status line |
| `levels.rs` | The velocity row |
| `title.rs` | What is open, when it is played, and following |
| `look.rs` | Colors, depth, piano keys and small patterns |
| `demo.rs` | The piece it opens with |
| `session.rs` | Headless session, run with `--headless` |

## Original design decisions

1. **Positions are bounded integers.** The document stores `i64` ticks in
   `0..=LENGTH`, far below 2^53, so every tick has its own `f64` and snapping,
   equality and undo are exact. `AxisMapping` converts at the edge only, and a
   pointer position rounds to the nearest tick. The application decides what a
   tick means.
2. **Identity.** `RowId` and `IntervalId` are distinct types, never indices.
   A view shows one sheet: an ordered list of rows and the intervals on them.
   Selected identities a sheet lacks are ignored by its view.
3. **Revisions.** Every installed document gets a new revision, also one an
   undo brings back with equal content. A gesture holds the revision it began
   on, any other revision cancels it, and an edit carries it so that the
   model refuses a stale one. This covers reordered rows, not only changed
   intervals.
4. **One geometry.** Painting, hit testing and the cursor use the same
   `Geometry` value, built from the arranged size, axis, clamped row offset
   and gutter width. Edge handles are at most 6 pixels and at most a quarter
   of the interval each, so a narrow interval can still be moved. Where
   intervals overlap, the last one painted is hit first. A hit is one of
   gutter, interval with zone, empty cell as `(RowId, tick)`, or outside;
   space below the last row is outside, because `VirtualAxis::line_at` clamps
   and must not be asked there.
5. **Shared state.** An axis is one signal read by a grid and its ruler.
   Each grid has its own row offset, clamped against the new viewport at every
   arrangement. The gutter is a constant width and painted, not made of child
   elements. Interval content is drawn by the application, clipped to the
   interval and the area right of the gutter.
6. **Selection.** A plain press on an unselected interval selects only it. On
   a selected one it keeps the group, and collapses it on release if no drag
   followed. Shift toggles; an interval toggled off does not start a drag. A
   press on an empty cell clears the selection. The application owns the
   selection signals and the grid writes them from input.
7. **Gestures propose, the application commits.** After 4 pixels a press
   becomes a move or a resize of the pressed edge, of the intervals copied at
   the press. The grab offset is kept, so grabbing the body off-center does
   not make it jump. Only the primary button's release finishes; it calls
   `on_edit` once with all changes, or not at all if nothing changed. The
   application applies an edit completely or refuses it, as one undo step.
8. **Groups stay rigid.** The pressed interval is snapped and every member
   gets the same tick and row distance, limited so that no member leaves the
   rows or the range. Resizing changes only the pressed interval.
9. **One snapping function.** The application passes `snap(tick) -> tick`,
   with ties rounding later. While the pointer is within the drag threshold
   of the press along the axis, time does not change, so a vertical drag
   leaves an unsnapped interval's time alone. Limits and the minimum length
   win over snapping. Release proposes the previewed change.
10. **Cancellation.** The grid is focusable and handles Escape itself, since
    Escape releases capture without calling `cancel_input`. `focus_lost` and
    `cancel_input` use the same local reset. When `update` observes another
    revision or a revoked permission, it resets locally and calls
    `UpdateContext::cancel_input` to release capture. None calls `on_edit`.
11. **Refreshed moves.** The runtime repeats the last pointer move after a
    layout (`PointerEvent::is_refresh`). The grid invalidates only when the
    resulting state changes, as the diagram editor does.
12. **Navigation.** The wheel scrolls rows, horizontal or Shift wheel pans
    time, and the primary modifier or a pinch zooms time at the pointer. Zoom
    is limited. Time does not start before zero, and that limit wins over
    keeping the tick under the pointer. The wheel does nothing during a drag.

13. **Playback writes nothing per frame.** The state holds where playback
    began, its rate and its first frame's time. Every view works out the same
    position and axis from the time of the frame in its update and calls
    `UpdateContext::animate` only while playing.
14. **Following.** The playhead moves to a fixed place in the view, and then
    the content moves under it. From elsewhere the view glides there.
    Scrolling by hand and dragging an interval let go, but a click does not.
    The view follows again after locating, and when the playhead gets to its
    end from inside or before it; one left behind beyond the end stays.
15. **Scroll range.** The lanes scroll eight bars past the last interval and
    the notes one bar past the pattern. The
    bars are drawn by the example, since the library's geometry is private.
16. **Look.** The component draws in stages (where a dragged interval came
    from, what is below an interval, the interval), all intervals per stage,
    so no shadow falls on a neighbour, except that of a lifted interval,
    which is above the others. The application decides colors and
    depth in `look.rs`. Every effect says something: lane, selection, drag,
    position or more content. The session checks the contrast of names for
    every lane, theme and state.
17. **Light is a function of time.** Playback's light turns toward on or off
    with a start time, like playback itself; a view asks for frames until it
    has arrived, and then rests.
18. **Patterns.** The document is a tree: a lane interval holds its notes, at
    positions from its own start, so they move and undo with it. An edit names
    its sheet, and undoing one among notes opens that sheet. Notes past the
    end are kept but neither played nor counted.
19. **Linked timeline.** The pattern has its own axis and the lanes'
    playhead less its start. Outside the pattern there is no playhead, since a
    line at an edge would be a wrong position. The view turns gray only while
    something else is played: at rest, editing it is as usual. It turns pages
    instead of scrolling, and after it was scrolled by hand only when the
    playhead then runs out of it.
20. **Following playback** opens a pattern when the playhead enters it, so one
    opened by hand stays until the next. Any drag in the notes' views comes
    first; `Held` counts them.
21. **Velocity** is dragged in a row of its own and commits once at release,
    with the selection changed by the same amount. It ends without a proposal
    in the same cases as a drag in the grid.

## Slice outcomes

1. **Core.** The two views, ruler and shared axis; click and Shift-click
   selection; move, including across rows; resize from either edge; snapping
   choice; cancellation; undo and redo; permission through a "Lock editing"
   toggle; headless session.
   Added on request the same day: scrollbars in both views, dragging the view
   with the middle button, and playback with a playhead, a tempo, steps and
   smooth following. Later the same day: depth and light, and patterns with
   their own notes.
2. **Editing.** Dragging from an empty cell selects across rows. Shift
   extends the selection and Escape cancels the preview. The maintainer
   dropped drag-to-create, deletion, keyboard selection, nudging and
   automatic edge scrolling during drags from the scope of this example.
3. **Interactive row headers.** Lane buttons select the patterns on a lane.
   A shared vertical position keeps the buttons and grid aligned during
   scrolling. The piano keys remain custom painted for playback lighting.

Out of scope: audio, MIDI, files, automation lanes and any new library API. A
library gap found on the way is recorded in `WISHLIST.md`, which Git ignores,
and not worked around with private access.

## Verification

On 2026-12-21 the example's unit tests and headless session passed. The
maintainer also tried the native window and accepted the example.

### Original slice 1 checks

Unit tests cover geometry (round trips, handle zones, overlap, narrow
intervals, rows partly in view, an empty sheet, space below the last row, a
pane enlarged while scrolled to its end) and the model (all-or-nothing and stale edits, undo).

The headless session drives the real application with pointer and key input,
at positions it computes itself rather than through `Geometry`:

- Studio's first check: move and resize an interval on a grid of 16
  columns after the window changed size;
- its second: four bars on two tracks, another page of bars, a moved divider,
  then a click returns the interval's identity and an empty cell its row and
  tick, with painted content inside the grid's area;
- drag a group by an off-center point, with a secondary press and release
  midway, as one undo step that stops rigidly at the edges;
- Escape, focus transfer, host cancellation, hiding, undo, a row reorder and
  a lock during a drag commit nothing, each tested alone and flushed before
  the release;
- zooming keeps the tick under the pointer, or stops at zero, and leaves the
  other view alone;
- a double click and Enter open a pattern, editing and undoing notes shows
  them, and help, velocity, notes of other patterns, pages and following do
  what decisions 18 to 21 say;
- undo and redo through their shortcuts;
- nothing updates while nothing happens, and validation reports no issues.

The example runs in the workspace [headless examples gate](../../scripts/gate.sh).
