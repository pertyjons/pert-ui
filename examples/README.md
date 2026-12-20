# Example applications

Each directory is a separate, unpublished Cargo package in the workspace.
Run these commands from the repository root. Each application chooses its
own features and uses the public libraries. Without arguments it opens its
window; `-- --headless` runs a session that checks its results instead.

| Application | Run | Demonstrates |
|---|---|---|
| [Text editor](text-editor/) | `cargo run -p pert-ui-example-text-editor` | Editing a file, find and go to line, background I/O, selection feedback and close confirmation |
| [Interval editor](interval-editor/) | `cargo run -p pert-ui-example-interval-editor` | Select across rows, move groups and resize intervals, and pan linked playback views with timeline overviews and rulers |
| [Tone curve](tone-curve/) | `cargo run -p pert-ui-example-tone-curve` | Drag ordered control points with a live preview and midpoint snapping |
| [Diagram editor](diagram-editor/) | `cargo run -p pert-ui-example-diagram-editor` | A custom canvas with pan, zoom, snapping, group alignment, renaming in place, undo, background saves and PNG export |
| [Live mixer](live-mixer/) | `cargo run -p pert-ui-example-live-mixer` | A producer thread behind bounded queues, level meters, parameters with undo and retry, and a saved layout |
| [Log explorer](log-explorer/) | `cargo run -p pert-ui-example-log-explorer` | Bounded tables and a tree over hundreds of thousands of lines, loading on a worker, filters and a live tail |
| [Inventory](inventory/) | `cargo run -p pert-ui-example-inventory` | A table edited in place, checked edits, undo, row copy and paste and shared commands |
| [Plot records](plot-records/) | `cargo run -p pert-ui-example-plot-records` | Select and edit readings across a sorted table, list and chronological plot |

Use `cargo run -p pert-ui-example-plot-records -- --linked` for linked
measurements and their overlay. Use `--frequency` in place of `--linked`
for a logarithmic plot with permanent labels, gradients, shadows and
independently toggleable layers. Both accept `--headless`.

Run `cargo run -p pert-ui-example-plot-records -- --dense` for the
hand-painted frequency plot. Pinch or use the primary modifier and wheel
to zoom at the pointer. Pan horizontally or use Shift and the wheel.
Click the plot to use Left, Right, +, − and Home. Add `--headless` to
exercise navigation and resizing without a window.

The [gallery](../apps/gallery/) showcases individual components. The shorter
[facade examples](../crates/pert-ui/examples/) ship with the library.
