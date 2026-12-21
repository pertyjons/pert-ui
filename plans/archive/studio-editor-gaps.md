# General editor capabilities suggested by Pertylizer Studio

Status: Superseded (consumer proposal evaluated and tracked in [studio-editor-evaluation.md](studio-editor-evaluation.md)).

Pertylizer Studio, 2026-12-17 · Proposal for team evaluation

See [the codebase evaluation and plan](studio-editor-evaluation.md) for the
pert-ui review, priorities, contract findings and probe-first execution order.

**Status 2026-12-17 (pert-ui 0.3.183):** none of the items below is implemented yet.
`Rect::from_corners`, `union`, `center`, `inset` and `offset` and `Point::offset` and
`distance` cover small parts of items 3 and 4, and `testing::PointerDrag` drives a held,
released or cancelled drag in the headless checks of items 1, 2 and 4.

Start with drag handles, geometry queries and live value feedback. They recur
in several editors and can be evaluated independently. Use a curve editor
and an interactive plot as larger tests of how well the pieces fit together.

## Scope and evidence

This is a source review of Pertylizer V1's egui workflows and the Studio
working copy based on `49f66ec7`. Studio used pert-ui and extras at `201266c`
(0.3.179). The comparison also covers pert-ui main at `b34478f`. The checks
below are proposed experiments. No interactive or performance tests were run
for this review. Names for proposed controls are illustrative. No API,
dependency, implementation or schedule has been approved.

Keep musical rules, units, data processing, graph validity, document
transactions, clipboard formats and undo in the host. A complete interval
editor remains host-owned. The [interval editor example](../../examples/interval-editor/)
and [integration findings](interval-evaluation.md) show how to compose one.
The [architecture](../../docs/architecture.md) and [control contracts](../../docs/contracts.md)
remain the baseline for evaluating any change.

### Where to look in the consumer

Paths below are relative to the Pertylizer repository. V1 paths start in
`crates/pertylizer/src/gui/` and Studio paths in `crates/pertylizer-studio/src/`.

| Workflow | V1 evidence | Studio evidence or intended use |
| --- | --- | --- |
| Direct manipulation | `widgets/envelope.rs`, `widgets/mseg.rs`, `sequencer/automation.rs`, `widgets/tooltip.rs` | `views/module/editor/{graph,envelope,mseg}.rs` share drawing and nearest-point code but still manage separate dragging and cancellation |
| Spatial selection and links | `patch_editor/canvas.rs`, `widgets/cable.rs`, `sequencer/piano_roll.rs` | `views/patch.rs`, `app/roll.rs` and `app/arrangement.rs` calculate interactive geometry |
| Numeric controls | `widgets/knob.rs`, `widgets/controls.rs`, `widgets/meter.rs` | `components/progressive.rs` and `views/module/number.rs` preserve exact typed values outside the displayed travel |
| Data inspection | `analyze.rs`, `sample_view.rs`, `activity_log_view.rs` | Future comparison views, analysis and history |
| Dense editing | `sequencer/tracker.rs`, `script_editor.rs` | Future keyboard-driven tables and the current `views/module/script_editor.rs` |
| Workspace restoration | Studio-specific integration finding | `app/layout.rs` and `app/shell.rs` synchronize panel buttons after restoring a root |

### Existing coverage

Menus, command routing, search, trees, forms, property grids, docking, tabs,
dialogs, background work, status feedback and inspection already have strong
building blocks. Try composition first. In particular:

- `AxisMapping` supplies ruler marks, panning and anchored zoom. Scroll areas
  can share requested positions and hide duplicate scrollbars. Each clamps
  locally. Test different available extents before adding a shared controller.
- `ToolWindowLayout` has center minima. Studio still uses a scrollable editor
  wrapper alongside a 144 logical pixel reservation. Recheck both trees at
  640 × 480 and 125% zoom before removing the wrapper.
- `Document` is optional in extras. Studio currently uses `TextArea` without
  the document feature. Revision `0322bb3` added mounted selection and reveal,
  line numbers and caret-line highlighting after Studio's pin.
- [Existing follow-ups](../follow-ups.md) cover controlled inputs, table editing
  and large collections. Use the consumer evidence below when evaluating
  those items. Avoid parallel designs for the same problem.

## P1 · Repeated needs or a concrete integration cost

### 1. Drag handles

Pointer capture and click counting exist. Multiple custom components still
track the initial grab offset, movement threshold, axis constraints, preview
and termination. Try a small helper in pert-ui with a hit area independent
of the visible grip. Let the host constrain or snap positions and authorize
the final write. Support keyboard adjustment and a fine step.

