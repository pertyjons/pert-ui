# Manual

The application documentation is the guide in the `pert-ui` crate's rustdoc:
one chapter per area of the library, each item's reference page beside it,
and every example a doctest that imports only the public API. Open it
locally with

```sh
cargo doc --locked -p pert-ui --open
```

and follow `pert_ui::guide`. This page tells you where to start and which
chapter covers what. The [contracts](contracts.md) explain state and
identity, [rendering and platform](rendering-platform.md) explains
display behavior, and the [web guide](web-guide.md) shows how to run a
`pert-ui` application in the browser with WebAssembly (`pert-ui-web`).

## Start in a few minutes

Add the facade to your application's `Cargo.toml` and use Rust 1.101.0 or later:

```toml
[dependencies]
pert-ui = "0.4"
# Optional for pert_ui_extras::{Knob, Fader}
# pert-ui-extras = "0.4"
# Optional: lets an AI client operate the application over MCP
# pert-ui-mcp = "0.4"
```

To follow unreleased changes, use `git = "https://github.com/pertyjons/pert-ui"`
instead of the version. To work on the library at the same time, use `path` dependencies on `crates/ui` and `crates/extras` in a checkout.

The guide's getting-started chapter is the complete first program, kept as
the compiled package example
[`getting_started.rs`](../crates/ui/examples/getting_started.rs); run it
from the checkout with `cargo run -p pert-ui --example getting_started`.

The default `desktop` feature supplies `App`, native input and GPU
rendering. `desktop-cpu`, with `default-features = false`, supplies the same
`App` presented by the CPU renderer and leaves wgpu out of the build, for
tools and machines without a usable GPU. For WebAssembly browser applications,
disable default features (`features = ["cpu"]`) and mount your UI with
`pert-ui-web` (WebGPU with automatic CPU fallback); see the
[web guide](web-guide.md). `png`, `jpeg` and the other
image-format features add decoders; owned `RasterImage` pixels need none of
them. `svg` adds SVG loading and its component, `cpu` the CPU renderer for
headless captures, and `serde` serialization for the supported inspection
and workspace documents. The crate's front page lists every feature.

## Guide chapters

The chapter sources are in [`crates/ui/src/guide/`](../crates/ui/src/guide/);
their item links resolve only in the generated documentation.

| Chapter | Covers |
|---|---|
| Getting started | A first window, composition and keys, the data contracts, a saved workspace and a custom widget. |
| State | Choosing between signals, parameters and live data; signals, controls and reusable button actions; worker results, application state and intervals; a settings form; bounded updates, failures and shutdown. |
| Authoritative values | Parameters, preview and base values, local edit gestures, host notifications, effective overlays and external authority. |
| Layout and views | Reusable keyed rows, mixed child lists, columns, grids, regions, splits, tabs, floating and native windows, workspaces, children from values, shared `DataSource` views, sorting, filtering, grouping, lists, trees, tables, large collections, table cell editing, folder browsing, revealing, content search and navigation history, zoomable content and drag and drop. |
| Controls | Text and actions, boolean and choice controls, sliders, text and numeric editors, selectable text, progress, colors, inline controls and toolbars. |
| Surfaces | Selects, popovers, tooltips, menus and commands, dialogs and notifications. |
| Appearance | Themes and color roles, density, zoom, shapes, library strings and number formats, fonts, icons, images and SVG. |
| Diagnostics | Keyboard input, inspection, screenshots, serialization and profiling. |
| Testing an application | A headless driver: reading what the runtime shows, clicks, text, in-place editors, keys, settling, list rows, tables, background work, the close policy and a CPU capture. |
| Custom widgets | A component that follows a binding, phases and writes, pointer gestures, a control that edits a value, clicks, held keys, described children, inspection and an inspector over an application document. |

## Editing large documents

Enable `document` on `pert-ui-extras` alongside the facade. Choose
`document-serde` to include the same controls and Serde support for
`TextDocument` as a validated string. Import
`pert_ui_extras::document::{Document, TextDocument}`. Create a validated
UTF-8 snapshot with `TextDocument::new` and put it in a signal owned by
the application. Normalize line endings to LF before loading. Keep file
I/O and saving in the host.

Use `Document::edit(signal.clone())` for the writer and
`Document::view(signal.read_only())` for a live preview. The reader also
accepts a fixed snapshot. Each mount has independent scrolling and
selection. `editable` restricts the writer and cannot grant write access to
a reader. Changing constructors drops composition and local history.
External replacements reset selection, scroll and history. Use `on_change`
for successful user writes, including local undo and redo.

