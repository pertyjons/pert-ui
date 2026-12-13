# Vertical parameter fader

Revision 2, 2026-12-13. See the [implementation](../crates/pert-ui-extras/src/fader.rs)
for runnable examples. The fragment below illustrates the design. Application
migration remains separate.

## Goal and boundaries

One `pert_ui_extras::Fader<T>` edits one `Parameter<T>` with the interaction
of [Knob](../crates/pert-ui-extras/src/knob.rs). A bank is an ordinary row
of individually keyed controls. Use the same parameter to present a dial,
fader or separate editor. A vertical Slider remains the choice for jumping
to the pressed position. A custom DragFace remains the advanced option for
a different drawing. The fader saves consumers from writing a face and
handling its layout themselves.

Use a narrow vertical track, a short horizontal
handle, a colored extent from a chosen origin, reference marks, a numeric
readout above and a separate label below. The host chooses labels, order,
formatting, mappings, permissions, history and conflict resolution. No
channel count, audio units, special master control or aggregate inspection
protocol enters the library. Defer shadows, gradients, appearance APIs and
new theme roles. Follow the [package boundaries](../docs/architecture.md)
and [component contracts](../docs/contracts.md).

## Public surface

Export Fader and FaderOrigin from extras only. Use the same sealed DragValue
families as Knob, defaulting T to f32. Builders consume and return Self,
replace previous values and retain Knob's fallible precision API and
composing permission restrictions.

| Item | Contract |
|---|---|
| `Fader::new(parameter)` | Continuous f32 or stepped i64. Vertical, minimum at bottom, maximum at top. |
| `width(Length)`, `height(Length)` | Preferred face dimensions in logical pixels, excluding readout and gap. Compact 30 × 104, Standard 36 × 128, Comfortable 44 × 152. Each override is independent. Zero requests zero on that axis. |
| `travel(Length)` | Distance for a full relative drag. Default to the nominal handle span, computing `(preferred_height.get() - 8.0).max(1.0)` before constructing Length. Focus clearance and actual allocation do not change this distance. Explicit values use Knob's one-pixel floor. Resizing the allocation alone leaves sensitivity unchanged. |
| `fill_origin(FaderOrigin)` | Public non-exhaustive enum with Minimum (default), Default (parameter default), Position(NormalizedValue). No effect on reset. |
| `markers(impl IntoIterator<Item = NormalizedValue>)` | Own a fixed list at construction, empty by default. Replace on each call. Sort and deduplicate eagerly using NormalizedValue ordering. Equivalent lists compare equal. Paint in linear time without sorting or allocating marker storage. No snapping or hit targets. |
| `show_value`, `style`, `unit`, `format`, `decimal_places` | Mirror Knob signatures, validation, precedence and stable width hints. Hidden by default, MonospaceMicro. Precision applies only to f32. A visible value sits above the face. |
| `enabled`, `disabled` | Same Permission and parameter authority rules as Knob. |

Keep FaderOrigin separate from ArcOrigin to allow arbitrary positions on the
track without extending the dial API. Derive Clone, Copy, Debug, Default,
PartialEq and Eq.

Positions use the public validated 0..=1 type. For a mark at a domain value,
normalize it through the parameter specification and propagate errors. A
fixed position stays fixed when the mapping changes. Redescribe to refresh
domain-derived positions. Default follows the current specification. This
distinction matters when zero, the default and another reference differ.

Illustrative fragment for an existing signed parameter whose range includes
0 and 1, with errors propagated by the caller:

```rust
use pert_ui::parameter::NormalizedValue;
use pert_ui_extras::{Fader, FaderOrigin};

let spec = amount.spec()?;
let origin: NormalizedValue = spec.normalize(&0.0)?;
let reference = spec.normalize(&1.0)?;
let control = Fader::new(amount)
    .fill_origin(FaderOrigin::Position(origin))
    .markers([origin, reference])
    .show_value(true);
```

## Shared layout and input

