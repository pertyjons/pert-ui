# Evaluation and plan: General editor capabilities

Status: Done (2026-12-21, steps 0–11 complete).

See the [execution order](#recommended-execution-order) for outcomes and
the [mixed properties probe](#mixed-properties-probe) for the final decision.
The original priorities and estimates below are historical.

pert-ui, 2026-12-17 · Codebase evaluation of [studio-editor-gaps.md](studio-editor-gaps.md)
(reviewed against `b34478f` and the in-progress example-package move, including an
independent read-only review by Claude).

This document evaluates each proposal in [studio-editor-gaps.md](studio-editor-gaps.md)
against the current codebase, [architecture](../../docs/architecture.md),
[contracts](../../docs/contracts.md), [follow-ups](../follow-ups.md) and [AGENTS.md](../../AGENTS.md).
No API, dependency or schedule is approved by this evaluation; it records priorities,
domain boundaries, contract tensions and a probe-first order of work.

**Status 2026-12-18:** the example-package move (step 0, `50d36f5`) and the general
helpers H1 and H2 (step 1, 0.3.183) are done. Step 2 added the controlled
`InlineToggle` (#8). See the [inventory and results](editor-primitives.md#results-on-2026-12-18)
for steps 3 and 4. Step 5 added H3 and H4. The proposal assessments below
describe the earlier baseline.

**Guiding rules:**

1. **No DAW or domain specialization.** Every library addition must serve unrelated
   desktop applications (image/vector editors, CAD, spreadsheets, telemetry/monitoring
   tools, code/config editors) without encoding musical rules, units, document
   transactions, graph validity or application-owned latches.
2. **Probe first for complex behavior.** Most candidates in
   [studio-editor-gaps.md](studio-editor-gaps.md) are proposed experiments. Use two
   independent consumers for new controllers and shared interaction policy.
   Small geometry and interaction helpers may also cover adjacent cases with
   a clear contract. Record the smallest
   composition tried with current public APIs, what existing code or pattern it
   retires (per [AGENTS.md](../../AGENTS.md)) and a clear stop condition.
3. **Realistic scope estimates.** Estimates in the table separate **implementation
   code** from **total volume including tests, rustdoc, `api/` listings, gallery
   updates and changelog**, which typically dominate in this repository.

---

## Summary table of all proposals

| # | Proposal | Recommended home / disposition | General value | Priority | Estimated effort (impl / total incl. tests & docs) |
|---:|---|---|---|---|---|
| 8 | Controlled `InlineToggle::controlled(bool, ...)` | `pert-ui-widgets` | **Very high** — parity with `Checkbox`/`Toggle`, no contract change | **Done (step 2)** | **Very small** (~60–90 LOC / ~250–350 total) |
| 1 | Drag handles (small pointer-drag helper, not `DragSession`) | **Probe first** -> `pert-ui-runtime` (`component`) if proven | **High** — crop handles, vector points, diagrams, grips | **P1 (Probe -> extract)** | **Medium** (~200–350 LOC / ~700–1,100 total) |
| 2 | Live value feedback during drags | **Probe existing `SurfaceKind::Tooltip` first** -> `PartTooltip` mode or new `SurfaceKind` | **High** — immediate readout near window edges during drags | **P1 (Probe -> decide)** | **Medium** (~250–450 LOC / ~800–1,400 total; higher for a new `SurfaceKind`) |
| 3 | Geometry queries (**segment, polyline, `Rect`**; defer `Path`) | `pert-ui-scene` | **High** — pure 2D hit testing in logical pixels | **P1 (Scoped)** | **Small–Medium** (~200–350 LOC / ~600–1,000 total; `Path` deferred) |
| 11 | Edge scrolling during pointer-captured drags (separate from internal D&D cleanup) | **Probe first** -> small helper in `pert-ui-widgets` or `pert-ui-runtime` | **Medium–High** — canvases, lists, cropping near viewport edges | **P1/P2 (Probe)** | **Small** (~120–220 LOC / ~400–650 total) |
| 4 | Rectangular selection (marquee) | **Probe in examples first** — thin helper or retain as example | **Medium** — small core (normalized rect + set op) | **P1/P2 (Probe)** | **Small** (~120–220 LOC / ~350–600 total) |
| 7a | Reference marks on `Knob` (and optionally `Slider`) | `pert-ui-extras` (`Knob`) / `pert-ui-widgets` | **Medium–High** — direct parity with `Fader::markers` | **P2** | **Small** (~60–120 LOC / ~250–400 total) |
| 7b | Secondary read-only position (`snapshot.effective`) in `DragFaceState` | `pert-ui-widgets` + `pert-ui-extras` | **High** — wires up existing `ParameterHost::set_effective` | **P2** | **Small–Medium** (~150–280 LOC / ~500–850 total) |
| 7c | Separate displayed working range + warning band on numeric controls | **Needs maintainer decision** (library vs custom `DragFace`/component) | **Medium–High** — affects drag, keys, wheel, paint and inspection | **Decision first** | **Large** (~500–900 LOC / ~1,500–2,500 total) |
| 7d | Accumulated wheel deltas for precision touchpads | **Experiment** on `DragControl` / `Slider` | **Medium** — smoother touchpad input without changing focus rules | **P2 (Experiment)** | **Small** (~80–150 LOC / ~250–450 total) |
| 12 | Decorations (corner badges / overlays) | `pert-ui-widgets` (needs clipping/overflow decision first) | **Medium–High** — no general overlay/badge wrapper exists today | **P2** | **Medium** (~200–350 LOC / ~650–1,000 total) |
| 13 | Two-handle range slider (`RangeSlider`) | `pert-ui-extras` | **Medium–High** — price filters, time windows, histograms | **P2** | **Medium–Large** (~450–700 LOC / ~1,400–2,200 total) |
| 14 | Meter extensions (**threshold bands, reference marks, secondary reading**; keep latch in host) | `pert-ui-extras` (or narrow builders on `LevelMeter`) | **Medium** — temperature, CPU load, battery, telemetry | **P2** | **Medium** (~250–450 LOC / ~800–1,300 total) |
| 9a | Table editing part 1: configurable **Enter** advance + keyed row decoration | `pert-ui-widgets` (`Table`) | **High** — Tab already advances; covers sheets and debuggers | **Implemented** | Shared markers and table navigation |
| 9b | Table editing part 2: frozen leading columns | `pert-ui-widgets` (`Table`, separate design) | **High** — wide data grids (affects reorder, resize, reveal, h-scroll, hit testing) | **Implemented** | Frozen positions with a shared scrolling region |
| 9c | Table editing part 3: cell ranges | `pert-ui-widgets` (`Table`, aligned with `follow-ups.md`) | **High** — selection across rows and columns | **Implemented** | Selection only |
| 15a | Text decorations in `Document` (**paint-only**: spans, diagnostics, gutter marks) | `pert-ui-extras` (`document`) | **High** — makes `Document` viable as a code/JSON/script editor | **[Implemented](document-decorations.md)** | See the document contract |
| 15b | Caret-anchored suggestion list | `Document::completion_provider` in extras | **Medium–High** | **Implemented** | [Text editor](../../examples/text-editor/) |
| 6 | Interactive plots | [`pert-ui-extras` (optional `plot` feature)](interactive-plots.md) | **High** — science, sensor comparison, profiling | **Implemented** | [Release study](../plot-probe/README.md) |
| 16 | Following appended data | `pert-ui-widgets` (`VirtualList`) | **Medium** — logs, terminals, activity feeds | **Implemented** | Incremental append remains separate |
| 5 | Editable curves (tone curve / animation easing) | **Examples / probes first** on top of #1–#4 | **Medium** — high domain-policy risk; good integration probe | **P3 (Example first)** | **Large** (~500–800 LOC as example; ~2,000–3,500 total as extras control) |
| 19 | Mixed property values | [Multi-selection inspector](#mixed-properties-probe) | Multi-object editing | **Probe complete** | Host composition |
| 20 | Overview navigator (minimap) | [Gallery and interval editor](editor-primitives.md#overview-probe) | **Low–Medium** | **Probe complete** | Host composition with existing mappings |
| 17 | Diagram editing helpers (snapping, alignment guides, connection preview) | **New example work in `examples/diagram-editor`** | **Low–Medium** — absent from example today; routing belongs in host | **P3 (Example)** | **Medium** (~300–600 LOC in example) |
| 10 | Coordinated viewports | **Composition first** (no new API now) | **Low** — `ScrollArea` already has shared `Signal<Length>` + `show_scrollbars(false)` | **Defer** | **Minimal** (~0 library LOC now) |
| 18 | Clipped text inspection | **Keep deferred** | **Low (now)** — explicitly deferred by maintainer 2026-12-16 | **Deferred** | **Small** (~80–150 LOC / ~300 total if reopened) |

---

## Codebase analysis and contract findings

### Prerequisite (Step 0, done in `50d36f5`)

The example-package move (`examples/*`) landed first so
the validation targets (`examples/diagram-editor`, `examples/interval-editor`,
`examples/log-explorer`, etc.) are stable before probes begin.

---

### Phase 1 (P1) — One immediate parity win + coordinated direct-manipulation probe

#### #8. Controlled `InlineToggle` — done (`bool` only)

- **Current code:** `Checkbox::controlled` and `Toggle::controlled` in
  [choice_controls.rs](../../crates/pert-ui-widgets/src/controls/choice_controls.rs) use
  `control_binding::Controlled(bool)` in
  [control_binding.rs](../../crates/pert-ui-widgets/src/shared/control_binding.rs).
  [inline_controls.rs](../../crates/pert-ui-widgets/src/controls/inline_controls.rs) already
  uses the same `Rc<dyn ValueBinding<bool>>` seam.
- **Contract boundary:** Per [contracts.md](../../docs/contracts/data-ownership.md#controlled-controls),
  a controlled control's displayed value changes *only* through redescription. Adding
  a `ReadSignal<bool>` constructor to `controlled` would alter that contract and mix
  controlled and bound semantics.
- **Result:** `InlineToggle::controlled(checked: bool, name, on_change)` works with
  `Dynamic` over `ToolWindowController::expanded_binding`. The [workspace
  test](../../crates/pert-ui/tests/surfaces/tool_windows.rs) covers pre-flush
  restoration, clicks and reset. The [controlled control
  tests](../../crates/pert-ui/tests/controls/controlled.rs) cover refusal.
- **Retires / stop condition:** Retires mirrored `Signal<bool>` state and deferred
  post-mount sync for controlled toolbar toggles. Stop there if `Dynamic` +
  `InlineToggle::controlled` satisfies restoration before the first flush, toggle
  clicks and layout reset.

#### #1, #2, #3 (scoped), #4 and #11 — probe together before extracting APIs

Probe these together in **two independent consumers**:
[examples/diagram-editor](../../examples/diagram-editor/) and the [interval grid](../../examples/interval-editor/),
using today's public facade first. A tone curve is a later independent check.
Extract shared behavior without domain policy. Follow the [inventory](editor-primitives.md)
for small complementary operations and the order of the probes.

##### #1. Drag handles (pointer-drag helper)

- **Current code:** The library already has `ActivationState`
  ([activation.rs](../../crates/pert-ui-runtime/src/input/activation.rs)), `ClickCounter`,
  `DRAG_THRESHOLD`, public `ScrollbarGeometry`/`ScrollbarGrab`
  ([scrollbar.rs](../../crates/pert-ui-widgets/src/shared/scrollbar.rs)), and internal drags in
  `SplitPane`, `Table` dividers and `ColorPicker`. Both editors use `DRAG_THRESHOLD`.
  The diagram canvas does not use `Permission`. The
  [interval editor](../../examples/interval-editor/src/main.rs)
  maps its lock to a `Permission` through `IntervalGrid::editable`. The
  [grid](../../examples/interval-editor/src/grid.rs) cancels an active edit when
  that permission is revoked. Use this case to test cancellation.
- **Required invariants if extracted:**
  - **Coordinate spaces:** Measure the movement threshold (`DRAG_THRESHOLD`) in
    *window pixels*, but keep the grab anchor/offset in *content space* so zoom and
    edge scrolling do not cause jumps.
  - **Synthetic refresh moves:** The runtime replays the last pointer move after
    layout. A helper that invalidates on an unchanged result can prevent a flush from
    settling.
  - **Naming:** Avoid `DragSession` (collides conceptually with drag and drop:
    `DragPhase`, `DragEvent`).
- **Retires:** Duplicated press/slop/move/cancel boilerplate in custom canvases such
  as [examples/diagram-editor/src/canvas.rs](../../examples/diagram-editor/src/canvas.rs).

##### #2. Live value feedback during drags

**Result.** [`DragTooltip`](../../crates/pert-ui-widgets/src/overlays/popover/drag.rs)
shares the existing tooltip surface, panel and placement. The gallery
replaces its manual panel with this helper. It exercises both a fixed
point and a moving pointer. The owner still handles Escape and capture.

- **Current code:** `help_press` in
  [pointer.rs](../../crates/pert-ui-runtime/src/runtime/pointer.rs) dismisses help only
  on `PointerKind::Press`, *before* the press reaches its target. A custom owner can
  therefore already show a `SurfaceKind::Tooltip` child on the first drag move and
  position it with `ArrangeContext::set_help_anchor`.
- **Actual gaps in current code:**
  1. `PartTooltip` ([popover.rs](../../crates/pert-ui-widgets/src/overlays/popover.rs)) enforces
     a 500 ms `HelpTimer` and hides help while `busy == true`.
  2. **Escape interception:** [commands.rs](../../crates/pert-ui-runtime/src/runtime/commands.rs)
     lets shown `SurfaceKind::Tooltip` consume an unmodified `Escape` *before* the
     focused component sees it, so an owner using `SurfaceKind::Tooltip` must cancel
     its drag inside `dismiss_surface(Escape)`. Pressing another mouse button during
     the drag also triggers `help_press` and dismisses the surface.
- **Action:** Probe `SurfaceKind::Tooltip` first in the drag probe. Then choose
  between an immediate mode on `PartTooltip` and a dedicated `SurfaceKind`. A new
  `SurfaceKind` must explicitly specify Escape routing, secondary button presses,
  modal admission, stacking order, coexistence with hover help and side stability
  near window edges.

##### #3. Geometry queries (`pert-ui-scene`)

- **Current code:** [display_list.rs](../../crates/pert-ui-scene/src/display_list.rs)
  provides `Rect::contains` and `Rect::intersection`, and since 0.3.183 (H2)
  `center`, `inset`, `offset`, `from_corners` and `union`; `Point` has `offset` and
  `distance`. Curve flattening in
  [geometry/raster.rs](../../crates/pert-ui-scene/src/path/raster.rs) is private,
  fallible and parameterized by physical-pixel tolerance.
- **Scoped action:** Start with picking and selection queries in logical
  coordinates:
  - `Rect::intersects` / `Rect::contains_rect`
  - Point-to-segment projection and distance (handling zero-length segments and ties)
  - Nearest point and distance along a polyline
- **Defer:** `Path::contains` and `Path::stroke_contains` wait until two consumers
  need them; they require an explicit scale/tolerance, a fallible error path and a
  cost bound.

##### #11. Edge scrolling during pointer-captured drags

- **Current code:** `AUTOSCROLL_ZONE`, `AUTOSCROLL_STEP` and `AUTOSCROLL_INTERVAL`
  are already shared constants from
  [virtual_list.rs](../../crates/pert-ui-widgets/src/collections/virtual_list.rs). Three widgets
  (`VirtualList`, `Table`, `tool_windows/stripe`) repeat the depth ramp while `Tabs`
  uses constant speed, and all four tick *only* while `cx.drag_active()` (drag and
  drop).
- **Action:** Keep any internal D&D cleanup separate from a public helper for
  pointer-captured gestures (changing existing D&D to time-based velocity would alter
  current behavior). Probe a small captured edge-scroll helper in `diagram-editor`
  first, verifying smooth edge advance, preserved document anchor and immediate stop
  on cancellation.

##### #4. Rectangular selection (marquee)

- **Current code:** [examples/diagram-editor/src/canvas.rs](../../examples/diagram-editor/src/canvas.rs)
  implements a local rubber band; [list_selection.rs](../../crates/pert-ui-widgets/src/collections/list_selection.rs)
  covers ordered 1D collections only.
- **Action:** Probe alongside #1 and #3 in two consumers. Because the core is a
  normalized rectangle, an overlap/containment check and a set operation, retain it
  as example code unless a genuinely reusable contract emerges.

---

### Phase 2A (P2) — Settings-panel controls (consumer-driven)

#### #7. Numeric controls — split into four independent items

`DragControl` ([numeric_controls.rs](../../crates/pert-ui-widgets/src/controls/numeric_controls.rs))
uses one normalized position from `ParameterSpec` across dragging, keyboard steps,
wheel steps, painting and inspection. Meanwhile,
[parameter_binding.rs](../../crates/pert-ui-runtime/src/parameter_binding.rs) already
provides `ParameterHost::set_effective` and `snapshot.effective`, a read-only overlay
that may lie outside the editable domain.

- **7a. Reference marks on `Knob` (and optionally `Slider`):** Small, direct parity
  with `Fader::markers` ([fader.rs](../../crates/pert-ui-extras/src/fader.rs)).
- **7b. Secondary read-only position in `DragFaceState`:** Build on `snapshot.effective`.
  `DragFaceState` is `#[non_exhaustive]`, so adding an optional secondary position is
  compatible and domain-neutral (e.g., setpoint vs measured value).
- **7c. Separate displayed working range + warning band:** **Requires an explicit
  maintainer decision first.** It is not presentation-only: drag, keys, wheel, paint
  and inspection all depend on `ParameterSpec` normalization, and rescaling or
  extending travel during editing conflicts with the preference for one fixed mapping
  (leaving specialized scales to a custom `DragFace` or component).
- **7d. Accumulated wheel deltas:** Run as an isolated experiment comparing mouse
  wheels and precision touchpads while preserving the focused-only default pending
  evidence against accidental changes.

#### #12. Decorations (corner badges / overlays)

- **Current code:** [crates/pert-ui-widgets/src/lib.rs](../../crates/pert-ui-widgets/src/lib.rs)
  has no general overlay/badge wrapper around existing controls.
- **Prerequisite design decision:** Containers clip children to their allocation.
  Decide whether a badge sits inside the control's bounds, reserves margin or paints
  beyond bounds, and verify how hoverable badges with tooltips coexist with control
  hit areas and focus rings across all `Density` presets.

#### #13. Two-handle range slider (`RangeSlider`)

- **Home:** `pert-ui-extras` (alongside `Knob` and `Fader`), when a settings-panel
  probe motivates it. Continuous or stepped `(start, end)` over `Signal<(T, T)>` (and
  optionally controlled form), optional minimum separation, whole-range dragging,
  keyboard and pointer reachability when handles coincide, cancellation and
  inspection.

#### #14. Meter extensions

- **Current code:** `LevelMeter` in
  [live_widgets.rs](../../crates/pert-ui-widgets/src/controls/live_widgets.rs) stays intentionally
  minimal.
- **Domain boundary:** Threshold bands (`ColorRole` ranges), reference marks and a
  secondary reading are general telemetry concepts (temperature, CPU load, battery).
  **Keep resettable warning latches in the host** — a latched warning is
  application state and closely resembles an audio clip indicator.

---

### Phase 2B — Major tracks requiring separate scoped designs (per `follow-ups.md`)

1. **#9. Table editing** ([table.rs](../../crates/pert-ui-widgets/src/collections/table.rs),
   [table/editing.rs](../../crates/pert-ui-widgets/src/collections/table/editing.rs)):
   - **9a implemented:** `Table::enter_advance` shares Tab traversal or stays
     in one column, using the edited key after sorting. List, tree and table
     controllers share `set_row_markers`. The gallery demonstrates both.
   - **9b implemented:** Freeze leading column positions. Keep the existing rules for
     movable runs and resize permissions. Reordering changes which keys occupy
     those positions. Narrow tables should release trailing frozen positions
     temporarily so the remaining columns stay reachable. Header hit testing,
     row clipping, focus and reveal must use the same split.
   - **Deferred 2026-12-20:** Grouped column headers are outside the current
     plan. Revisit only when a concrete application needs them.
   - **9c / D1:** Select a rectangle by dragging or extending from an anchor
     with Shift and the arrow keys. Try it in Inventory and the gallery.
     Use the virtual list for row hit testing, capture and scrolling so
     recycling the starting row cannot end a gesture. Use the same frozen
     boundary for painting, horizontal scrolling and picking the end cell.
     Keep row commands tied to row selection. Expose both corners by key
     without constructing every cell in the rectangle.
     Publishing rows again (including filters and row or column reordering)
     or opening an editor clears the rectangle and ends capture. Focus loss,
     hiding and unmount end capture but keep the controller selection.
   - **Deferred 2026-12-20:** D2 (copy a rectangle) and D3 (paste a rectangle,
     including validation and refusal) are outside the current plan. Revisit
     each only when a consumer needs it. Single-cell editing stays independent.
2. **#15. Text decorations in `Document`**
   ([document/control.rs](../../crates/pert-ui-extras/src/document/control.rs)):
   - **15a implemented.** [Document decorations](document-decorations.md)
     color text, underline diagnostics and mark numbered paragraphs. Only a
     matching revision is painted. Selection and layout remain independent.
   - **15b implemented.** The [text editor](../../examples/text-editor/) supplies
     nearby words through [document completion](../../docs/contracts/text-drafts.md#document-completion).
     A separate `Popover` or `QuickPick` would take focus. The mounted editor
     already has the arranged caret, input session and undo history. Painting
     and hit testing the list there keeps the existing focus and edit path.
     The `word_completions` adapter offers suffixes through the same provider
     as application-defined edits. The provider supports
     member triggers and whole-token replacement with a separate signature
     and caret position. The host owns parsing, vocabulary and ranking.
     No runtime changes are needed.
3. **#6. Interactive plots** ([completed design](interactive-plots.md)):
   - **Implemented.** The [shared records example](../../examples/plot-records/)
     links selection and edits across a table, list and custom plot. The shared
     widget supports logarithmic axes, gap-preserving reduction and linked views.
   - The [release study](../plot-probe/README.md) and [native measurements](../../docs/verification.md#native-evidence)
     support closing #6. Further backend and latency measurements are optional.
4. **#16. Following appended data**:
   - **Implemented:** List, table and tree controllers expose
     `scroll_position()` and `set_follow_end`. The gallery and Log Explorer
     demonstrate pause and resume in displayed order. Incremental source
     updates remain separate in [follow-ups.md](../follow-ups.md).

---

### Phase 3 (P3), Examples and Deferred items

- **#5. Editable curves:** Start with two unrelated examples (image tone curve and
  animation easing) over Phase 1 primitives. Keep interpolation and point-ordering
  rules out of any shared API.
- **#17. Diagram editing helpers:** New example work in
  [examples/diagram-editor](../../examples/diagram-editor/) (snapping and alignment
  guides do not exist there yet). Keep graph validity and routing in the host.
- **#19. Mixed property values:** `SemanticValue` in
  [diagnostics.rs](../../crates/pert-ui-runtime/src/tooling/diagnostics.rs) has only
  `Bool(bool)`. An indeterminate `Checkbox` therefore requires a versioned inspection
  schema change and a defined rule for what activating a mixed checkbox proposes.
  Probe in a multi-object inspector first; keep `PropertyGrid`
  ([property_grid.rs](../../crates/pert-ui-widgets/src/collections/property_grid.rs)) model-free.
- **#20. Overview navigator (minimap).** The [overview probe](editor-primitives.md#overview-probe)
  is complete. In the [gallery](../../apps/gallery/src/pages/layout/composition.rs),
  two `ViewTransform`s map the sheet and visible rectangle. Click to center,
  drag to pan, or press Escape to restore the previous view. The
  [interval editor](../../examples/interval-editor/README.md) pans each timeline
  independently without seeking. Both hosts own their bounds and navigation
  rules, so neither needs a shared controller or new `ZoomView` notifications.
- **#10. Coordinated viewports:** Defer; compose shared `ScrollArea` `Signal<Length>`
  axes, `show_scrollbars(false)` (verified in
  [interval-evaluation.md](interval-evaluation.md)) and `AxisMapping` first.
- **#18. Clipped text inspection:** Keep deferred per the maintainer's 2026-12-16
  decision.

---

## Additional general helpers (H1–H4)

Added 2026-12-17 after a search at `50d36f5` for code that the examples, the gallery
and the tests already repeat. These are not proposals from
[studio-editor-gaps.md](studio-editor-gaps.md). Names and signatures below are
sketches, not available APIs.

| # | Helper | Home | Priority | Retires |
|---:|---|---|---|---|
| H1 | Pointer and drag input in the test `Driver` | `pert-ui-runtime` (`testing`) | Done in 0.3.183 | Local `pointer`, `click` and `drag` helpers in tests and example sessions |
| H2 | Everyday `Rect` and `Point` operations | `pert-ui-scene` | Done in 0.3.183 | Private `inset` copies and hand-written center and distance arithmetic |
| H3 | List rows from ordinary data | `pert-ui-widgets` | Done in step 5 | Small `ListItems` implementations over a vector |
| H4 | Ordering rows by a `TableSort` | `pert-ui-widgets` (`Table`) | Done in step 5 | Direction branching in each sorted table |

### H1. Pointer and drag input in the test driver

Done in 0.3.183: `Driver::pointer`, `click_at`, `drag` and `begin_drag`, which returns a
`PointerDrag`. Each event settles; dropping an unfinished drag cancels it and releases the
button. A drag stays with the window it began in, and `cancel` refuses a held Escape.

At the maintainer's request existing tests, examples and gallery code moved over wherever
the helpers fit, not only code changed for other reasons. `Runtime::pointer_input` remains
where a test checks input before a flush, an exact event sequence or an exact time, and
where a window loop or an example owns the clock. Keep it there: such a test stays green
with the driver but no longer checks its point.

### H2. Everyday geometry operations

Done in 0.3.183: `Rect::center`, `inset`, `offset`, `from_corners` and `union`, and
`Point::offset` and `distance`. `union` and `from_corners` were included at the
maintainer's request regardless of how many places use them. `from_corners` covers the
normalized rectangle in #4. `Painter::fill_triangle` keeps its own bounds calculation,
since rounding in two steps could admit a triangle that is too large. Steps 3–4 completed the
[rectangle, segment and polyline queries](editor-primitives.md#results-on-2026-12-18)
from #3. Path queries remain deferred.

### H3. List rows from ordinary data

**Result.** `DataSource::list_rows` replaces the diagram outline and gallery
track source implementations. `from_owner` borrows the nodes from a shared
diagram. The layout and testing guides use `table_rows`. The gallery shows
shared selection across a list and a table, sorted choices and a tree from
flat records. Filtering, grouping and sorting share the underlying records.
Keep the traits for indexed or generated collections, where a
linear reverse lookup would lose the benefit of the application's index.

- **Current code:** Every small list implements `ListItems`
  ([virtual_list.rs](../../crates/pert-ui-widgets/src/collections/virtual_list.rs)) with the same
  `len`, `key`, `build` and `text` over a vector, as the diagram editor's `Outline` and
  several gallery lists do.
- **Action:** Try an adapter built from the items, a key function and a row function,
  with optional search text. Rewrite the diagram outline and two gallery lists with it
  before settling the shape. Consider tables only if the list form proves useful.
- **Contract boundary:** The adapter implements `ListItems`, so list behavior does not
  change. The trait remains the advanced form for large, lazy or indexed sources; the
  adapter retires it for small in-memory lists. Keys come from item identity, never
  from the index.
- **Stop condition:** Drop it if the rewritten lists are not clearly shorter and as easy
  to read.

### H4. Ordering rows by a `TableSort`

**Result.** `TableSort::apply` replaces direction branching in Inventory
and Log Explorer. Rust's `Ordering::then` already expresses tie priority.
Log Explorer includes the ID comparison inside `apply`. Inventory uses
a stable sort and compares only the field.

`SortDirection::apply` shares direction handling with file metadata and
`TableSort`. `reversed` turns a header's current direction. `sorted_by`
collects small inputs for a choice binding or a collection, replacing a
manual collect and stable sort. The data owner chooses when to reorder,
how to compare values and whether to sort within groups. The gallery
shows a dynamic dropdown and the layout guide shares an order across
a list, a grid and choice controls.

- **Current code:** [log-explorer](../../examples/log-explorer/src/app.rs) and
  [inventory](../../examples/inventory/src/app.rs) each write the column match and the
  direction. Log Explorer breaks ties by line identity; Inventory relies on a stable
  sort, so its ties keep store order in both directions.
- **Action:** Try a small method on `TableSort` or `SortDirection` that applies the
  direction to a comparison and then breaks ties by row identity. Comparing columns and
  storing the order stay in the application.
- **Invariants:** Document whether ties keep their order when the direction is reversed,
  and test it. The two examples differ today: Log Explorer reverses its tie-break
  together with the column.
- **Stop condition:** Both examples use it and their session checks still pass.

---

## Recommended execution order

0. Done in `50d36f5`: the example applications are packages in `examples/`.
1. Done in 0.3.183: **H1** and **H2**.
2. Done: **#8** (`InlineToggle::controlled(bool, ...)`) with workspace restoration
   through `Dynamic` over `ToolWindowController::expanded_binding`.
3. Done. The diagram and interval editors exercised **#1–4** and **#11**.
   The tone curve provided an independent check.
4. Done. The [editor probes](editor-primitives.md#results-on-2026-12-18)
   yielded shared geometry and drag helpers. Selection policy stays in examples.
5. Done. **H3** and **H4** simplify the examples and the guide.
6. [Settings probes](settings-panel.md) implemented for **#7a–c, #12, #13 and #14**.
   **#7d** concluded with one step per event after the maintainer tried both devices.
7. **#16** implemented for virtualized collections.
8. **#9a** implemented in the table and virtualized collections.
9. **#9b** implemented for frozen leading columns.
10. **#9c / D1** implemented for cell selection. D2 and D3 deferred.
11. **#15a**, **#6**, **#15b** and the [**#20** overview probe](editor-primitives.md#overview-probe)
    are complete. **#19** is complete as an application example.

## Mixed properties probe

The [diagram editor inspector](../../examples/diagram-editor/src/properties.rs)
uses the public facade. Run it with
`cargo run --locked -p pert-ui-example-diagram-editor -- --properties --headless`.
The session starts with different widths, visibility and fills. It checks
focus and draft isolation, invalid proposals, stale selection revisions,
locked and unselected shapes, empty fill and read-only presentation.

The host projects the selection into a `PropertyGrid`. A single shape uses
`Checkbox::controlled`. Swapping buttons for that checkbox when a mixed value
became uniform moved keyboard focus away from the action. Multiple shapes now
keep Show and Hide mounted while the status label changes. The session checks
focus in both directions, the disabled checkbox and width of a locked shape,
and preservation of newer drafts after stale submissions. Locked shapes contribute
to the displayed aggregate, so confirming a common value can leave it mixed.
Width and color use separate text proposals with field status and Enter
confirmation. One update applies each proposal to eligible shapes.

Keep this policy in the host. This composition avoids a placeholder boolean
and a guessed first action. It needs no new controller, inspection schema
version or document format. Revisit a three-state checkbox if independent
consumers need a single focusable control and agree on activation and
inspection semantics. The example uses its own in-memory scene. It does
not add visibility or locks to persisted diagrams.
