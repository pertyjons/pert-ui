# Direct manipulation in custom editors

Status: Done (2026-12-18; results applied to the diagram and interval editors).

This is the working plan for steps 3 and 4 of the [editor evaluation](../studio-editor-evaluation.md).
It records the baseline at `96da9d9`. Proposed helpers below are design sketches.
Use the public facade in examples and keep model edits, units, undo and document
rules in the application.

## Inventory

| Task | [Diagram canvas](../../examples/diagram-editor/src/canvas.rs) | [Interval grid](../../examples/interval-editor/src/grid.rs) | Starting point |
| --- | --- | --- | --- |
| Pick a target | Pick shapes first in reverse order, then edges in reverse order with five local pixels of tolerance. Skip coincident centres. | [Geometry](../../examples/interval-editor/src/geometry.rs) distinguishes the body and short end zones | Keep target priority and stable IDs in the view. Share geometry queries. |
| Start dragging | A pressed node moves or empty space becomes a band. Connecting and panning have separate rules. | A click can collapse a selection. Crossing the threshold holds the timeline and samples the time anchor. | Both compare distance with `DRAG_THRESHOLD` and reset `ClickCounter`. Share the transition and preserve the different anchor times. |
| Preview and finish | Moving children needs layout. The band and connection preview need paint. Release commits a move. | Paint the proposed group changes. Release submits a revisioned edit. | Keep invalidation and transaction ownership local. Repeated layout refresh moves must settle. |
| Cancel | Release capture and discard the preview | A source revision or revoked edit permission cancels the edit | Exercise Escape, capture loss and replacement during a drag. Retain the [permission tests](../../examples/interval-editor/src/session.rs). |
| Select | The outline shares `ListSelection`. The canvas converts string keys to node IDs and keeps edges separate. | Set of interval IDs | Try pure set operations on typed keys. Keep the existing selection owners and convert back at the boundary. |
| Align and resize | No grid snapping yet | Snap the pressed member, move the group together, constrain ends | Try nearest guides and independent axis constraints. The host chooses grid, limits and tie order. |
| Navigate | `ViewTransform` for uniform zoom and pan | [Timeline](../../examples/interval-editor/src/timeline.rs) uses `AxisMapping` for time. The grid scrolls rows with `VirtualAxis`. | Keep time in double precision. Reuse zoom anchors and scrollbar grabs. |
| Feedback | Draw temporary geometry in the foreground | Delayed `PartTooltip` and painted previews | Test immediate feedback during capture, including Escape, clipping and another button press. |

## Implementation order

Work in reviewable slices. Each slice includes its example migrations, tests,
documentation, changelog and API listings where applicable. Use the existing headless
[diagram](../../examples/diagram-editor/src/session.rs) and [interval](../../examples/interval-editor/src/session.rs)
sessions. Keep exact input sequences for tests of events before a flush.

1. **Scene geometry.** Replace hand-written segment projection and rectangle
   containment. Cover degenerate segments, tied nearest points, touching
   rectangles and large coordinates. Include small complementary queries
   with precise contracts even when the first example uses only one of them.
   Overlap replaces checking intersection area. Polyline projection replaces a
   nearest-segment loop. Coincident endpoints project to a point, but the
   diagram must still skip collapsed links.
2. **Runtime gestures.** Share the threshold transition and pointer origin.
   Measure in window coordinates. Preserve content anchors across zoom and
   scrolling. Leave capture, cancellation and release explicit where component
   lifetimes differ. Keep drag and drop separate. Preserve the grid's horizontal
   dead zone and wheel lock during edits. The diagram allows zoom while dragging.
   Leave immediate pan, connect, ruler and level gestures outside the threshold
   helper. The ruler ignores refresh moves.
3. **Widget helpers.** Try rectangular selection and group operations,
   handle picking and resize constraints, snapping and guides. Check off-centre
   grabs, small targets, ties, rejected changes and unchanged previews.
   Snapping policy, guides and handle layout start as example experiments
   from #17. Keep them there if the views need different behavior. Leave
   selection rectangles local if rectangle queries suffice.
4. **Feedback and navigation.** Try immediate drag feedback with existing
   surfaces and edge scrolling during capture. Check a stationary pointer,
   stopping at bounds, cancellation, hidden views and idle scheduling.
5. **Independent application.** Exercise the shared pieces in a tone curve
   view with ordered control points. Keep interpolation and ordering local.
   Compare the result with the first two editors before introducing larger
   controls. Consider ruler and overview components only after testing the
   existing axis and viewport APIs.

