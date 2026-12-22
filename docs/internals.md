# Implementation notes

This document is for maintainers. It records the implementation rationale and
internal ordering behind some rules of the
[state, composition and interaction contracts](contracts.md). Every guarantee
an application, a custom component or a custom host relies on is stated in
contracts.md; what is here explains how the runtime keeps those guarantees
and may change with the implementation. When a detail here becomes something
others rely on, state it in contracts.md instead.


## Where runtime code lives

In `crates/pert-ui-runtime/src`, a domain directory (`input/`, `layout/`,
`live_data/`, `painting/`, `text/`, `theme/`, `tooling/`, `workspace/`) holds
the types and rules of its area. The files under `runtime/` hold the state and
the `impl Runtime` blocks that act on the mounted tree, usually under the same
name: `input/drag.rs` defines the drag vocabulary and `runtime/drag.rs` runs the
session.

The directories depend on each other in one cycle, because `Runtime`,
`Component`, `Element`, `Painter` and text preparation name each other in their
signatures. They are places to look, not boundaries that could become packages.

## Contents

- [Where runtime code lives](#where-runtime-code-lives)
- [Surface admission and command queries](#surface-admission-and-command-queries)
- [Notification delivery](#notification-delivery)
- [Failure provenance](#failure-provenance)

## Surface admission and command queries

These notes belong to [menus, pickers and
dialogs](contracts/composition.md#menus-pickers-and-dialogs).

Error recovery records the current kind and retries incomplete admission; no-flush
command queries read the current kind rather than a cached admission kind. A
command listing shares one pass over all mounted nodes across all rows. Command
invocation and native key routing, after flushing all presentation roots before
admission, inspect the synchronized surface frontier without repeating the full
declaration walk; command queries add newly shown roots missing from the last
synchronized frontier.

## Notification delivery

These notes belong to [delivery order and hidden
windows](contracts/data-ownership.md#delivery-order-and-hidden-windows).

Preparation follows the mounted incarnation's current owner and repeats visible
presentation settlement after callback writes, without replaying the mailbox,
task or timer delivery frontiers.

ToolWindows associates each reported change with its own delivery slot,
separate from housekeeping, so interleaved layout changes retain request order.
Detached-panel housekeeping requests coalesce while one wakeup is pending,
including hidden roots.

## Failure provenance

These notes belong to [failure cleanup in
components](contracts/component-and-host-authors.md#failure-cleanup-in-components).

Pending notification requests hold weak input provenance, which is why a request
cannot retarget a later event. Nested input calls share
request lineage, and each call classifies errors against its own part of it.
Queued reveals carry their request's weak provenance while they invoke container
reveal hooks.

## Extending numeric controls

The shared numeric control owns the edit session, accumulated movement,
keyboard and wheel handling, permission changes, cancellation, readout,
focus and inspection. Keeping them together prevents a custom presentation
from committing a cancelled gesture or losing a stepped value to rounding.
The extension point is a relative vertical drag control with a replaceable
square or rectangular face. The face supplies its preferred size, full-range travel and
drawing, including the visual mapping from normalized value and default.
It selects whether double-click resets the parameter. Linear sliders keep
their absolute press mapping and the inline editor stays private.

A face can select its own defaults by density. Layout must track that read
even when the two density presets have identical built-in metrics. A face
change that affects only paint must preserve layout and the current edit.
The facade exposes the same contracts to the extras package and to hosts.
Extras owns the geometry and marks of each face. By default a square fits
above the readout. A rectangular face supplies a preferred height and fills
the available space. Either face can place the readout above. A collapsed
rectangle stays distinct from missing geometry and receives no pointer hits.

`MeasureContext::density` records a separate layout dependency. Arrangement
retains that density for paint. `DragFaceState` supplies the allocated rectangle,
snapped position, default, accent, editability, hover and active pointer drag. Redescription compares
the face's size, fit, readout placement and travel at the arranged density separately from visual
equality. The extras package supplies density defaults and per-control
overrides in place of global dial-specific theme roles.
