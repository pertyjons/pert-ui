# Inspecting and testing interactive layouts

Investigated 2026-12-16 on baseline `e7f2750`; see [Results](#results). The
probes are a headless example using only the public facade. These are investigation IDs shared with application
test plans. No public additions or inspection schema changes are decided.

## First probe

Mount a labeled numeric field in a scroll view with a second instance in another
container. Test a visible field, a scrolled-out field, an overlapping input
surface and a field before first layout. Record the intended target and window,
committed geometry, clip, semantic state and actual recipient of pointer input.

Use [inspection](../../docs/contracts/inspection.md#inspection-and-diagnostics) and
[driver behavior](../../crates/runtime/src/testing.rs) as the baseline.
Read before calling `Driver::click`, which requests reveal. Compare a raw
pointer sequence at the original point with a separate run allowing reveal.
A check fails if inspection changes focus, selection or scrolling, if unknown
geometry passes as visible, or if a different recipient counts as success.

First try to express each check as an application test. If the public API
suffices, publish a small example and close the investigation with evidence.
Otherwise record the smallest failing case before proposing a library change.

## Work order

| ID | Question | Observable check |
|---|---|---|
| UI-006 | Can a test distinguish clipped, covered and unmeasured controls? | Run the first probe. Include an overlay that passes pointer events through. Geometry alone cannot establish input delivery. |
| UI-005 | Can tests repeat drag, hover, scroll and cancel without leaking held input? | Cancel a drag outside the control. A fresh click works and no later movement edits the old value. |
| UI-008 | Can a caller assert alignment and spacing in a common coordinate space? | Compare two fields at two zoom levels with caller-supplied tolerance. Reject a displaced field and cross-window comparisons without a mapping. |
| UI-007 | Can a test detect text overflow? | Compare fitting, wrapped, deliberately elided and unexpectedly clipped text with fixed fonts. The application decides which policy is acceptable. |
| UI-009 | Can a caller compare scoped inspection results? | Change one value, then remount a same-key control. Distinguish value change from replacement. Report incomplete or incompatible snapshots. |
| UI-016 | Can callers reproduce scoped captures? | Repeat a CPU capture with fixed time, scale and fonts. A deliberate border change appears in the target. An unrelated change outside it does not. |
| UI-017 | Can a caller replay input safely? | Replay the UI-005 sequence in a fresh fixture. Stop on ambiguous targets or a missing window. Keep concealed input out of traces. |

The order was UI-006 first, then UI-005 and UI-008 on the same fixture.
For custom drawing try existing semantic items and local bounds before
adding metadata. Test clipping, zoom and detachment against actual hit regions.

## Results

Every question can be answered by an application test with the existing public
API. The checks are the packaged
[`layout_checks`](../../crates/ui/examples/layout_checks/main.rs) example
(0.3.179), whose headless session runs in the workspace gate:

```sh
cargo run --locked -p pert-ui --features png,svg,desktop-cpu --example layout_checks
```

No public item and no inspection schema changed. The helpers stay in the
example, since each encodes a choice the application makes.

| ID | Result | Where |
|---|---|---|
| UI-006 | Yes. No border box is unmeasured, an empty clip is no visible area; `visible` is true for both. A cover shows only in delivery: profiling one press names each component that received it. `Driver::click` reveals first, a raw press at the same point went to the field below. Inspection left the snapshot unchanged. | `placement.rs` |
| UI-005 | Yes. A drag with an active preview, cancelled outside the control or dropped by a failed check, commits nothing, and later movement and a fresh drag behave normally. The runtime does not report held pointer buttons, so the test's guard knows when to cancel. | `gestures.rs` |
| UI-008 | Yes. Offsets divided by `view_scale` keep one tolerance at every zoom. Differing windows, differing scales and unmeasured boxes are refused. | `alignment.rs` |
| UI-007 | Yes, since 0.4.1. An ellipsis is reported as `truncated`, and text larger than its box as `text_overflows`. Validation is silent, since an application may want either. The check also lays the label out alone, to tell in advance how a text would show in a box, for plain one-paragraph text in the default context. | `text.rs` |
| UI-009 | Yes, for components with a key path. The incarnation id separates a replaced component from a changed value. Truncated results, queries without semantics, other queries and other runtimes are refused; a result names neither its query nor its runtime, so the caller keeps both. | `snapshots.rs` |
| UI-016 | Yes, on the CPU renderer with the bundled fonts, at scale 1.5 and a fixed clock: byte-equal across runtimes. A border change shows in the target, an outside change does not. Anything drawn over the target is part of its image. | `captures.rs` |
| UI-017 | Yes. Steps name a key path or a role and label, and the detached view they were in. Ambiguous, missing, out-of-view and unfocused targets, a covered press, a missing window, and leaving the window of a held drag stop the replay with nothing held. Typing is quoted only when profiling shows that a component which says it conceals nothing received it. Focus that moves during delivery is found only afterwards, so traces belong in fixtures without real data. | `replay.rs` |
| Custom drawing | Semantic items with local bounds suffice. Their rectangles matched the hit regions when zoomed, clipped and detached, and were absent before the new window's layout. | `painted.rs` |

The gap in UI-007 matters to a tool that has only a snapshot or query result.
The smallest failing case is the `too-low` label in `text.rs`, a 120 x 30 box
around a label that wraps to three lines. The
maintainer deferred a library change on 2026-12-16 until further notice, so
the check in `text.rs` is the supported way for now.

Three rounds of independent Codex review found defects in earlier versions of
the helpers, mostly in replay: focus that moves while text is delivered, and
gestures held in another window. The example has a check for each of those.

The results cover headless layout and the CPU renderer. Native windows, GPU
images and the Windows and macOS platforms were not part of the probes.
Pertylizer adopts and verifies the checks in its own repository.

## Ownership and handoff

The pert-ui team independently prioritizes, designs, implements, tests,
reviews and releases framework changes. For this work, contributors working
from Pertylizer may edit only this plan in the pert-ui repository. Shared IDs
coordinate requests and verification. Pertylizer owns adoption and application
tests in its own repository.

The library supplies generic primitives. Applications own transport, MCP,
domain identity, fixture data, design rules and screenshot approval. Keep
the runtime independent of windows and GPU dependencies. Follow the
[verification guide](../../docs/verification.md) for the affected surface.
A snapshot format change needs its own schema decision and compatibility tests.

Record the ID, reproduction, tested revision, result and implementation commit
when available. Library tests must run without a consumer checkout. A consumer
verifies the original workflow separately after adopting the revision.

Two earlier requests already have library changes in `45b658f`. Center size
limits and reactive tool expansion await consumer verification. Avoid opening
duplicates. Domain-specific grid editing stays with the host. Text selection
and line-number requests are separate editor work.