**Check.** Grab a vector control point off center at two zoom levels. It
should move by the pointer delta without jumping. Release should yield one
terminal result. Escape, capture loss or revoked permission must leave no
committed edit. A short click must remain a click.

### 2. Live value feedback

`Tooltip` and `PartTooltip` serve hover help. The latter suspends its delay
while busy. V1 also needs immediate values while dragging, including outside
the original hit area. Evaluate a non-interactive popup anchored to a point
or rectangle, with changing text and placement near window edges.

**Check.** Drag a crop handle into every corner. Show both dimensions from
the first movement, preserve focus and pointer capture, and dismiss on
release or cancellation. Verify placement after zoom and window resize.

### 3. Geometry queries

V1 calculates distances to segments and positions along polylines. Studio
searches for the nearest handle. Evaluate public logical-coordinate helpers
for projection onto a segment, nearest point, distance along a polyline,
path containment, stroke hits and rectangle intersection. Start with the
operations used by two consumers. Keep hit tolerance in logical screen pixels.

**Check.** A connector should be selectable within five logical pixels at
different zoom levels. Include zero-length segments, corners and equal-distance
candidates. Confirm drawing and hit testing agree after panning.

### 4. Rectangular selection

`ListSelection` handles ordered items. V1 and the diagram editor example
implement spatial selection themselves. Try a helper for drag bounds, preview,
containment versus overlap and selection modifiers. The host supplies stable
keys and the geometry of selectable objects.

**Check.** Drag in all directions across partially covered shapes. Verify
replace, add, subtract and cancel. A short drag must never both commit a
selection and clear it as a click. Reordering objects must preserve identity.

### 5. Editable curves

Use an image tone curve and an animation easing editor as independent probes
for extras. Try points with stable keys, constrained movement, insertion,
deletion, straight and stepped segments, Bézier handles, optional grid,
axis labels and baseline fill. Let the host choose interpolation, ordering,
constraints and transaction boundaries. First compose items 1–4.

**Check.** Lock endpoints in one editor and allow free movement in the other.
Move a point, insert a point, then cancel a handle drag. Check focus, keyboard
access, unchanged neighboring identities and one accepted edit per gesture.
Keep the example if the shared value lies entirely in smaller helpers.

### 6. Interactive plots

`Trace` already summarizes dense live data per pixel column. Analysis and
comparison also need static or irregular series, shared axes and cursor
readout. Probe an extras plot with lines, points, bars, ranges, filled areas,
legends, reference marks, linear and logarithmic scales and linked cursors.
Evaluate reuse of the existing reduction logic before introducing new storage.

**Check.** Compare two sensor recordings with different sample times. Zoom
one plot and read both at the same domain coordinate. Preserve a narrow
extremum and a visible gap in missing data. Compare frame cost and memory
with a hand-painted baseline at the same viewport and data size.

### 7. Numeric controls

`DragControl`, `DragFace`, `Knob`, `Fader` and number inputs cover common
cases. Studio's progressive dial separates the valid domain, displayed
working range and warning band. Evaluate that separation independently of
appearance. Consider reference marks, a secondary read-only position and
an out-of-range indicator. Reuse `Fader::markers` where sufficient.

**Check.** Enter a valid value above the displayed range. Preserve the exact
value, indicate its location and resume dragging from its extended position.
Reject invalid input. Separately compare V1's accumulated wheel deltas with
pert-ui's focused, per-event stepping on a wheel and precision touchpad.
Retain existing defaults pending evidence about accidental changes.

### 8. Controlled inline controls

`ToolWindowController::expanded_binding` supplies a read-only signal.
`InlineToggle` accepts writable state or a parameter. Studio mirrors state
and defers synchronization. Try the controlled pattern already available on
`Toggle` with an inline button that reports intent while the owner supplies
the displayed state. Evaluate other controls individually.

**Check.** Restore a collapsed panel before the first flush. Its button must
show closed, open it on the first click and follow reset. A refused request
must preserve the owner's state. Compare with Studio's
`replacement_switches_commands_only_after_the_original_closes`.

### 9. Table editing

`Table` already has an active column, row selection, cell editors and edit
sessions. V1 uses direct entry and advances after some edits while retaining
the cursor after others. Evaluate configurable movement after confirmation,
frozen columns and an external row indicator. Grouped column headers are
deferred until a concrete need arises. The same applies to copying and pasting
cell ranges (D2 and D3). Range selection (D1), horizontal virtualization and transactions
across cells overlap existing follow-ups.