Extend [DragFace and DragControl](../crates/pert-ui-runtime/src/numeric_controls.rs)
through the public facade. Keep required `side(density)` as the preferred
horizontal side length for backwards compatibility. Add provided methods:

- `rectangular_height(density) -> Option<Length>` defaults to None. None
  measures a square of the given side and arranges the largest fitting
  square, centered horizontally at the top of the remaining space.
  Some(height) measures side × height and fills the remaining rectangle.
  Fader returns Some even for equal dimensions or zero height. One option
  selects both measurement and fit, so they cannot disagree.
- `readout_above() -> bool` defaults to false. Fader returns true. Reserve
  the readout at the indicated edge before fitting either face. A square
  leaves excess height below it in either case.

Add `editable: bool` and `dragging: bool` to non-exhaustive DragFaceState.
Use the shared editability decision for editable. Set dragging only while
editable with an active pointer drag, including initial capture and moves
outside. Keep hover independent. Non-editable faces use state.accent for
both fill and handle (OnSurface when read-only, Muted otherwise). No face
infers permission by comparing colors. Ensure repaint at both transitions
even without value movement.
Expose these capabilities equally to third-party faces. Preserve Knob's
layout, hit testing, reset policy and drawing, including under excess height.

Measure the maximum of face and visible readout widths and the sum of
preferred height, visible readout height and one IconGap when visible.
Center the stable readout slot horizontally, clip to available space,
reserve its height first and then as much gap as fits. Put the face below.
Hidden readouts reserve nothing. Use the arranged face for hit testing,
focus and painting. Keep an arranged zero-area rectangle
distinct from missing geometry. Its half-open bounds contain no points.
Require positive area for face hits and the editable ResizeVertical cursor.
Skip face drawing and the focus ring when collapsed, retaining the readout,
error handling and normal keyboard focus policy. Readout,
gap and external label do not start drags or wheel edits.

Delegate input, lifecycle and inspection to DragControl. A primary press
anywhere on the face takes capture on successful begin without jumping.
Up increases. Use accumulated relative movement with Shift precision for
continuous values and whole-step snapping for integers. Shift leaves integer travel unchanged. Test parity with Shift held and toggled mid-drag,
without introducing a separate Fader policy. Use Knob's release
rules, including cancellation for a click or a stepped drag that never
changed step. A drag away and back follows Knob's gesture history. Avoid
a separate final-value comparison. Double-click and Backspace reset to the
typed default. Match arrows, Page keys, Home/End, held-key repeats, focused
wheel, Escape and focus loss. Retain the same rejection, cancellation,
supersession and remote submission semantics. Preserve exact integer
inspection and the shared control's precision limits.

Same key and parameter retain focus and the edit under the existing geometry
and input-context rules. Reconcile preferred dimensions, fit, readout
placement and travel for layout. Track density changes. Origin and mark
changes repaint only. Reuse shared readout invalidation and formatting.
Omitted properties restore defaults. Permission revocation cancels the edit.
A replacement binding cannot inherit a drag. No reconciliation writes.

## Drawing and acceptance

Use flat theme colors. Reserve the [focus ring](../crates/pert-ui-runtime/src/shapes.rs)
inset on all sides even at rest. Use zero for zero FocusWidth, otherwise
FocusWidth plus Painter::FOCUS_CONTRAST_WIDTH. Skip decorations if this
exhausts either dimension. Center an Outline track 3 logical pixels wide
in the inner area. Use square corners for track and fill. Inset
each end by half the handle height. For position p, place the handle center
at the upper endpoint plus (1 − p) times the usable span. Use the same
mapping for origin and marks. Draw fill between origin and snapped position,
empty at equality. Use Primary above origin and Secondary below while
editable. Use the shared read-only or disabled accent otherwise. Draw Muted
horizontal marks over the fill and the handle last. Start with 14 × 1 marks
and a 22 × 8 handle with radius 2, OnSurface at rest, Primary on editable
hover or drag and Muted when disabled. Limit dimensions and radii to fit the inner area,
skip marks for a nonpositive span or inner height below one,
skip empty geometry and keep endpoints inside the face. Keep the shared
readout colors, focus ring and rejection outline. No idle polling.

