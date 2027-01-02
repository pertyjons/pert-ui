# Widget and CPU rendering priorities

Status: Done. The evaluation below records the original proposals at
`35ab073a` on 2026-12-21. Typography stays with the
[font plan](fonts-and-typography.md).

## Implementation status

The stripe focus fix, fixed decorations, local grid opacity, mounted row
count, numeric edit restrictions and file browser sizing are implemented.
The gallery now uses these APIs. The filter keeps its original location.
Icon enumeration is implemented as `MaterialIcons::names`. Controlled range
validation is in the [follow-up index](../follow-ups.md#text-and-editing).
The CPU gradient experiments are done: full-coverage runs and bounded reuse
in 0.3.183, row sampling for diagonal ramps in 0.3.193. The
[results](../../docs/verification.md#cpu-rendering-cost) replace the timings in
section 4. The editor recommendations require no new shared API.

## Decision summary

Use the [package boundaries](../../docs/architecture.md#package-boundaries).
Fix broken default interactions first. Add a public option when it removes
duplicated state or a real workaround and has a clear owner. Keep policies
that depend on a particular document in the application.

| Area | Recommendation | First deliverable |
| --- | --- | --- |
| 1. Tool stripe | Fix first | Nested scroll regression and local focus fix |
| 2. Document decorations | Implement | Remove the signal from static code listings |
| 2. Zoom grid | Implement | Local opacity with the current default |
| 2. Mounted rows | Implement separately | Opt-in controller reporting after adoption |
| 2. Icon catalog | Coordinate with I1/I2 | Put iteration beside each pack's lookup |
| 3. Numeric monitors | Implement | Share one parameter across editable and read-only views |
| 3. File browser | Implement sizing, trial filter placement | Preserve restored splits and existing paths |
| 3. Range slider | Prototype controlled editing | Check synchronous validation and refusal before adding API |
| 4. CPU gradients | Prioritize a separate optimization experiment | Measure exact opaque spans before considering retained storage |
| 5. Editors | Keep composition in the host | Revisit only a demonstrated shared interaction |

Start 4 independently of 2 and 3. Each row can be reviewed and released
separately. The risk in 3 is changing who owns a write or a saved preference.

## 1. A press must leave the visible stripe button under the pointer

Confirmed with a temporary headless test in
[tool_stripe.rs](../../crates/ui/tests/surfaces/tool_stripe.rs).
Use a 640 × 480 viewport at scale 1.25, an outer `ScrollArea`, a container
with minimum size 400 × 900 and a `ToolWindowLayout` with icon-only left stripe
buttons in the start and end groups. Scroll to the bottom over the center.
Press at (16, 464), flush, then release at the same point.

- The stripe's top moved from −420 to 0 logical pixels on press. The end
  tool stayed closed. Release correctly requires the original key under the
  pointer and the same incarnation.
- [Pointer dispatch](../../crates/runtime/src/runtime/pointer.rs) already
  focuses the nearest focusable target without scrolling. The primary press
  in [stripe.rs](../../crates/widgets/src/windows/tool_windows/stripe.rs) queues
  explicit focus again. That path reveals the whole oversized stripe to
  [ScrollArea](../../crates/widgets/src/layout/views.rs).
- With just that extra request temporarily removed, the top stayed at −420
  and the tool opened. The temporary test and existing stripe audits passed
  together with `cargo test --locked -p pert-ui --no-default-features --test surfaces tool_stripe`.
  This isolates the library behavior. Studio's own window was not run.

Land the regression with that deletion. Keep capture, active-key assignment,
keyboard reveal, post-activation panel focus and genuine scroll cancellation.
Check a second click, an already focused stripe, options-only rights and
keyboard End. The earlier drag threshold fix concerns pointer movement.

## 2. Small additions

### Fixed decorations

[CodeView](../../apps/gallery/src/code.rs) constructs a signal on each changed
listing solely to pass an immutable batch. Add a sibling
`Document::fixed_decorations(DocumentDecorations)` and retain the existing
`decorations(ReadSignal<Option<DocumentDecorations>>)` signature. Store one
private fixed or bound source, with the last builder replacing its predecessor.
The batch already shares its layers through `Arc`. Clone the fixed batch in
[update](../../crates/extras/src/document/control.rs) and use
`read_paint` only for the bound path. Replace document and marks in one
description. Never write a signal from update.

Keep the same revision check, IME suppression and paint order for both
sources. Test stale marks, undo to the same revision, selection and copy,
line backgrounds and switching away from a live source. Check that later
writes to the detached signal cause no redraw. Compare allocations during
repeated gallery changes before claiming a speedup.

### Grid contrast

[ZoomView](../../crates/widgets/src/layout/zoom_view.rs) already maps grid
spacing and draws one physical pixel using `ColorRole::Outline`. Prefer
`grid_opacity(Opacity)` over another global theme role. Default to opaque,
scale the resolved color's alpha and skip a zero-opacity grid. Keep spacing,
minimum step, focus outline and workspace transform independent. In
`reconcile` return paint invalidation for opacity alone and keep any stronger
layout invalidation. Check crossings, light and dark themes, pan, zoom and
fractional scales on the gallery's Transforms page. Add a role override only
if changing hue becomes a separate requirement.

### Mounted rows

[VirtualList](../../crates/widgets/src/collections/virtual_list.rs) already exposes
`mounted` in inspection. Tests can use `Runtime::children`. A reactive label
in [the gallery](../../apps/gallery/src/pages/data.rs) currently needs
`CountedRow`, `MountCount` and `MountReport`. Recommend
`ListController::mounted_count() -> ReadSignal<Option<usize>>` for this use.
A new field on the public `ListScroll` would break existing literals and
couple unrelated scroll notifications to row retention.

Follow `scroll_position` freshness rules. Start at `None`, report `Some(0)`
for an adopted empty list and keep the last report while hidden or detached.
Observe the adopted children in arrangement beside `observe_scroll`. The
update path assigns `self.mounted` when children are requested, before
adoption succeeds. Coalesce a separate count notice, deliver it in
`deliver_notifications` only on change and avoid the scroll equality early
return. Count overscan, focus, capture and `keep_mounted` exactly once.
Compare with actual children after jumps, failed adoption, replacement,
resize and focus release at unchanged offset. Remove the gallery observers.

### Icon names

[Appearance](../../apps/gallery/src/pages/tools/appearance.rs) reads the runtime's
codepoints file directly. [FontManager](../../crates/runtime/src/runtime/fonts.rs)
searches it again by name. I2 in the font plan moves the full catalog out of
the runtime. Avoid a new permanent `FontManager` API for that asset. Provide
a borrowed names iterator from each optional pack alongside its lookup,
sharing one parser or generated index. Resolve glyphs only for visible rows.
Keep semantic `Icon::ALL` and role overrides independent. Migrate the gallery
with I2 and test unique names, complete round trips, unknown names and
operation without the optional pack.

## 3. Settings and browsing

### Read-only numeric peers

Replace the [matrix's mirror parameter](../../apps/gallery/src/pages/matrix.rs)
with the existing parameter and a local restriction. Follow the choice
controls' `editable(impl Into<Permission>)` and `read_only()` convention in
[numeric_controls.rs](../../crates/widgets/src/controls/numeric_controls.rs)
and forward it through the extras `drag_widget!` wrappers. Combine repeated
permissions and replace them on redescription. Keep availability, faults,
authority and enablement checks. A reachable, enabled control is editable
only if both specification and local permission allow. Otherwise the existing
read-only presentation keeps contrast and focus.

Audit press, reset, wheel, key, draft, IME and semantic actions together.
On revocation cancel only the gesture owned by this control. A monitor must
follow a sibling's preview, Escape, commit and host writes without starting
or cancelling an edit. Test both directions of redescription, revoked
authority and disabled focus. Avoid changing parameter identity or the
real-time delivery path.

### File browser

[FileBrowser::parts](../../crates/widgets/src/files/browser/view.rs)
places `bar/filter` above both panes. The optional folder filter belongs to
the left tree. First expose `FileBrowser::sizing(SplitSizing)` and forward
it to [SplitPane](../../crates/widgets/src/layout/split.rs). Keep equal shares
by default. Use `SplitSizing::first` for a logical width or `ratio` for a
proportion. Rebuild parts on sizing changes even without a folder filter.
The current reconciliation returns early in that case. An unchanged rule
must preserve a dragged or restored preference.

Trial placing the entry field above `files/columns` when the browser mounts
with a folder filter. Keep the path bar across both panes and the same
entry controller. Keep the placement stable when permission hides the
folder field. Moving `bar/filter` changes the child's address. Compare
workspace captures and restore old fixtures before
adopting it. Check focus traversal and preserve `layout/panes`, folder, column and entry identities.
If existing saved paths would break, keep the old default and offer an
explicit mount-time choice. Check narrow widths, divider dragging, sorting,
independent queries and permission changes.

### Range validation

[RangeSlider::commit](../../crates/extras/src/range_slider.rs) writes
both endpoints into one signal only when changed. An after-write callback
alone leaves Studio restoring refused values. Trial a separate
`RangeSlider::controlled(ui, value, name, on_change)` using the
[controlled contract](../../docs/contracts/data-ownership.md#controlled-controls).
Keep `new` and its revision checks for local state. Share geometry, formatting,
gap validation and key handling. Keep only the transient drag preview local.
End capture and hide the tooltip before proposing one changed pair on release
or per effective key step. The next description supplies the accepted pair.
Refusal leaves the described value intact. Propagate callback errors once.

Use a price filter that refuses a pair and an external exact editor using
`with_endpoints`. Check equal-value redescription during capture, changed
scale or source cancellation, keyboard repeats across flushes, Escape and
permission loss. No proposal on external writes or cancellation. Keep undo
and pending asynchronous acceptance in the host. Ship only if the trial
eliminates rollback without duplicating the gesture implementation.

## 4. CPU gradient replay

Two local headless runs on Fedora 45, Core i9-12900, pinned to logical CPU 2.
Cells show the two median times in milliseconds for `CpuRenderer::render`.
These are measurements of one synthetic panel. They do not predict gallery
frame times, presentation cost or GPU performance.

| Scale | No panel | Solid | Horizontal | Diagonal |
| --- | ---: | ---: | ---: | ---: |
| 1 | 0.14 / 0.13 | 0.18 / 0.17 | 11.86 / 11.35 | 96.98 / 96.53 |
| 1.25 | 0.22 / 0.22 | 0.29 / 0.29 | 18.39 / 17.72 | 152.87 / 151.31 |

To reproduce the temporary probe, follow these steps.

- Build `pert-ui-cpu` and `pert-ui-scene` with `--release --locked`. Reuse
  one renderer per scale. Construct each display list outside the timer.
  Use a white 960 × 640 logical viewport and a full-size rounded rectangle
  with radius 16, no border or clip. Draw a moving 880 × 2 accent rectangle
  at (40, 200 + round) in every case.
- Omit the panel, fill it with sRGB8 (25, 60, 90), or use a default linear
  gradient from that color to (10, 15, 20), both opaque, stops 0 and 1.
  Start at (0, 0) and end at (960, 0) or (960, 640).
- Rotate the starting case each round. Discard five warm-up rounds and take
  the median of 31 samples per case. Stop timing before dropping the image.
  Unpinned trials varied substantially. Repeat on the same core when comparing
  candidates and include the actual gallery workload before deciding to ship.

[Samples::new](../../crates/cpu/src/gradients.rs) reuses the eight
dither phases along a constant axis. Diagonal ramps call
[Gradient::sample](../../crates/scene/src/gradient.rs) per pixel.
The shape loop also evaluates the border and blends every interior pixel.
These runs isolate orientation cost but do not attribute it to a particular
instruction.

1. Measure a full-coverage path for opaque, border-free interior runs. For
   actual alpha one, encode the sampled source directly instead of decoding
   the destination in `blended`. Reuse encoded rows or columns over the
   existing dither period where applicable. Keep partial coverage, borders,
   transparent sources and unsupported cases on the reference path.
2. Profile the remaining diagonal cost separately. Try preparing invariant
   stop and row terms while retaining the scene's exact coordinate formula,
   hard-stop tie handling, color space and dither phase. Avoid adding a delta
   from the previous pixel, which can move seams by accumulating error.
3. Consider bounded reuse across frames only if repeated unchanged fills
   still dominate. Cache encoded opaque source runs with a renderer-local
   byte budget. Include gradient content, mapping, physical span and dither
   phase. Scene-local IDs alone can alias after replacement. Never reuse
   blended destination pixels. Measure cold frames, churn, memory and eviction.

Require pixel comparisons against the original CPU path for translated,
clipped, resized and layered scenes, fractional scales, hard stops, repeat,
reflect and alpha edges. Run the CPU oracle and native CPU/GPU parity under
the [rendering contract](../../docs/rendering-platform.md#gradient-paints).
Stop if output changes, costs move to other common cases or the gain disappears
on real panels. No cache or approximate lookup table is justified yet.

## 5. Remaining editor responsibilities

The [earlier evaluation](studio-editor-evaluation.md) predates the
[direct manipulation results](editor-primitives.md) and
[settings trials](settings-panel.md). Split follow-up by behavior.

- **Curves.** Keep the [tone curve](../../examples/tone-curve/README.md) as the
  reference for grabbing off-center, snapping in display pixels and cancellation.
  Reuse `DragTracker`, `SnapGuides` and `DragTooltip`. An easing example would
  be useful if it exposes duplicated handle picking or coordinate conversion.
  Extract a small helper only after both views agree on that behavior under
  zoom, overlap, Escape and capture loss. Endpoint order, interpolation,
  envelope segments, undo and transactions stay in the application.
- **Feedback and readings.** Moving and fixed drag tips already exist.
  Use the effective parameter display for a target versus a measured value,
  `Gauge` for the latest sample and `LevelMeter` for peaks. Try 80 then 40 in
  one drain and check stale, dropped and disconnected data separately.
  Verify integration in Studio before proposing any new telemetry endpoint.
- **Indicators and selection.** Keep `Badged` passive. Compose an explicit
  action for a cable and let Studio choose its glyph. Keep Show and Hide for
  mixed selections. Reopen a mixed checkbox only if another application
  needs the same activation, keyboard and locked-item semantics.
- **Wheel.** Retain one step per event. The maintainer already compared
  a mouse and precision touchpad on 2026-12-20. Keep accumulation experimental.
- **Compact editors.** The center minimum exists. Keep Studio's wrapper while
  checking its compact color row. A library layout change needs an isolated
  failure with the public controls. The outer scroll reproduction in 1
  establishes a separate input bug.

## Delivery checks

For each accepted API change, update its contract, rustdoc, public example,
gallery caller and changelog together. Follow the [verification gates](../../docs/verification.md#workspace-gate)
including API listings, affected feature combinations and independent review
of authority, scheduling or rendering changes. Keep the CPU probe independent
of native evidence. No Studio checkout is required to build or test the library.
