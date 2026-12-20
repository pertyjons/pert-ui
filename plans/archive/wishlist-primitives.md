# General component primitives

Status: Done (implemented in `e7f27501`; evaluated in [interval-evaluation.md](interval-evaluation.md)).

Scope from the interval editor experiment, based on 1f521f6. This is a design
and acceptance plan. Names in the plan are sketches until implemented. The
editor is being developed independently. Keep the library usable without it,
and exercise the same cases through the public facade. No new dependencies,
domain types, feature flags, timers or persistent formats.

## Input freshness

A signal write before the next external pointer or key event must have the
same effect on the event recipient whether subscribed directly or via map,
combine or a chain. Settle queued computations before the existing pending
component check, preserving conditional flush, phase guards, error propagation,
release cleanup and the update wave bound. Inspect native and headless routes,
including internal refreshes. Do not promise synchronous updates during a
handler. Test a captured gesture revoked immediately before release without
a get or explicit flush, and a key handler, including unchanged mapped output.

## Overlay scrollbars

Expose the existing widgets geometry through a typed axis, measured metrics,
track hit, grab, clamped drag and themed paint. Use finite f64 content and
offset, f32 rectangles, optional crossing space, minimum thumb and no travel
on a short track. Reject invalid inputs. Keep capture, cancellation, hover
state and offset ownership in the enclosing component. Share the arithmetic
with existing consumers. Test both axes, ends, track presses, tiny tracks,
density and long extents. A standalone child is unnecessary.

## Navigation icons

Add First, Previous, Next and Last roles using first_page, skip_previous,
skip_next and last_page. Follow existing glyph and replacement paths.
Exercise defaults and overrides. Actions and accessible labels stay in the app.

## Shape inner shadows

Expose Painter::inner_shadow_shape. Distinguish the analytic shape caster
in the scene and preserve that distinction through composition. Reuse Shadow
parameters without changing mask, path or text semantics. Prepare a stationary
sharp boundary and a translated blurred hole with negated spread. Clip to
the original shape and ordinary component clip. A collapsed hole fills the
shape. Zero blur uses the positive coverage difference to avoid a seam for
coincident edges. Positive blur uses shape coverage times one minus hole
coverage. Keep the outer fast path. Use the same prepared boundaries in CPU
and WGSL, including clipped origins and layer shifts. Check rounded, cut,
zero blur, spread, offset, scale and clipping, including real GPU parity.
A gradient remains appropriate for an isolated straight edge.

## Scalar transitions

Add a runtime value with explicit start time, duration and easing, pure
sampling and retargeting from the current value. Same target preserves time.
Provide an update helper using now, motion and animate only while active.
Reduced motion snaps permanently to the target, zero duration is immediate,
hidden time elapses and missed frames skip ahead. Test reversal, completion,
preference changes and idle deadlines. Manual animate remains for continuous
or custom motion. No global engine.

## Scroll positions

Use optional per-axis shared Signal<Length> bindings on ScrollArea, including
a single-area use case. Default unbound axes keep existing behavior. A binding
owns the requested logical offset, including at mount and restore. Each area
clamps locally on arrangement without publishing. User and reveal changes
write only moved axes in the event phase. Last write wins, the next drag
movement may supersede an application write. Followers report Application
after settlement, source keeps User or Reveal. Preserve coalescing, propagate
errors, replace bindings on redescription, retain local offset on detach.
Test two-way same-frame sync, unequal ranges and regrowth, origin, rebind,
restore, no loops. Keep reveal for target navigation and on_scroll for
observation. No shared mounted controller.

## Ruler marks

Extend AxisMapping with a caller-provided set of finite positive steps.
Select the smallest satisfying minimum spacing, with no result when none
fits. Extract common bounded index-based iteration with the same visibility,
precision and ordering as decimal ticks. Keep tick_step and ticks as defaults.
Test 240/960/3840 at thresholds, negative and distant origins, invalid inputs
and the existing cap. Formatting, accent and snapping remain host decisions.

## Gallery

Use the shadow editor's caster selector to compare Box and Inner. Paint the
inner rim after the rounded fill, keep the color and effect controls live,
and show the corresponding Rust in the code panel. Check changing presets
on the same caster and switching back to a path.

## Verification

Run the workspace gate in AGENTS.md, regenerate and inspect API listings,
exercise native CPU/GPU parity where available and record missing platforms.
Review code and contracts independently with Claude and agy before integration.

## Decisions after independent design review

- Include drag_pointer in the settle path, routing errors through its normal
  release cleanup. Settle the runtime-wide computation queue after physical
  bookkeeping, before deciding whether local readers require a flush.
- A thumb grab keeps the exact f64 starting offset. With a bound scroll axis
  a stationary synthetic move or release must not undo an application write.
  Preserve geometry-following for unbound controls. Save effective offsets,
  validate saved values even for bound axes and ignore them there. Initial
  nonzero bound movement reports Application from a zero baseline. Movement
  in a short view starts from its effective offset. Publish before adoption.
- Use the stationary caster for layer bounds, span and culling. An absent
  hole means full shape. Never use a hole's solid box for a color fill.
  Extend the GPU record for a second boundary and check buffer limits with
  the new stride. Keep snapped sharp edges and unsnapped blur. Exercise
  layers, clipped-away holes and bright rims over black.
- Runtime time is authoritative. Native key and button events already flush
  at runtime_now in platform/mod.rs. Custom hosts must advance time before
  dispatch after idle. Test a new target after a long idle interval.
- Compare step * pixels_per_unit directly with the spacing. Reject the
  entire set for any invalid step. Input order and duplicates do not matter.
