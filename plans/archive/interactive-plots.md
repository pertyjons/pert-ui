# Interactive plots in pert-ui-extras

Status: Done (2026-12-20, Studio editor #6, implemented in `ffcf173c`).

The [shared records example](../../examples/plot-records/) connects table and list
selection to a plot. The [hand-painted baseline](../../examples/plot-records/src/dense.rs)
and the shared widget use the same mapping and reduction. The linked and
frequency examples exercise mixed layers, persistent labels and keyboard
navigation.

The [release study](../plot-probe/README.md) supports keeping the widget and
geometry cache in extras and the owned reduction adapter for custom painters.
The [native checks](../../docs/verification.md#native-evidence) include CPU/GPU
comparisons and offscreen Vulkan timings. The maintainer also reported manual
verification. Full backend comparisons and input-to-display latency measurements
remain separate follow-ups outside the Studio milestone.

The sections below preserve the original design and evaluation criteria.

## Consumer and scope

[Compare irregular sensor recordings](studio-editor-gaps.md#6-interactive-plots)
in two panels with different sampling times, y scales, widths and gutters.
Pan or zoom either panel, inspect both recordings at the same x and distinguish
a missing reading from a zero. Then overlay both in one panel and repeat.
A second probe uses logarithmic frequency, a magnitude line, a confidence
band, event points, interval bars and a reference level. Applications supply
units, formatting, analysis and data. A plot presents snapshots and navigates
them. Editing points, interpolation policies for editable curves, acquisition
and real-time transport stay outside this feature.

Keep the entire new surface under `pert_ui_extras::plot`, behind an opt-in
`plot` feature. Follow the [package boundaries](../../docs/architecture.md#package-boundaries).
Extras uses only the public facade with defaults disabled. Examples depend
directly on extras and the facade, opting into native startup themselves.
No base crate depends on extras. The plot replaces custom component work for
these comparisons. Hand painting remains available for specialized views.

## Reuse decisions from the source at 74d78ab6

| Existing code | Decision |
|---|---|
| [AxisMapping](../../crates/pert-ui-widgets/src/shared/axis_mapping.rs) and [interval timeline](../../examples/interval-editor/src/timeline.rs) | Compose the existing relative f64 mapping, ticks, pan and anchored zoom. Put domain conversion, log ticks and paired x/y geometry in extras. Keep the timeline's playback and timebase rules there. |
| [Parameter mapping](../../crates/pert-ui-core/src/family.rs) | Reuse the positive-domain invariant. A parameter's bounded f32 normalization loses offscreen values and precision required for f64 navigation. No new parameter or core API. |
| [Trace](../../crates/pert-ui-widgets/src/controls/live_widgets.rs) and [Gauge](../../crates/pert-ui-extras/src/gauge.rs) | Preserve their bounded live sources and freshness rules. Trace bins by retained sample index and tolerates breaks inside a column. Reuse its physical-column idea. A single reducer would change either gap semantics or placement. |
| [ZoomView](../../crates/pert-ui-widgets/src/layout/zoom_view.rs), [tone curve](../../examples/tone-curve/src/main.rs) and [projection](../../crates/pert-ui-scene/src/path/projection.rs) | Reuse WheelGesture, DragTracker, capture and point projection for screen-space proximity. ZoomController serves one mount with a uniform transform. A shared domain window must work across different panel sizes. |
| [Painter paths](../../crates/pert-ui-runtime/src/painting/paths.rs), [shadows](../../crates/pert-ui-runtime/src/painting/shapes.rs) and [paint contract](../../docs/rendering-platform.md#gradient-paints) | Reuse the public drawing primitives and clipping. Share paint resolution across marks, references and legends. Keep the renderers unchanged. |

First try the mapper and cursor lookup as example-local helpers in the
baseline and a custom inspector. Compare gesture math with the timeline
and tone curve. Promote only operations useful to both probes through
extras. Public examples then use that surface. No new base widget APIs.
A common internal implementation for every plot layer is required from day one.

## 6a.0 Shared records for collections and plots

Start with the existing [DataSource](../../crates/pert-ui-widgets/src/collections/rows.rs).
It owns a UI-local snapshot of records. Clones share storage. Its
`list_rows` (lists and grids), `table_rows` and `tree_rows` adapters build
presentation sources. Those sources do not expose the original typed
records. Keep the snapshot in the application and project from it directly.
This works for offscreen records without mounting rows, parsing formatted
cell text or treating a column index as a field. See the existing
[shared selection example](../../apps/gallery/src/pages/data.rs).

The headless example compares `PlotSeries::line` over an iterator with
`PlotSeries::line_from` taking `&DataSource<T>` and a field projection.
Both plot constructors return `PlotError` on invalid input. The host
supplies stable series IDs and row keys.

```text
let data = DataSource::new(measurements);
let rows = data.filtered(|m| m.enabled);
let table = rows.sorted_by(direction, compare_temperature)
    .table_rows(key, cell);
let list = rows.list_rows(key, label);
let temperature = PlotSeries::line_from(temp_id, &rows, |m| (m.time, m.temperature))?;
let target = PlotSeries::line_from(target_id, &rows, |m| (m.time, m.target))?;
let data = PlotData::new([temperature, target])?;
```

- Accept ordinary vectors through `DataSource::new` and slices in a shared
  owner through `from_owner`. Compare a direct iterator input for one-off
  plots. Keep one path into validated `PlotSeries` and `PlotData`. Preserve
  direct numeric input for callers that already have samples. Keep an
  indexed or lazy source trait deferred until a measured use case needs it.
- Try multiple fields with a common x accessor, independent lists with
  different record types and sampling times, and one series per
  `grouped_by` key. Retain the application's mapping from group key to
  `PlotSeriesId` across reordering. Distinguish temporary filtering from
  removal and mint a fresh ID on recreation. Start with lines and selection.
  In 6b apply the same projection rules to points, bands, areas and
  interval bars. References need no rows.
- Project in the plot view's order. Reject duplicate or decreasing x
  even across runs. Keep a chronological view separate from the table's
  user-sorted view, sorting explicitly by x if needed. A shared
  application filter determines membership
  before the views diverge. A widget's internal filter or scroll position
  does not change the graph. Filtering removes records. If omissions
  represent gaps, split the original input into consecutive retained runs
  and use `PlotSeries::line_runs`. The simple
  `line_from` projects one continuous sequence.
- For reactive data, prepare a replacement from the latest typed snapshot
  when inputs change, including accepted edits. Validate the whole projection
  before publishing to the signal used by `Plot::bound`. Report failures
  with series and record context and keep the last valid publication.
  Reuse samples across pan, zoom, hover and table-only sorts. Measure
  projection time and numeric storage separately from rendering. Sharing
  records does not eliminate allocation of numeric samples.

### Selection probe

Use one [ListSelection](../../crates/pert-ui-widgets/src/collections/list_selection.rs)
for the table and list. Compare highlighting selected samples over all
records with plotting only records whose stable keys occur in `selected()`.
Use `active()` for the keyboard navigation target. Resolve keys through
`index_by` and `get` on the same view. Rebuild the index on replacement and
propagate
`LayoutError` for blank or duplicate keys before adopting the new index.
For a subset, iterate records in plot order and check membership in the
selected set. This takes O(n log(k + 1)) comparisons for n rows and k
selected keys. Ignore keys absent from the current view.
Highlighting alone should repaint without rebuilding samples.

For the reverse direction, try selecting a row after an exact point hit.
Keep a mapping from the original sample to its row key for that snapshot
and series. Check both the series ID and sample snapshot identity at
delivery, rejecting stale hits after replacement. Interpolation and a shared
x cursor alone do not identify a row. Emit point clicks only from user
input. Observing selection updates the highlight without emitting clicks.
Keep this bridge application-owned until both
directions have been demonstrated.

Verify with one headless example that sorting the table preserves the
curve, filtering and edits update the intended views, offscreen selected
records appear, and unrelated series can share x without sharing keys.
Test empty groups, duplicate x, explicit gaps, source replacement, rejected
updates and recovery. Compare the adapter with `rows.iter().map(...)`
before committing to public convenience methods.

## One API for every plot

Design sketch, with errors propagated by the enclosing application. The same
constructors support a standalone line and a mixed comparison.

```text
let time = PlotAxis::linear(0.0, 60.0)?;
let level = PlotAxis::linear(-1.0, 1.0)?;
let link = PlotLink::new(ui, time);
let a = PlotSeries::line(id_a, samples_a)?.label("North");
let b = PlotSeries::line(id_b, samples_b)?.label("South");
let upper = Plot::new(&link, level, [a])?;
let lower = Plot::new(&link, level, [b])?;
```

- A standalone plot owns a local view and cursor by default. `Plot::new`
  accepts fixed layers and `Plot::bound` follows a `ReadSignal<PlotData>`.
  Both use the same validated snapshot representation. No second source
  builder. A one-layer plot gets axes, grid, navigation and readout without
  wiring callbacks. A legend defaults on for multiple series. Supply
  a stable fallback label on first adoption for unnamed series. Keep
  axes and legend when all layers are hidden.
- Keep axis domain and scale separate from per-panel presentation.
  The x and y presentation builders independently replace title, formatter,
  tick visibility and grid settings. Stacked panels can hide upper labels.
- `PlotSeries` constructors select line, points, bars, range band, filled area
  or reference (horizontal or vertical). Each shares ID, label, style,
  visibility, clipping, inspection and cursor behavior. Mutually exclusive
  geometry belongs in the constructor. An ordered layer list determines
  paint order. Legend entries toggle visibility by stable typed series ID.
  Reordering preserves visibility, removing a series clears its local state.
  Mint PlotSeriesId once per series in application state, retain it across
  rebuilds and mint a fresh ID for recreation. Labels and positions carry
  no identity. Hidden layers are excluded from hit testing and readout.
- `PlotLink` is a cloneable UI-local handle explicitly designed for multiple
  mounts. It owns one validated x axis with full limits, one visible x
  interval and an optional domain cursor. Expose separate read signals
  and fallible setters for window and cursor. Reject nonfinite or
  out-of-domain values and empty or unrepresentable windows.
  Pass either a PlotAxis or a link as the first constructor argument.
  There is no second x definition to keep in sync. Reject a
  foreign runtime at update. Matching units are the host's responsibility.
  Panels keep independent y windows. No shared screen
  coordinates, previous panel sizes or chains of callbacks.
- For programmatic x navigation or cursor control on a standalone panel,
  give it a link of its own. Leave y navigation local in the first probe.
  Validate both windows before a two-axis gesture, publish the linked x
  change first, then assign local y infallibly before callbacks. A failed
  link write leaves both unchanged. Never roll back an accepted write.
- Follow the standard enabled permission. Restrictions compose by AND
  within a description. A new description replaces the previous permission.
  Disabling stops interaction while continuing to display linked changes.
- Validate sample structure and IDs in PlotData construction. Plot::new
  uses the same checks. Return PlotError with the offending series ID
  and sample position where applicable. Axis compatibility, such as a
  positive baseline for log y, is checked at fixed construction or when
  a bound snapshot is observed. On incompatibility return PlotError via
  ApplicationError from update. Keep the previous presentation only if
  compatible with the current axes. Show an empty plot on initial refusal
  or an incompatible axis switch, such as a new log axis over negative
  values. Recover on the next compatible snapshot. No signal writes in reconciliation or paint.

## Input and readout

Use the same event path for all layer combinations. Default to WheelGesture
Pan with primary-modifier wheel zoom at the pointer. Shift redirects a
vertical pan horizontally. Drag the background to pan with capture after
the movement threshold. An axis gutter restricts navigation to that axis.
Arrows pan a focused plot. Plus and minus zoom about the visible cursor
x or horizontal center and the vertical center. Home resets linked x
and local y. Let unhandled wheel input reach a scroll parent. Tab to
the legend and toggle entries with Space. Shift+Left/Right steps through
distinct visible sample x positions in the focused plot, including bar
centers and vertical references. Skip hidden layers. With no candidate
the command leaves the cursor unchanged.

Hover shows a transient local hint beside the pointer. The persistent
readout always follows the shared cursor. Hover alone never changes it.
Clicking a hinted point snaps the cursor to its original x. Other clicks
use the pointer's x. Escape clears the cursor when idle. Each linked panel
reads the same x, even when its nearest sample has another timestamp.
Read original data for visible layers only. Exact samples win.
Lines, areas and bands interpolate along
the displayed segment in transformed coordinates within a run. Show
interpolated values as such. Points require an exact x for a shared
reading. Bars cover half-open intervals.
Horizontal references always report y. Vertical references
report a match at their x only. Report missing across a break or beyond the run. A separate
local proximity hint can identify a nearby point and its actual x without
moving the shared cursor. Resolve overlapping hits by distance then top
layer. Distinguish series by label and mark shape as well as color.

Pan writes are immediate navigation. Escape during pan ends capture and
keeps the last accepted window. Focus loss, hiding, unmount, permission
revocation, link replacement or an external view change stop the gesture
and clear local previews. No rollback over a newer write. Do not mistake
a refreshed pointer position for user movement. Preserve the shared cursor
until explicitly cleared or moved. Offscreen cursors stay hidden. Follow
[input](../../docs/contracts/input-focus.md) and [callback timing](../../docs/contracts/callback-timing.md).
User-write callbacks run in input after successful writes, propagate errors
once and never echo application writes or updates in sibling plots.
Propagate write failures and cancel capture. Observe shared state through
signals. Expose bounds, windows, limits, scales, last refusal, series IDs,
visibility and cursor summaries through
inspection without copying all samples into snapshots.

## Mapping and data

- Validate finite, strictly increasing axis limits and windows within them.
  Log axes require positive limits, data, baselines and references. Use
  relative base-10 coordinates for log mapping. Use ln_1p of the relative
  change near the origin and differences of logs for wide ratios. Invert
  for labels and readout. Reject
  collapsed transformed intervals and nonrepresentable calculations. Keep
  relative f64 coordinates through clipping, convert to logical f32 last.
  Reflect y at the plot bottom. At zero plot-area extent skip drawing and input.
  Constrain pan and zoom to the full extent. Keep the anchor fixed until
  a limit or the minimum representable span intervenes. Resize preserves the domain window.
- Linear ticks follow AxisMapping. For logarithmic axes try powers of ten,
  add 2 and 5 when spacing permits, stride across wide ranges and fall
  back to local linear ticks inside a narrow decade. Filter by actual
  pixel spacing, cap generation, avoid repeated or nonfinite labels and
  measure formatted labels before placement. Formatting runs as pure
  evaluation. Reserve metric-based gutters independent of current values,
  eliding labels as needed. Pan, zoom and cursor motion leave them fixed.
- Use immutable, shared PlotSamples storage with a snapshot identity for cache
  invalidation distinct from the series ID. XY and low/high sequences have
  strictly increasing finite x across all runs. Represent missing intervals
  by explicit run boundaries. Empty series are valid. Reject empty runs,
  reversed bands and nonfinite y. Allow zero-height bands and bars and
  values below the baseline. Bars
  have explicit positive-width ordered, nonoverlapping x intervals and an
  explicit baseline. Filled areas also require an explicit baseline. Pass gaps from
  application snapshots explicitly. No NaN sentinels or automatic sorting.
- Binary search the visible interval, including immediate neighbors in
  the same run for crossing segments. Expand the search by the screen
  reach of markers, strokes and shadows before mapping back to x.
  Bin dense line or area samples by
  transformed x using `Painter::pixel_scale` and the plot width. Per run
  and column retain first, min, max and last in original order without
  duplicates. For bands union the indices for both edges. Close each
  area or band independently. Split areas at baseline crossings before
  closing each lobe. Clip filled polygons in both dimensions in f64
  using the expanded bounds. Never bridge a break, even in one column.
  Show an isolated sample as a point and a lone band as a vertical span.
  Preserve exact points and bars in the first probe. Never silently drop
  data to meet a budget.
- Report complexity honestly. With N samples and V visited samples, a
  single sorted series costs O(log N + V) for lookup and scanning.
  Reduced line output scales with occupied run/column pairs. Many gaps,
  points or bars can still cost O(V). Respect Path::MAX_POINTS and
  flattening limits. Start by rejecting excess work with a typed error.
  Probe chunking only with tests for joins, shadows and alpha seams.
  Measure before adding indexes.
  Retain geometry by snapshot, window, dimensions, scale and mapping.
  Cursor-only changes must avoid data reduction and remeasurement of
  axis labels. Subscribe to window and cursor with read_paint. Fixed
  gutters let pan and zoom refresh tick labels with Painter::text during
  paint. Only metric, font or presentation changes affecting measurements
  request layout. Color changes repaint. Suspend hidden work.

## Styling

### Persistent point labels

Use plot-owned annotations for fixed locations and series-owned annotations
for exact original samples. Several captions can remain visible together
without input. Try alternate sides before omitting colliding labels. Draw
leaders, borders and shadows inside the plot. Rebuild data-bound captions
by record key on replacement. Never attach a stale index to a new snapshot.

### Layer appearance

`PlotStyle` supplies coherent theme defaults for surface, grid, axes,
legend, cursor and series. Layer overrides replace the respective defaults.
Use one style vocabulary for fill, stroke, marker, stroke width and optional
shadow across all plots. Assign default theme colors and marker shapes in first-adoption order,
retaining assignments by ID through reorder and hiding. Shadows default
off. Validate widths, shadows and stops at construction. Allow
a role, a literal Paint or a gradient resolved relative to the plot area.
For example, fill an area with a vertical two-stop fade and give its line
a translucent offset shadow. Support linear, radial and sweep gradients
with existing stop validation, extension and interpolation. ThemePaint
has role-based linear and radial recipes. For arbitrary series and sweeps
use Gradient with shared GradientStops and plot-relative placement. Keep one
gradient placement across every segment and gap. Remap the recipe to the
legend swatch. Anchor relative paints to the viewport. Scale x and y
fractions by width and height independently, including radial radii.
Sweep angles remain clockwise from positive x. Literal paints retain
component-local coordinates. Use an explicit solid legend key for a
literal gradient, defaulting to its first stop.

Draw ordered layers within the plot clip, with each shadow immediately
before its caster, then the cursor and readout. Use `shadow_shape` for
analytic markers and bars, `shadow_path` with the matching fill or stroke
for paths. Filled marks cast once from the fill. A separate line layer
may cast its own stroke shadow. A Shadow carries offset, blur and spread. Its color is separate
from the gradient. Respect shadow reach when culling. Clip effects to the
plot so they cannot obscure axes, adjacent panels or the legend. Styling
must leave data lookup and hit tolerances unchanged. Propagate geometry
and paint failures per the rendering contract.

## Delivery and decisions

1. **6a.0, shared records.** Run the collection and selection probes above
   before settling the public data API.
2. **6a, feasibility.** Build a hand-painted baseline and test the pure
   mapper and reducer with irregular data, subpixel peaks, same-column
   gaps, isolated runs, sparse crossings, large origins, invalid logs,
   anchored zoom and inverse mapping. Compare against unreduced oracles.
3. **6b, public probe.** Demonstrate both comparisons using the same API
   in the gallery and a standalone example (window by default, --headless
   in scripts/gate.sh examples). Test empty and hidden layers, refused
   bound updates and recovery, failed writes and point snapping. Test linked panels of unequal
   size, replacement, cancellation, hidden views, keyboard use, stale IDs,
   readouts, clipping, theme changes and gradient/shadow rendering. Compare
   CPU captures and native GPU results at fractional scales. Verify quiet
   frames, retained geometry and no feedback between linked panels.
4. **Decision before stabilization.** Compare release frame times (median
   and tail), allocations, retained bytes, path sizes and reduction time
   against the baseline with the same viewport, backend, samples and
   styling. Separate cold build, pan, cursor-only, resize and idle runs.
   Include sparse and dense inputs and a break per sample. Record machine,
   datasets and tradeoffs. If costs regress, isolate the cause before
   promoting shared helpers or selecting limits.
5. For implementation update feature-matrix, disabled-import doctests,
   API listings, examples, manual, contracts and changelog together.
   Exercise plot alone, with document features and with desktop defaults
   disabled. Follow [verification](../../docs/verification.md) for platform,
   release, packaging and independent review evidence.
