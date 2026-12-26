# Pass-through wrappers, plot gutters and plot inspection

Status: Done. Slices 1A (0.3.214), 2 (0.3.215), 3 and 1B (0.3.218), with the
fixes from the implementation reviews by Codex and agy in 0.3.219. No embedding
host has yet tried a divider over a live 3D view.

Three requests from 2026-12-26 by Voxel Galaga and Pertylizer Studio, checked
at `e823700b` (0.3.213):

1. Overlay owners and `RegionLayout` claim the pointer over content that
   passes it through.
2. `Plot` keeps fixed gutters even when nothing is drawn in them.
3. `Plot` reports no data to inspection.

Each slice below is a separate commit with its own patch version, changelog
entry and tests. Only 1B and 2 change the API listings. The slices can be built
in any order, except that the nested acceptance test of 1B needs 1A.

Codex and agy reviewed two drafts on 2026-12-26. Their confirmed findings are
worked in; the choices they settled are marked **Reviewed**.

## Findings

A temporary headless probe mounted a column with a button and a pass-through
spacer, with every application element marked by `Element::with_pass_through`.
`pointer_hits_ui` over the spacer was false for the bare column and true
inside `ToastHost`, `Dialog` and `RegionLayout`.

- `ToastHost::take_children` wraps the content in an unmarked `Container`
  (`content`). `Dialog` does the same with `anchor`, and `AlertDialog` forwards
  to `Dialog`. `Popover::new`, `Tooltip` and `QuickPick` (and so
  `CommandPalette`) build the same `anchor` wrapper, as does
  `Popover::set_list_content`, which `ContextMenu`, `Menu` and `Select` use.
  `FileDialog` adds a generated `owner` element, itself a `Dialog`.
- `RegionLayout` places a shell `ScrollArea`, a `View`, one `SplitPane` per
  edge, sometimes a `LoneRegion`, the region `Container` and a viewport
  `ScrollArea` around the center. All of them use the default
  `Component::hit_test`, which returns true. The region `Container` also paints
  `ColorRole::Surface`.
- `SplitPane` receives divider presses through that default body hit. Marking
  it pass-through as it is now would make the divider dead.
- `Plot::axes` reserves 52 logical pixels above and to the right, and
  `PlotAxisStyle::margin` 52 (76 with a title) below and to the left, whatever
  is shown. A plot that is 128 high with an x title draws nothing; at 129 it
  draws. Without a title the limit is 104.
- `Plot::inspect` reports windows, limits, cursor, refusal and each series'
  label and visibility.

## Slice 1A: generated wrappers never claim the pointer

Mark these generated elements `with_pass_through(true)`, always: `ToastHost`
`content`, every `anchor` listed above, and `FileDialog` `owner`. No new public
API.

The wrapper has no padding and gives its content its whole area, so it is only
ever hit where the content itself declines the point. Content that does not
decline, which is all ordinary content, behaves as before. Where it does:

- the owner is marked: the point passes through;
- the owner is not marked: the owner claims it instead of its wrapper.

In that second case `Runtime::press_target` reports the owner, and a press
keeps a focus inside the owner, such as on a toast, where it could move to a
focusable ancestor before. The changelog names both.

**Reviewed:** a wrapper that copied `Element::pass_through` of its content was
considered. It would not see content that declines points through
`Component::hit_test`, as a custom component with holes and
`RegionLayout::center_pass_through` do, and would protect nothing else.

The application marks each owner around the content, for example both
`ToastHost` and `AlertDialog` when they are nested, but not interactive
controls: a marked button loses its own hit.

An owner that passes the pointer through does not receive events over a hole.
A marked `ContextMenu` thus opens over its children but not over empty space,
and a marked `Tooltip` shows no help for a pointer there, while help held by
keyboard focus inside its anchor stays. The rustdoc of `ToastHost`,
`Dialog`, `AlertDialog`, `FileDialog`, `Popover`, `ContextMenu`, `Tooltip`,
`QuickPick` and `CommandPalette`, and the pass-through section of
`docs/contracts/component-and-host-authors.md`, say so.

Tests:

- per owner, with an unmarked toolbar button and a marked spacer: a marked owner
  gives true on the button and false on the spacer, an unmarked one true on
  both. `FileDialog` covers both generated layers;