Connect a `DocumentController` for commands such as Find Next and Go to Line.
Search a snapshot in the application, then pass its revision and byte range to
`select`, which scrolls the range into view and returns `false` if the document
has changed since. `line_numbers` adds a margin, and `highlight_caret_line`
marks the visual line with the caret.

To suggest words while typing, import `pert_ui_extras::document::word_completions`
and call `.completion_provider("", word_completions(lookup))` on the editor.
The application receives the snapshot, caret byte offset and current prefix.
Return complete words in preferred order. Keep the search small because it
runs during input. The [text editor](../examples/text-editor/) searches nearby
paragraphs. Type `First line Fi` and press Enter to complete the second
`First`. Undo removes only the inserted `rst`.

For language-aware suggestions use `Document::completion_provider`. Pass
`"."` to request members immediately after a dot. The callback can also
handle explicit requests in the middle of an identifier. For example,
at `pha|x` the host can replace bytes `0..4` using
`DocumentCompletion::new(&doc, 0..4, "phasor(rate[, sync])", "phasor()", 7)`.
The list shows the signature and accepting places the caret between the
parentheses. Check the result before offering the item. The application
chooses the token boundaries and ranks the matches. With suggestions open,
Backspace from `out.r` to `out.` requests members again.

By default the editor keeps eight distinct suggestions and shows as many
whole rows as fit above or below the caret. Use `Document::completion_limit`
to keep more candidates and `Document::completion_visible_rows` to cap the
popup height in rows. Both take a `std::num::NonZeroU8`. Up and Down reach
all retained suggestions even when only one row fits.

For an immutable code listing, pass its validated batch directly to
`Document::view(snapshot).fixed_decorations(marks)`. Replace the snapshot
and marks together when describing the view again.

Use `Document::decorations` to color ranges, underline diagnostics and mark
numbered paragraphs. Add `DocumentDecoration::LineBackground(0, ColorRole::PrimaryContainer)`
to shade the first paragraph across all its wrapped rows, even with line
numbers off. Build `DocumentDecorations` from the snapshot you
analyzed. Check its revision against the current text before publishing a
result. A stale batch hides all marks until batch and text match again.

