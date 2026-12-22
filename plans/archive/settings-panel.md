# Step 6 — Settings panel inventory

Status: Done (2026-12-18; step 6 gallery probes and controls implemented).

2026-12-18 · Source review at `bddd4b9c`. This expands [step 6](studio-editor-evaluation.md#recommended-execution-order)
with 7c and 7d. The original proposals follow the implementation summary.

## Implemented in the gallery

- **Knobs & sliders** demonstrates dial marks (#7a), optional effective
  readings on knobs and faders (#7b), and a working arc from 0 to 100
  on the full editable 0–120 dial (#7c). No new mapping is needed.
- **Property grid** uses `Badged` (#12) to reserve a stable margin around
  the control, even when both indicators are off.
- **Price interval** uses a separate `RangeSlider` (#13) with one local
  value for the whole interval. **Level & trace** compares the latest
  reading from `Gauge` (#14) with the peak from `LevelMeter`.
- **Wheel and touchpad experiment** (#7d) compares both policies on a
  focused pair of bars. It consumes small vertical events while focused.
  On 2026-12-20 the maintainer reported testing a mouse wheel and a
  precision touchpad and preferred the existing one-step-per-event policy.
  Keep accumulation in the gallery comparison only.

See the [gallery guide](../../apps/gallery/README.md) for the interactions.
The remaining sections describe the initial inventory and alternatives.

## What should share an implementation?

Extend a control when its value, gestures and focus rules stay the same.
Use a separate component when the number of editable values, mapping during
a gesture or ownership of live data changes. Start with composition when
two existing controls can express the interaction. Share a small calculation
after two implementations need it. Keep the existing defaults.

| Item | First experiment | Likely home if useful |
| --- | --- | --- |
| 7a | Add application marks to the existing dial. Compare with a marked fader. | `Knob` in `pert-ui-extras`. Consider `Slider` separately. |
| 7b | Show the effective value in a bound label beside the target. | A small addition to `DragFaceState` in `pert-ui-widgets`, with drawing in the interested faces. |
| 7c | Pair a full-domain number editor with a dial that has a preferred working range. | Example first. Consider a separate `WorkingRangeKnob` in extras only if the response to input must change. |
| 7d | Compare accumulated motion with the current one-event step on the same setting. | Private input calculation in the experiment. Keep the default until native trials. |
| 12 | Surround a control with a status indicator. | A single-child wrapper in `pert-ui-widgets` if useful across unrelated controls. |
| 13 | Move either endpoint or the whole selection in a price filter. | A separate `RangeSlider` in extras. |
| 14 | Compare a target, a measured value and warning bands. | Compose a readout first. Consider a separate gauge in extras for a different sampling policy. |

## Existing behavior and decisions

### 7a and 7b — Marks and a second reading

[`Fader::markers`](../../crates/pert-ui-extras/src/fader.rs) replaces, sorts and
deduplicates normalized reference positions. [`Knob`](../../crates/pert-ui-extras/src/knob.rs)
already draws its own scale on some variants. A reference is a specific
application position, independent of the scale ticks and arc origin. Reuse
the fader convention and test default, endpoint and duplicate marks at
small sizes. An update should only repaint. No snapping, extra hit regions
or new layout. Skip a slider builder until a horizontal use case needs it.

[`NumericControl`](../../crates/pert-ui-widgets/src/controls/numeric_controls.rs) reads the
snapshot and paints preview or base. Its `DragFaceState` supplies the snapped
and default positions to custom faces. The [gallery](../../apps/gallery/src/pages/controls.rs)
already toggles an effective overlay. Try a target of 60 and a measured
value of 45, then edit the target while the reading changes.

- [`effective`](../../crates/pert-ui-core/src/edit.rs) falls back to preview or
  base. Equality cannot distinguish a real equal reading from absence.
  Hide a coincident tick. Use a separate source if presence matters.
- [`set_effective`](../../crates/pert-ui-runtime/src/parameter_binding.rs) can supply
  values outside the domain. [`normalize`](../../crates/pert-ui-core/src/parameter.rs)
  requires a valid editable value. A stepped integer may also be between
  steps. Distinguish below, above and off-step readings in the probe.
  Keep exact text available. Never snap a reading into a write or let a
  failed normalization abort the editable control's update.
- Start with a bound label beside the control. Add a face field only if
  the drawing needs it. A face changes drawing, while `DragControl` owns
  input. Avoid adding flags for each visual combination to every control.

### 7c — Which values are valid?

Separate the permitted domain, preferred travel and warning threshold.
A warning can be painted without changing the mapping. A narrower working
range that fills the entire dial also changes how motion maps to values.

1. Give the parameter a valid domain of 0–120 and a preferred interval
   of 0–100. Bind [`InlineDecimal`](../../crates/pert-ui-widgets/src/text/text_fields/number_inputs.rs)
   to the same parameter. Enter 110. Preserve the canonical 110 through
   formatting, inspection, a press without motion and cancellation. Reject
   121. Repeat below a preferred lower bound and with a stepped integer.
2. First try a full-domain dial with the preferred interval highlighted.
   This keeps keyboard, wheel, drag and text aligned. Compare how easily
   users can select values in the preferred interval.
3. If finer travel is essential, try an independent dial that expands its
   displayed interval to include the starting value and freezes that mapping
   through the gesture. Test the first small movement from 110, both
   directions, reset, Escape, external replacement and a logarithmic scale.
   Check key and wheel steps before and after expansion. Verify inspection
   reports the canonical value even when its displayed position changes.
   Decide when it contracts before promoting it. A custom face alone cannot
   change the input mapping.

**Decision.** Show the preferred interval on the full editable scale.
Keep ordinary travel unchanged and skip the alternative in step 3.
If the host declares a hard maximum of 100, accepting 110 requires a separate
host decision about changing the specification. Parameter-bound number
editors reject a second `range`. Keep that validation and edit protocol intact.

**Typed requests, 2026-12-20.** Parameter number fields now offer
`on_range_request`. The host can explicitly widen the specification on
a typed save. The new bounds then apply to every bound control. There is
still only one authoritative domain. See the [draft contract](../../docs/contracts/text-drafts.md#text-and-draft-editing).

### 7d — Wheel and precision scrolling

The [native adapter](../../crates/pert-ui/src/platform.rs) converts lines
to 40 logical pixels per line and physical pixels by viewport scale before
dispatching `Scroll(Point)`. The widget cannot identify the device from
this event. The [numeric controls](../../crates/pert-ui-widgets/src/controls/numeric_controls.rs)
step once per eligible nonzero vertical event while focused. Preserve that
focus requirement in both trials. A wheel over an unfocused control should
still scroll its parent. A focused number editor can
instead step a draft. Keep these paths distinct.

Compare one 40-pixel event with eight 5-pixel events, a reversal, a large
burst, Shift, horizontal motion, endpoints and an active key or pointer edit.
Try a signed remainder with 40 pixels as a trial threshold. Bound the work
per event. Clear pending motion on focus loss, hiding, rebinding, permission
loss and gesture takeover. Test whether a subthreshold event scrolls the
parent or gets swallowed. Measure accidental edits and lost scrolling with
a wheel and precision touchpad on a nested panel. Synthetic sequences can
verify arithmetic alone. Keep this experiment outside the default controls.

### 12 — Decorations

[`Container`](../../crates/pert-ui-widgets/src/layout/container.rs) already provides
padding and styling. [`paint_foreground` and `hit_test_foreground`](../../crates/pert-ui-runtime/src/runtime.rs)
let a wrapper paint over its child and optionally intercept hits. Start
with a passive mark inside the allocation. Compare two corner marks on
a compact knob and a text input across densities and zoom. Check the focus
ring, value text, clipping, pointer capture and unchanged tab order.
Use an adjacent accessible control for an action. A hoverable badge needs
its own hit area and help policy.

**Decision.** Reserve a stable margin around the child for status dots. Drawing outside the allocation conflicts
with ancestor clipping. Avoid changing clipping globally for this case.

### 13 — A pair is one edit

Two number inputs suffice for exact endpoints. Add a separate range control
when users need to move the interval as a unit. Prototype one validated
pair, with a single commit or cancellation. Two independent slider writes
could expose a reversed interval or a half-applied update. Do not bind a
pair of authoritative parameters without an atomic host operation.

Use a 20–60 selection on a 0–100 price scale. Moving the band to the right
limit should yield 60–100. Test continuous and stepped scales, minimum gap,
crossing, Escape, capture loss and permission revocation. Reach each
coincident handle by pointer and keyboard, including at 0–0 and 100–100
when the minimum gap is zero. Inspection should expose
both endpoints and the active part. Reuse `DragTooltip` for feedback.

### 14 — Peak level or latest reading?

[`LevelMeter`](../../crates/pert-ui-widgets/src/controls/live_widgets.rs) folds peaks
over retained arrivals and can hold a peak marker. A quiet connected source
retains its last level. A disconnected source returns to a muted default.
The [live mixer](../../examples/live-mixer/src/main.rs) exercises the existing path.

For a temperature gauge, feed 80 then 40 in one drain. A latest-value gauge
should show 40 while a peak display should show 80. First try a label and
reference beside the existing meter. If latest-value behavior is needed,
prototype a separate gauge with bands and a secondary mark. Distinguish
zero, quiet, disconnected and missing data. Let the host decide age limits
and retain resettable warnings. Verify hidden views stop subscribing and
that resetting a warning never changes the source.

## Suggested first slice

Use the gallery's [property grid](../../apps/gallery/src/pages/properties.rs)
and existing parameter examples to compare a plain dial, a marked dial,
an effective reading and a numeric editor. Keep the same parameter and
test that passive updates never interrupt a drag. Then try the price
interval separately. Add a standalone settings example only if the
interaction between several rows warrants it. Keep the wheel trial
independent so the other work can proceed without device evidence.