- the same with a component that declines a hole in `hit_test`;
- ordinary content keeps today's `press_target` and focus, with the focus on a
  toast inside a focusable `SplitPane`. With marked content in an unmarked
  `ToastHost`, `press_target` is the host and the focus stays on the toast;
- marking and unmarking the content by redescription changes the hit, for
  owners that take new children;
- `dispatch_pointer` from press through release: over a hole it stays with the
  host, an outside press that dismisses a `Popover` is claimed, an open
  application or window modal dialog claims the whole window, and an open
  `FileDialog::in_view` leaves a sibling view usable;
- `ContextMenu` by secondary press over a child and over a hole, marked and
  unmarked; `Tooltip` by hover over both, with help pending, and with the
  focus in the anchor while the pointer is in the hole; a drop target below
  the hole;
- workspace paths are unchanged (the wrappers stay `structural`).

## Slice 1B: `RegionLayout::center_pass_through`

```rust
/// Lets the pointer and whatever is drawn below the layout through its center.
pub fn center_pass_through(self, pass_through: bool) -> Self
```

Default `false`, today's behavior. With `true`:

- the center region paints no background;
- the center region, its viewport, the shell, `regions`, every generated
  `SplitPane`, `LoneRegion` (built in two places) and the empty placeholder are
  marked pass-through;
- `RegionLayout::hit_test` returns false, so the application need not also
  mark the layout's own element, also when overlay owners wrap it (these are
  marked as 1A says). The layout keeps the flag on reconciliation;
  the changed mark on the always present shell is what refreshes the hover and
  a drag's target;
- edge regions keep their background and claim, and dividers keep working.

Without a center the switch still applies to the space no edge covers. The
center content decides for itself: an unmarked child there still claims its
own bounds. A scroll bar in the center is a foreground hit and still claims.
A wheel over an empty part of the center reaches the host unless the UI holds
a capture or a pressed button, as elsewhere; the rustdoc
recommends `RegionLayout::fixed` for a scene behind the UI, since otherwise a
too small window makes the shell scroll the edges over the scene.

One switch covers both paint and pointer because the only demonstrated use
needs both. A center that is transparent but claims the pointer can be had by
placing an unmarked `Container` in it.

Step first: `SplitPane::hit_test_foreground` returns true inside the arranged
divider rectangle, also for a locked divider, and false when the split has no
divider. The divider lies between the clipped children, so no child loses a
hit, and promoted surfaces still come before it. This also makes
`with_pass_through` usable on an application's own `SplitPane`; its rustdoc
says so.

`center_pass_through` gets a complete doctest with a toolbar, a sidebar and a
marked spacer in the center.

Tests:

- toolbar, resizable sidebar and pass-through center: claims on the toolbar,
  sidebar and divider, none in the center, with and without `fixed`;
- dragging the divider, Escape during the drag, keyboard focus and resizing
  work, also for nested perpendicular dividers; a locked divider claims without
  a resize cursor; a popup over a divider is hit first;
- a wheel over the empty center reaches the host, and a scroll bar in the
  center claims;
- a capture over a distinct background shows it unchanged in the center;
- one edge, and two perpendicular edges, without a center leave the rest
  unclaimed;
- switching in both directions by redescription keeps divider positions and
  refreshes a stationary pointer and an ongoing drag's target;
- the unmarked layout inside marked `ToastHost` and `AlertDialog` (with 1A),
  also when the switch changes;
- all existing split and region tests pass unchanged.

## Slice 2: plot gutters that fit what is shown

```rust
/// Reserves room at each side only for what the plot shows there.
pub fn fit_gutters(self, fit: bool) -> Self
/// Shows or hides the text line with the cursor's values.
pub fn readout(self, visible: bool) -> Self
```

`fit_gutters` defaults to `false`, today's fixed gutters. **Reviewed:** the
first draft made this the only behavior. The fixed gutters are documented and
used: a drag, wheel or pinch in the left or lower gutter moves one axis alone,
and stacked linked plots stay aligned when some hide their labels.

With `true`:

| Side | Reserved logical pixels |
|---|---|
| Top | 52 with a legend, else 0 |
| Left | 52 with y tick labels + 24 with a y title + y `extra_gutter` |
| Bottom | 27 with x tick labels + 25 with the readout + 24 with an x title + x `extra_gutter` |
| Right | 0 |