See the [complete example](../crates/extras/README.md#large-documents)
and **Controls & forms › Large documents** in the gallery. Use `TextArea`
for multiline forms backed by a string.

## Plotting records

Enable `plot` on `pert-ui-extras` to use the line data adapters in
`pert_ui_extras::plot`. Keep the typed `DataSource` in the application.
Use `PlotSeries::line_from` on its chronological view for each numeric
field and `DataSource::table_rows` on a separately sorted view. Collect the series with
`PlotData::new` before updating the display. The adapter supplies the data
for a custom component. The [plot records example](../examples/plot-records/)
shows how to map a point back to a stable row key, share selection with a
list and table, and update the graph after a cell edit.

For a custom plot, use `PlotAxis::linear` or `PlotAxis::log` and map its
visible window to each panel width. `PlotLink` shares a window and optional
cursor across panels in the same runtime. Use `PlotSeries::reduced_lines`
with the painter pixel scale for drawing, and original samples for readings.

Use `Plot::new` for fixed layers or `Plot::bound` with a read signal for
changing data. Pass the same `&PlotLink` to share horizontal navigation and
clicks. An unlinked plot accepts a `PlotAxis` directly. Hover hints are
transient. `PlotAnnotation::at(x, y)?.label("Peak").value("7 V")` creates
a permanent caption. Add it with `Plot::annotation` for a location, or
`PlotSeries::annotate` for an exact point on one series. The latter follows
series visibility and expires with that series snapshot. Labels try other
sides before giving up when space is tight. `PlotStyle::gradient` interprets
positions as fractions of the plot, keeping the ramp continuous across gaps.

Persistent captions get priority over hover hints. To select a record from
a plot, handle `PlotEvent::Point` in `Plot::on_event`. Check the snapshot
and series ID before resolving the original x to a stable key. The listener
receives local input only. Moving a shared cursor does not echo through
the other panels.

Use `PlotAxisStyle` with `x_style` and `y_style` to format ticks, add titles,
reserve space or suppress repeated labels and grid lines. Each side keeps a
fixed gutter, so stacked plots stay aligned. `Plot::fit_gutters(true)` reserves
only what is shown, for a small plot, and `Plot::readout(false)` hides the
cursor's values. With labels, titles, legend and readout off the data covers
the whole plot. Point marks
alternate circles and squares unless overridden by `PlotStyle::marker`.
The legend appears for multiple layers by default. Override with `legend`.
Tab through entries, including those beyond the visible strip, and press
Space to toggle a layer. Shift+Tab moves back toward the plot.
Inspection of a plot lists its series with a bounded selection of exact samples.

Draw layers in the order supplied to `Plot`. A `band` takes runs of
(x, low, high), an `area` takes a baseline and runs of (x, y), and `bars`
take a baseline and nonoverlapping (left, right, value) intervals. Add
`points` for individual observations and `horizontal` or `vertical` for
reference levels. Log axes require positive baselines and endpoints.

## Example applications

The [example applications](../examples/README.md) each have their own Cargo
package in `examples/`. Run one from the checkout to open its window, or add
`-- --headless` for a session that checks its results without a window:

- [Text editor](../examples/text-editor/README.md), a plain text editor with
  file dialogs, find, line numbers, unsaved change protection and a status
  line. It uses `Document::on_selection_change` to follow the caret after
  layout settles: `cargo run -p pert-ui-example-text-editor`.
- [Interval editor](../examples/interval-editor/README.md), a timeline editor
  built as a custom component: one geometry for painting and hit testing,
  drags that propose an edit the application accepts, and two linked
  `AxisMapping`s: `cargo run -p pert-ui-example-interval-editor`.
- [Diagram editor](../examples/diagram-editor/README.md), a canvas widget with
  an application around it. Run `cargo run -p pert-ui-example-diagram-editor`.
  Add `-- --properties` for the [multi-selection inspector](../examples/diagram-editor/README.md#multi-selection-properties).
  It uses `PropertyGrid` to show shared, mixed and empty values. Keep proposals
  separate from current values, show validation errors with `Property::status_signal`
  and check selection and write permission again on confirmation.
- [Tone curve](../examples/tone-curve/README.md) shows draggable points,
  snapping and preview cancellation. Run `cargo run -p pert-ui-example-tone-curve`.
- [Live mixer](../examples/live-mixer/README.md) connects a producer thread to
  meters and parameters, with undo, retry of undelivered edits and a saved
  layout: `cargo run -p pert-ui-example-live-mixer`.
- [Log explorer](../examples/log-explorer/README.md) shows bounded collections
  over hundreds of thousands of lines, worker loading, a live tail and
  copying: `cargo run -p pert-ui-example-log-explorer`.
- [Inventory](../examples/inventory/README.md) edits a table in place like a
  spreadsheet, with commands, undo and row copy and paste:
  `cargo run -p pert-ui-example-inventory`.

Shorter examples ship with the library and, besides
[`getting_started`](../crates/ui/examples/getting_started.rs), run
without a window:

- [`dynamic_documents`](../crates/ui/examples/dynamic_documents.rs)
  opens documents with dynamic resources and external acceptance of edits:
  `cargo run -p pert-ui --example dynamic_documents`.
- [`layout_checks`](../crates/ui/examples/layout_checks/main.rs) holds
  checks a test can copy: what is in view and receives a press, cancelled
  drags, alignment, cut-off text, changes between inspections, repeatable
  images and replayed input:
  `cargo run -p pert-ui --example layout_checks --features cpu`.

The [gallery guide](../apps/gallery/README.md) shows every component on live
pages, and [verification](verification.md) records execution evidence and
the native-platform gaps.

## Gallery walkthroughs

### Numeric controls and live readings

In **Knobs & sliders**, Orbit and fader A mark zero and 50% with
`Knob::markers` and `Fader::markers`. The marks stay fixed during editing.
Toggle the effective overlay below the faders. With `show_effective(true)`,
Orbit and fader A also show a separate reading while the edited value differs.

On **Property grid**, edit or clear the name. `Badged` shows independent
corner dots beside Check while preserving the button and focus ring.

In **Working range**, `Knob::working_range` marks 0–100 on a 0–120 scale.
Enter 110 in the adjacent editor. The full scale remains editable.

Focused numeric controls normally take one step per eligible vertical
scroll event. The gallery's **Wheel and touchpad experiment** compares
that policy with accumulating 40 logical pixels per step. Both bars use
the same input. The focused experiment consumes even small vertical deltas
and drops partial steps on focus loss or a change of precision. The trial
is local to the gallery.

The **Price interval** example on **Knobs & sliders** binds one
`Signal<SliderRange>` to `pert_ui_extras::RangeSlider`. The floating value
previews a drag. The label changes only on release. Use Space to switch ends.
Pass the same function to `RangeSlider::format` and `Signal::map` to share
precision, units and punctuation. The gallery applies
`NumberFormat::display_text` to each endpoint and adds the currency prefix
in the application. **Reset price** calls `with_endpoints`
on the current `SliderRange` before writing the pair once.

Compare **Level & trace** in the gallery. `pert_ui_extras::Gauge` reads
the latest sample in a drain. `LevelMeter` retains the peak. Set
`quiet_after` on a gauge to mute a pointer after an interval without samples.
`GaugeStyle::Dial` turns the scale into a half circle with needles. Color a
meter by zone with `bands` and divide it with `segments`. `Trace::line_width`
and `Trace::fill` draw a smooth line and an area at a higher cost per window.
A `ScaleGradient` colors all three by value. `LevelMeter::fall` and
`Gauge::glide` move smoothly to a new reading and follow the motion
preference. `Gauge::readout` writes the value and the ends of the scale.

### Direct manipulation

Open **Layout & navigation › Direct manipulation** with
`cargo run --locked -p pert-ui-gallery -- --page manipulation`. The two
cards show how a view can own a temporary preview and let the application
keep the document, selection and undo history.

| Task | Public API and example |
|---|---|
| Distinguish a press from a drag | Feed window positions to `DragTracker`. Keep the document anchor separate so zooming or scrolling preserves the grab point. The [tone curve](../examples/tone-curve/src/main.rs) keeps the control points ordered. |
| Resize a selection | Pick a `ResizeHandle` in view coordinates. Use its `cursor_icon()` throughout capture. Apply the document displacement to the original bounds with `SizeLimits`. |
| Align or snap | Pass candidate positions and a view-space tolerance to `SnapGuides::nearest`. The [diagram canvas](../examples/diagram-editor/src/canvas.rs) draws the guides. Use **Edit → Align left** or **Align top** to align several nodes in one undo step. |
| Test a path | `Point::project_onto_polyline` returns the nearest point, segment, distance and distance along the path. Compare the distance with the hover tolerance. The diagram tests individual links with `Point::project_onto_segment`. |
| Select across rows | Start with `Rect::from_corners`. The [interval grid](../examples/interval-editor/src/grid.rs) uses `intersects` for overlap. The diagram uses `contains_rect` for enclosure. Shift extends a band. Escape discards its preview. |
| Scroll near an edge | `EdgeScroll::at` gives the step. The owner schedules a timer while a captured pointer can scroll, then stops at a limit, on release or on cancellation. |

For values that must extend past the canvas, see the [gallery's floating
readout](../apps/gallery/src/pages/layout/manipulation.rs). Its `DragTooltip`
shows values without a hover delay. Select **Fixed tip** to keep the anchor
near the upper left as the coordinates change. Clear it to follow the pointer.
The owner handles unmodified Escape in `dismiss_surface` so one keypress
cancels the drag. A right-click hides the readout for that gesture.

The [tile example](../apps/gallery/src/pages/layout/composition.rs) uses
`ViewTransform` for the sheet and the miniature. At **2×** or **4×**, drag
the outlined region to pan. Clear **Overlay map** to reach tiles underneath.
The [interval editor](../examples/interval-editor/src/timeline.rs) maps time
with `AxisMapping` instead. Its overview pans along one axis and the ruler
below seeks. Selected intervals appear on both. These examples implement
their own drawing and navigation policies through the public facade.

### A fixed-width gradient in a floating title

Pass a linear `Gradient` from `Point::default()` to `Point::new(40., 0.)?`
to `FloatingWindow::title_paint`. A title 320 logical pixels wide then shows
40 pixels of transition followed by 280 pixels of the final color. Dragging
the window moves the paint with the title, and resizing preserves the
transition width. The Gradients gallery page shows the fixed-width transition.

### Sharing a gradient across controls

On the Gradients gallery page, **Apply raised controls** installs a
`PaintGroup::ControlSurface` recipe in the active theme mode. Buttons and
framed choice anchors inherit it throughout the gallery. **Restore control
surfaces** removes the group recipe. Use `ThemeSource::BASE` or
`ThemeSource::base_tone` for stops that follow each control's interaction
state. Install a `ThemePaint::solid(ThemeSource::BASE)` override on
`PaintRole::ButtonFramePressed` for a flat pressed button. On the Windows page, **Toggle title gradient**
changes shared headers and **Toggle flat title hover** changes just their hover
overlay. Out-1 keeps its own title treatment.

### Painting a container

Use `Container::background_paint(gradient)` for a gradient in local logical pixels.
Use `Container::background_paint_role(PaintRole::PanelBackground)` for a
reusable panel whose fill follows the active theme and fits the box.
In **Theme editor › Surfaces & gradients**, the **Panels & popups** family changes
this role and the shared popup frame. The table shows each resolved surface,
including individual overrides, in the active mode.

An editor reads a recipe back with `ThemePaint::{geometry, stops, space, extend}`
and `ThemeSource::kind`, and draws one that is not installed with
`ThemePaint::resolve`.