**Check.** In an inventory sheet, type directly, try an invalid edit,
confirm a valid edit, cancel another and select a
rectangle across editable and read-only columns. Verify cursor movement, refusal and
focus. Scroll horizontally with a frozen identifier column. Moving an external
execution marker must leave the edited cell and draft untouched.

## P2 · Evaluate with the next relevant workflow

| Candidate | Existing support and possible improvement | Observable check |
| --- | --- | --- |
| 10. Coordinated viewports | Compose shared scroll signals, `AxisMapping`, `ZoomView` and `ScrollbarGeometry` first. Explore shared visible bounds if sibling views drift. | Resize a project schedule with a fixed gutter, ruler and detail pane. Zoom around the pointer and verify aligned marks with independent vertical positions. |
| 11. Edge scrolling | A small helper could derive velocity from edge distance, permitted axes and elapsed time during direct manipulation. | Hold a selection drag near an edge without moving the pointer. The view should advance smoothly, preserve the document anchor and stop immediately on cancellation. |
| 12. Decorations | Compose corner badges, warnings and read-only indicators around existing controls. Separate visual overlays from hoverable parts. | Put two indicators on a compact control. Verify their help and preserve the control's hit area, focus and layout at different densities. |
| 13. Two-handle range slider | Evaluate a continuous or stepped interval with individual handles, optional minimum separation and whole-range movement. | Edit a price filter by pointer and keyboard. Reach both handles at coincidence, preserve ordering and cancel a range move. |
| 14. Meter extensions | `LevelMeter` supports orientation, color and peak hold. Probe bands, reference marks, a secondary reading, resettable warnings and compact grouping in extras. | Show temperature and load with different thresholds. Distinguish stale readings from zero and reset a warning without altering the source. |
| 15. Text decorations | Evaluate host-supplied spans, diagnostic underlines, gutter marks and caret-anchored suggestions in the optional document editor. Consider indentation and bracket matching separately. | In a JSON editor underline an error after multibyte text. Edit before the error, discard stale diagnostics and reveal the new span after revalidation. |
| 16. Following appended data | The log explorer combines reveal requests and application state. Evaluate a reusable follow policy alongside incremental list updates. | Append rows at the end, scroll up, append again and resume. Preserve the reader's position while paused and indicate unseen rows. |
| 17. Diagram editing helpers | Try group motion, alignment guides, snapping, connection previews and routing in the diagram example. Keep graph validity and automatic layout with the host. | Move a group, align it with another shape and cancel a connector drag. Preserve offsets and leave the graph unchanged after cancellation. |
| 18. Clipped text inspection | Previously deferred by the maintainer. Keep deferred. Wrapped text can exceed its box without the ellipsis-specific truncation signal. | If reopened, compare fitting and clipped wrapped labels in equal boxes using the layout checks fixture. Distinguish clipping from intentional ellipsis. |

## P3 · Gather evidence before proposing an API

| Candidate | Probe | Observable check |
| --- | --- | --- |
| 19. Mixed property values | Inspect multiple shapes with different widths, visibility and colors in `PropertyGrid`. | Distinguish mixed, empty, invalid and read-only values. Focusing alone must leave every object untouched. Confirming a common value must apply only to eligible objects. |
| 20. Overview navigator | Draw simplified document bounds and a draggable viewport in a large diagram or image editor. | Click to navigate, drag to the document edge and resize the main view. The overview must remain aligned and usable when the whole document fits. |

## Suggested evaluation order

1. Probe geometry, handles, live feedback, rectangular selection, edge
   scrolling and the controlled inline button with current public APIs.
2. Compare numeric working ranges, decorations, range sliders and meters
   in a technical settings panel.
3. Build independent curve and plot examples over the successful primitives.
4. Revisit table editing, text diagnostics and growing collections with the
   corresponding application workflows. Keep deferred work separate.

For each candidate record the consumer, smallest composition tried, observed
failure or duplication, result of the check and recommended disposition.
Useful outcomes include documenting an existing composition, retaining an
example, opening a scoped design, deferring or declining the request.

Prefer a library addition when independent applications can share the same
behavior without exposing their domain rules. Check keyboard access, focus,
capture loss, permissions, inspection and resize behavior where relevant.
Keep the solution local when the shared code is small or the proposed API
would need application-specific policy to be useful.
