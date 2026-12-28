# An optional MCP adapter for pert-ui applications

Status: Draft

An AI client should be able to start a test application, find a control by
name, drag it, read the resulting value and inspect the rendered pixels.
The first end-to-end test uses a gallery slider over a real Model Context
Protocol (MCP) stdio connection. A successful response must let the client
distinguish input delivery, an observed state change and a rendered frame.

## 0. Decide ownership and check the public API

[Project instructions](../AGENTS.md), [runtime instructions](../crates/runtime/AGENTS.md)
and the [diagnostics guide](../crates/ui/src/guide/diagnostics.md) currently
place MCP in applications. Shipping an official adapter needs an explicit
change to that decision. If accepted, update those documents, the
[package boundaries](../docs/architecture.md) and their diagram together.
This proposal leaves the current policy in force pending that decision.

- Add an initially unpublished workspace member at `crates/mcp`, outside
  `default-members`. It depends on the public `pert-ui` facade with default
  features disabled. Enable `cpu` for the headless host and `serde` where
  inspection serialization is needed. The application opts into the adapter
  through its own optional dependency and feature.
- Keep the facade, runtime and core independent of the protocol. Evaluate
  `rmcp`, `schemars` and Tokio behind the adapter boundary. Centralize
  dependencies in the workspace and check the pinned toolchain and lints.
  Keep SDK types out of public signatures.
- Recheck the public API on the implementation revision. Start with the
  [interactive layout probes](ui-tooling/README.md) and their
  [layout_checks example](../crates/ui/examples/layout_checks/main.rs).
  Compile a facade-only probe for window selection, inspection, a strict
  click, capture and cancellation. Use `Runtime::native_windows` to match
  window identities and `Selector::id` to look up a mounted incarnation.
- Verify how to obtain a `WidgetId` for explicit reveal or focus when a part
  lacks a key path. An inspection record alone does not supply that handle.
  Try an application-provided root and scoped part lookup. Return an explicit
  unsupported result where resolution fails. Require a minimal reproduction
  before proposing a runtime change.

## 1A. Read-only gallery session

Start on Linux with a single local stdio client. The application chooses when
to claim stdio, which capabilities to grant and when to attach to a mounted
runtime. Reserve stdout for protocol messages and send diagnostics to stderr.
Define a bounded startup timeout and a clear response before attachment.
Handle initialization failure, EOF, client termination and application exit
without blocking the UI thread on a worker or a pipe.

Use a shared tool implementation with separate host responsibilities.

- **Native.** Attach inside `App::new` and keep the session alongside the
  application state. Leave wake delivery, time, event dispatch and rendering
  with `App`. Check early that a request wakes an idle native window.
- **Headless.** Add a separate interactive gallery mode using
  [MountedGallery::mount](../apps/gallery/src/lib.rs). Preserve the existing
  `--headless` check. Provide a build path without the gallery binary's
  current `native` requirement. Set a viewport and fixed fonts, enable
  captures and drive deadlines, wake delivery, window flushes and
  `CpuRenderer::serve_captures` in the host loop. Report shutdown failures
  and check clean termination with live gallery data running.

Use a bounded `InspectionService` for cross-thread requests. Keep the service
alive for the session. Only owned results leave the UI thread. The protocol
worker waits for replies, converts typed errors into compact protocol errors
and encodes images. Preserve `InspectionReply::flush_error` even when a value
is present. Never wait for a capture on the thread that must render it.

| Proposed tool | First contract |
|---|---|
| `ui_info` | Report host mode, clock mode, protocol version, supported operations and granted capabilities. |
| `ui_inspect` | Filter by window, scope, key, role, name or focus. Return compact semantics by default, optional geometry, items and details, explicit truncation and stable paging within a bounded snapshot. |
| `ui_capture` | Return a PNG for a window, region or component with actual region, scale, clipping, window, runtime time and overlay status. Cap pixels and encoded bytes. |
| `ui_check` | Report validation errors and optional advisories with `ValidationReport::enabled` and `pending`. Distinguish unavailable checks from a clean result. |

Keep read access, images, input, diagnostic changes and test-host controls
separately grantable. Expose application state only through an explicit
provider such as `InspectionService::set_application`. Exclude concealed text
from replies, logs, traces and error echoes. Treat images as sensitive.
Prefer inline images. Any later file output uses application-selected
storage and server-generated names.