`readout` defaults to `true` and works in both modes. While off, its text is
neither formatted nor drawn; the cursor line, events and linked cursor are
unaffected. While on, its room is reserved with or without a cursor, so setting
a cursor never moves the data. Fixed gutters keep their size either way.

A plot of data alone is then:

```rust
let bare = || PlotAxisStyle::default().ticks(false).grid(false);
let plot = Plot::new(x, y, series)?
    .x_style(bare())
    .y_style(bare())
    .legend(false)
    .readout(false)
    .fit_gutters(true);
```

Its data rectangle is the whole allocation, so a host overlay maps the x
limits to 0 and the width. The rustdoc states this as a guarantee and carries
the example.

Drawing with fitted gutters (fixed gutters keep today's geometry and default
painting):

- X labels stay within the data rectangle's horizontal span and y labels
  within its vertical span, moved inward where they would stick out. Labels of
  the two axes therefore never meet, nor do they reach the legend or a title.
- A label larger than that span, or than its gutter band as today, is omitted.
  The offset within the span is limited to 0 through span minus size before the
  origin is added, so rounding cannot reverse the limits.
- Placement order: the lowest tick, the highest if it is another tick, then
  those between in rising order. A label is omitted unless it keeps 6 pixels to
  every label already placed, the two outermost included.
- Every grid and cursor line, not just one exactly at a limit, starts at most
  its thickness before the end of the data rectangle, and is no thicker than
  the rectangle. A line at 499.6 of 500 thus stays visible and never lies to
  the right of one at 500. Data and pointer coordinates are not moved.
- The readout sits below the tick labels. Without tick labels it is centered in
  its 25 pixels directly below the data, or starts at their top if it is taller.
  The title stays outermost.
- The focus ring is drawn inward, last, and covers lines and data at the edge.
  **Reviewed:** accepted, since the ring must stay visible and inside.

The rustdoc also says that a side without a gutter has no area for moving one
axis alone, and that an automatic legend takes its room when a second series
arrives; `legend(true)` or `legend(false)` keeps the layout fixed.

`PlotAxisStyle::margin` serves the fixed mode; its rustdoc and `Debug` field say
so and point to `Plot::fit_gutters`. The fitted sizes need the axis
and the plot's own options and are computed in `Plot::axes`, which painting and
input already share. `docs/manual.md` describes both options.

A plot smaller than its gutters still draws nothing. Reporting that through
development validation is not part of this slice (see Not included).

Tests:

- the data-only plot at 500 × 160: the fill covers the allocation and a line
  between the limits runs from x = 0 to x = 500. The allocation is half-open,
  so a press at 500 belongs to the neighbor: a press at 0 gives the lower
  limit, one at 499 on an end sample snaps to it, and one at 499 on empty space
  gives 499/500 of the range;
- the table above, one option at a time, read from the data rectangle's fill;
- the sidebar case, 300 × 110 with formatted x labels, no y labels and no
  legend: the data is 58 high with the readout and 83 without, and the
  outermost labels are present and inside;
- labels never overlap or leave their span: large text, a long formatter, a
  narrow logarithmic axis, a span smaller than one label, a single tick, and
  two outermost labels less than 6 pixels apart;
- cursor and grid lines at all four limits, at 499.6 and in a data rectangle
  under one pixel wide are recorded inside it. Unfocused and with no data over
  them they are visible in a capture at fractional scales;
- setting and clearing a cursor leaves the data rectangle unchanged;
- `readout(false)` in both modes keeps the cursor line and draws no text, and
  with fixed gutters the data rectangle is the same;
- a drag in a fitted left or lower gutter still moves one axis;
- all existing plot tests pass unchanged, since the default is unchanged.

Review the new mode in a headless capture. Add it to the gallery's plot page.

## Slice 3: plot series in inspection

Extend each object in the existing `series` property. `label` and `visible`
stay on every series. The property map needs no new inspection schema version.

| Key | Series | Value |
|---|---|---|
| `kind` | all | `line`, `points`, `area`, `band`, `bars`, `horizontal` or `vertical` |
| `level` | `area`, `bars`, `horizontal`, `vertical` | base, or value of the reference line |
| `count` | all but reference lines | number of original samples |
| `runs` | all but reference lines | number of original runs |
| `samples` | all but reference lines | list of runs, each a list of samples |