For each slice record what became simpler and what remains application code.
Avoid parallel ways of doing the same thing. A small operation with a clear
invariant can be useful before a second use appears. A controller that owns
selection, scheduling or edits needs evidence across independent views.

## Results on 2026-12-18

- Diagram picking uses `Point::project_onto_segment` and band selection uses
  `Rect::contains_rect`. The complementary polyline query reports which
  segment won and the distance along the chain. The band still needs just
  a rectangle and the application's set of node IDs. The outline retains
  its shared `ListSelection`. There is no second selection controller.
- Both editors use `DragTracker` in window space. The interval grid still
  chooses when to hold its axis, how to snap integer time and which changes
  constitute a single revisioned edit. The diagram keeps its own pan and
  connection gestures and its own undo transactions.
- The [diagram editor](../../examples/diagram-editor/README.md) uses
  `ResizeHandle`, `SnapGuides` and `EdgeScroll`. Capture remains local.
  The list, table and tool stripe share the ramp but keep their own timers.
  Position and size appear in the foreground. This keeps Escape with the
  gesture and avoids the hover delay. The [gallery](../../apps/gallery/src/pages/layout/manipulation.rs) probes
  feedback outside the canvas with a retained `SurfaceKind::Tooltip` child.
  The first drag move shows a bound label, and the window places it around
  the pointer. Unmodified Escape reaches the surface first, so dismissal cancels the
  edit. A second button suppresses the panel until the next drag. Use this
  when unclipped text matters more than the extra layout for each move.
  The gallery now uses `DragTooltip` for both moving and fixed anchors.
  Keep the editors' cheaper painted and fixed readouts.
- The [tone curve](../../examples/tone-curve/README.md) uses the same tracker
  and guide search with independent midpoint snapping. Its readout has a
  fixed place above the plot. Interpolation and point order belong here.
  Neither readout currently needs a separate surface or public widget.

The following probes use the existing axis and view mappings. The gallery
keeps its selection and navigation policies local.

## Selection probe

The [gallery composition](../../apps/gallery/src/pages/layout/composition.rs)
uses a band in document coordinates and lets the user compare intersection
with full containment. Shift extends a band or toggles one tile. A group
move clamps the union once and applies the same displacement to every
member. Only release commits the preview. The diagram instead selects whole
nodes and shares identity with its outline. Both use the same rectangle
queries, but their different selection owners and policies still leave no
need for a shared controller.

## Alignment probe

The gallery aligns selected tiles to their union's edges and centers. Its
spacing actions instead use the sheet, include the two outer margins, and
preserve visual order without reordering the document. These choices matter
when tiles have different sizes or overlap. Keep this policy in the example
until another editor needs the same reference bounds and ordering rules.

## Ruler probe

The gallery maps both document axes with `AxisMapping`, using the sheet's
`ViewTransform` for the origin and scale. The selected bounds project onto
both rulers, including while dragging. The interval editor and the gallery
timeline already use axis mappings with their own time units. Tick generation
is shared. Formatting, selection spans and the reserved edges belong to the
view, so this experiment adds no public ruler type.

## Overview probe

The gallery maps the sheet and its visible rectangle through two
`ViewTransform`s. Click outside the viewport in the overview to center it,
or drag inside it to pan from the grabbed point. Escape restores the prior
view. Zoom and navigation never write tile coordinates. A fixed sheet can
derive its miniature from document bounds without observing layout through
another widget or keeping a second copy of the document.

The overview floats over the bottom right corner by default. Dock it below
the sheet when a tile under it needs input. Only the docked mode reserves
space. Tile gestures that start outside the map keep their capture.

## Applying the probes to the editors

- The [diagram editor](../../examples/diagram-editor/README.md) aligns the
  left or top edges of selected nodes as a single undoable command.
  The gallery also distributes tiles across a fixed sheet. The diagram has
  no such sheet boundaries, so it leaves distribution out.
- The [interval editor](../../examples/interval-editor/README.md) uses overlap
  on the visible interval bodies, supports additive selection and allows
  selection while locked. The band never submits an edit. Each overview
  pans time independently. Each ruler seeks on the shared playback clock.
  The timeline owns fitting and following. Its miniature projects intervals
  onto that timeline, whereas the gallery moves in two dimensions.

The common operations are axis mapping, view transforms and rectangle
queries. A shared selection or overview controller would need policies for
playback, document bounds and undo that only one example uses.