Implementation acceptance requires:

1. Run equivalent Knob and Fader event traces against independent parameters.
   Set equal explicit travel for comparisons. Separately test default travel
   by density, height override, the one-pixel floor and allocation changes.
   Compare previews, terminal events and inspection for continuous, nonlinear,
   stepped and remote cases. Include an unmoved click, a return to origin,
   reset away from fill origin, wheel at limits, capture outside, loss of
   focus, hiding, unmount, rebinding, permission loss and refusal.
2. Test an unchanged custom square face and an external rectangular face.
   Cover constrained layout, zero area, excess space, density and style
   changes, marker replacement, active redescription and readout clipping.
   Check top, gap, track and adjacent-column hits in a keyed row. Verify
   cursor exclusion over readout, gap, collapsed and non-editable faces.
   Test precision overflow and compile-fail precision on i64. Assert layout
   for fit, size, travel or readout placement changes, paint for changed
   marks or origin and no invalidation for equivalent marker sets.
3. Compare CPU captures across palettes, densities and fractional scale.
   Check endpoints, coincident marks, opposite sides of a noncentral origin,
   snapped positions, hover, drag, disabled, read-only, focus and rejection.
   Verify both endpoints with focus. Assert repaint on a stationary press,
   drag outside
   with hover cleared, release outside and host cancellation without a value
   change. Check that the handle returns to rest outside and painting stops.
   Show a compact labeled row and a dial sharing a parameter in the gallery.
   Demonstrate percentage formatting with NumberFormat and independent
   controls after reordering.
4. Supply public doctests, guide and contract updates, changelog and API
   listings with implementation. Update square-only and below-only wording
   on DragFace, DragFaceState, DragControl and the shared readout builders.
   Include Fader in the permission and editing contracts. Run the [public API gate](../AGENTS.md#verification-and-review)
   and record native evidence separately. No dependency on a consumer checkout.

Before any host migration, compare the host's revision at press with the
revision used at proposal submission. Preserve its conflict policy explicitly
and verify how a return to the starting value affects undo. These decisions
belong to the host.

## Design review

On 2026-12-13 agy reviewed revision 1 against the supplied Knob, numeric
control and design sources. The review identified three blockers. Revision 2
makes editability explicit, defines collapsed geometry and couples rectangular
measurement to fit in one optional method. It keeps existing square faces
source-compatible. The revision also clarifies origin ownership, marker
equality, focus clearance, sensitivity and verification. The review covered design only.

Agy rechecked revision 2 and confirmed that all three blockers were resolved.
Author review verified that [NormalizedValue](../crates/pert-ui-core/src/normalized.rs)
implements Eq. Retaining the name `side` for the horizontal dimension avoids
a required migration for existing DragFace implementations.

## Implementation evidence

On 2026-12-13 agy reviewed the supplied implementation and tests against
revision 2 and reported no blocking or concrete correctness concerns.
The workspace gate passed. The generated API changes cover extras and the
runtime. The [fader tests](../crates/pert-ui-extras/tests/controls/fader.rs)
exercise input and CPU rendering. The gallery's `input` page demonstrates
the shared and independent bindings. A headless CPU capture of `key:fader-row`
at scale 2 was inspected after centering the captions.

`cargo run --locked -p pert-ui-native-checks -- interaction` passed both the
GPU and CPU gallery interaction checks on Fedora Linux 45 Workstation,
kernel 7.3.8-300.fc45.x86_64, GNOME Wayland, Mutter 51.2. The selected
checks did not report the adapter, driver or window scale. They exercise
the dial in a native window. Direct fader gestures were tested headlessly.
No Windows or macOS run was performed for this change.
