# Tone curve

Run `cargo run --release --locked -p pert-ui-example-tone-curve`. Drag a point to
map input brightness (left to right) to output brightness (bottom to top).
The diagonal preserves brightness. The segments interpolate linearly.
The endpoint inputs stay fixed. Interior inputs remain ordered. Near the
centre, each coordinate snaps independently. Escape discards the preview.

The view uses `DragTracker` in window coordinates, keeps the grab offset in
local pixels, and maps the preview back into the unit square. `SnapGuides`
operates on the displayed coordinates so the tolerance stays four pixels
as the window changes size. The application stores only committed points.

Add `-- --headless` to exercise the gestures without opening a window.