A sample is `[x, y]` for lines, points and areas, `[x, low, high]` for bands and
`[start, end, value]` for bars, whose original intervals are used and not the
midpoints kept for navigation. Values are the exact stored numbers. An empty
series has zero `count` and `runs` and an empty `samples`. Runs are never
joined; one without a retained sample is left out, which `runs` reveals. Order
and labels identify a series within one snapshot only.

At most 64 samples per series:

- With `count` of 64 or less, all of them.
- Otherwise the first and the last, plus two from each of 31 buckets. The `m`
  samples between them are numbered from 0 across all runs, and bucket `b`
  holds `b * m / 31` up to but not including `(b + 1) * m / 31`, rounded
  down. Compute the bounds in `u64`, since the product can exceed a 32-bit
  `usize`. The two are the lowest and the highest by `y`, `value`, or for a
  band by `low` and `high` respectively. The earliest wins a tie.
- A sample chosen twice is reported once. Samples come out in source order,
  grouped by their original run.

**Reviewed:** the first draft also limited samples to the first 16 series.
Sixteen reference lines before a waveform would then have hidden the waveform,
and the request is for every series. The size is therefore bounded per series
and grows with their number, as the `series` list already does.

All data is reported, not just the visible window, which `x` and `y` already
describe, and hidden series are included. The rustdoc of `Plot` documents the
keys, shapes and thinning, since tools depend on them.

Cost. `Component::inspect` also runs at content searches, at queries for
semantics alone and, in debug builds, after each update; the properties are
then discarded.

- The samples are scanned on the first inspection and kept in the component as
  long as it shows the same accepted `PlotData`. They are stored apart from the
  paint cache, which measuring clears, and without labels, visibility or a
  refused candidate. They follow a reconciliation if the final `data` is the
  same snapshot. `Plot::update` drops them at once when it accepts another, so
  the old data is not kept alive; returning to an earlier snapshot scans again.
- Each call still builds up to 64 small lists per series. Measure an update and
  a content search with a dense plot before and after, and record the result in
  `docs/verification.md`. If it matters, the remedy is a way for the runtime to
  ask for semantics alone, as a change of its own.

Tests, with exact expected output for the format:

- 1,000 points: at most 64 samples, first and last exact, and a single spike
  in the middle is present;
- each kind, an empty series, and a reference line with its label;
- flat data, a highest sample before the lowest in a bucket, a bucket across a
  gap, and more original runs than retained samples;
- 64 samples, 65 with distinct extremes that give exactly 64, and bucket bounds
  for a count beyond the 32-bit product; sixteen reference lines before a waveform;
- repeated inspection scans once, also after a resize and a refusal; hiding a
  series is reported without a new scan; snapshots A, B, A scan again, and B
  releases A without being inspected;
- a new snapshot, fixed to bound, another source, and a refusal followed by
  recovery each report the data that is shown.

`InspectValue` serialization is already covered with the facade's `serde`
feature, so the extras package needs no new feature or dependency for it.

## Not included

- A development validation code for a plot too small for its gutters. It needs
  an inspection schema revision and should be designed for all components.
- `MenuBar::content`, a wrapper below the painted title row, which would need
  the bar to claim only that row. The same goes for `ToolWindowLayout`,
  `View::fixed` and the default column of `Each`. No request covers them yet.
- Font family discovery and key receipt times, the two older open requests.

## Order and verification

Order: 1A, 2, 3, 1B. Work on a branch, with these gates per slice:

- 1A and 1B: formatting, Clippy and tests including doctests for
  `pert-ui-widgets`, the surface and layout tests in `crates/ui`,
  `scripts/gate.sh consistency`;
- 2 and 3: the same package checks for `pert-ui-extras` with `plot`.

Once before merging: `scripts/gate.sh dev-local`, `api-update` followed by a
clean `api`, `workspace-release`, `feature-matrix`, `doc-hygiene`, `examples`,
`git diff --check`, and an independent review of the implementation.

Clicking and dragging a divider over a live 3D view can only be seen in an
embedding host. That is separate evidence, recorded as missing until someone
has run it; no test here depends on another checkout.