Keep session action sequences, observation IDs, inspection schema versions,
runtime timestamps and optional document revisions distinct. Multiple
changes can share a timestamp. A capture may show a later state than the
action result. Report known intervening changes and avoid promising an
atomic image and state pair.

**Exit check.** Launch the gallery as a subprocess, negotiate MCP, inspect a
control, decode its image and check validation availability in debug and
release. Test denied operations, bounded replies, failed flushes and shutdown.
Run an early native smoke test before fixing the attachment API.

## 1B. Input with cancellation and observable results

Add `ui_input` for click, hover, scroll, complete drags, keys, chords and
text. Begin with bounded sequences that leave no held input on return.
Use a typed `Runtime::mailbox` and `UiSender`. Validate arguments before
dispatch. Recheck mutable preconditions on the UI thread before each effect.

1. Bind opaque targets to a session, window and mounted incarnation. Reject
   replaced, moved, hidden, ambiguous or unavailable targets. Require the
   intended focus for keys and text. Honor modal surfaces and check any
   application-supplied revision precondition.
2. Use committed geometry after pending layout has settled. For a strict
   click, choose a point inside the visible clipped area and check
   `Runtime::press_target`. Only accept the intended enabled control or
   a permitted child. Reject an unrelated capture, active drag, blocking
   surface, dismissal or empty hit. Keep explicit coordinates and reveal
   separate. `Driver::click` automatically reveals the control.
3. Dispatch through runtime input routing. Define single and double click
   timing for each clock mode. Report the predicted first recipient separately
   from handling and observed changes. A child can pass the event to a parent.
   Read back directly on the UI thread where possible. If work is pending,
   return that fact or observe it on a later host turn.
4. Return tool refusals through the reply channel so they do not fail the
   host flush. Preserve real runtime errors and completed step counts.
   Never imply rollback of effects already committed.

Give each request a deadline and an atomic transition from queued to started
or cancelled. Revoke a session independently of mailbox capacity. Check
revocation between steps. A timed-out queued operation must never execute.
If execution started and the outcome is unknown, report that uncertainty and
require fresh inspection before retrying.

**Exit check.** Find a slider, drag it, verify the value and capture its
appearance over stdio. Test partial clipping, a disabled control, a composite
child, a covering dialog and same-key replacement. Stall the UI, fill the
queue, expire a command, disconnect and resume. Verify no late click and no
stuck input.

## 2. Native interaction and waits

- Add window selection, `ui_hit_test`, popup and dialog coverage. Restore the
  previous window if it survives. Test native CPU and GPU presentation.
- Add gestures across calls using runtime pointer events. Track the owning
  session, window, held keys and buttons with an expiry. `PointerDrag` borrows
  the runtime for its lifetime. Do not retain it across calls.
- Prefer dedicated test sessions. Refuse conflicting human input. On failure,
  expiry or disconnect, cancel held input in affected windows without
  synthesizing a release that might commit an edit. Test focus loss, a human
  holding Shift and a fresh interaction after cancellation.
- Implement `ui_wait` with bounded observations scheduled outside UI
  callbacks. A nested flush in a mailbox handler delivers no more mailbox
  messages. `Driver::wait_until` sleeps with the runtime clock fixed and
  `Driver::settle` advances it. Keep native time under host control.
  Test a timer, a background result, a hidden window and disconnect during
  a wait. A live meter elsewhere must not prevent a scoped wait from ending.

## 3. Efficient AI verification

Add `ui_diff` over bounded observations of the same session and query scope.
Distinguish replacement from a value change, allow telemetry filters and
refuse expired, incomplete or incompatible baselines. Add optional annotated
images and scoped before/after checks. In headless mode, allow explicit
clock advances and viewport changes. Verify tooltip timing, double clicks
and layout at different scales. Keep native resize and virtual time outside
the initial contract.

## 4. Application extensions and release decision

Evaluate registration of application-owned tools without exposing SDK types.
Use Studio as a separate consumer trial. Project files, audio, playback,
document revisions and restrictions on application effects remain application
responsibilities. No library build or test depends on a consumer checkout.

Follow the [verification guide](../docs/verification.md) and
[release procedure](../docs/releasing.md) for implementation changes. Cover
the feature matrix, public API listings, MSRV, packaging, release behavior
and independent review. Record native evidence separately from headless
results. Decide publication only after the consumer trial and review.
