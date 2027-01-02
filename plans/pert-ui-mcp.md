# An optional MCP adapter for pert-ui applications

Status: Active

Steps [0](#results-of-step-0), [1A](#results-of-step-1a),
[1B](#results-of-step-1b), [2](#results-of-step-2) and
[3](#results-of-step-3) are done on 2026-12-29, except for what step 2 lists as
left. Step 4 is done too, apart from the release itself, which the package has been
prepared for since 0.4.10.

An AI client should be able to start a test application, find a control by
name, drag it, read the resulting value and inspect the rendered pixels.
The first end-to-end test uses a gallery slider over a real Model Context
Protocol (MCP) stdio connection. A successful response must let the client
distinguish input delivery, an observed state change and a rendered frame.

## 0. Decide ownership and check the public API

The maintainer decided on 2026-12-28 that MCP may live in an optional adapter
package. [Project instructions](../AGENTS.md), [runtime instructions](../crates/runtime/AGENTS.md),
the [diagnostics guide](../crates/ui/src/guide/diagnostics.md) and the
[package boundaries](../docs/architecture.md) say so.

- Add an initially unpublished workspace member at `crates/mcp`, outside
  `default-members`. It depends on the public `pert-ui` facade with default
  features disabled. Enable `cpu` for the headless host and `serde` where
  inspection serialization is needed. The application opts into the adapter
  through its own optional dependency and feature.
- Keep the facade, runtime and core independent of the protocol. Evaluate
  `rmcp`, `schemars` and Tokio behind the adapter boundary. Centralize
  dependencies in the workspace and check the pinned toolchain and lints.
  Keep SDK types out of public signatures.
- Ship stdio as the only transport (maintainer decision, 2026-12-28).
  Applications must be able to serve the same tools over HTTP or another
  transport with their own implementation. See
  [Application-owned transports](#application-owned-transports).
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

### Application-owned transports

The adapter has two layers. The tool layer is public and knows neither the MCP
SDK nor a transport. The stdio server is a thin layer above it, behind its own
feature, and uses only the public tool layer. An application with its own HTTP
server therefore needs neither that feature nor its SDK and Tokio dependencies.

The tool layer gives a transport what it needs. Names are decided in step 0.

- List the granted tools with name, description and JSON input schema.
- Open a session with its own grants, and close it when the client leaves.
  Closing revokes queued work and cancels held input, as for stdio.
- Call a tool by name with JSON arguments from any thread. The result is owned
  and carries structured data, text, PNG images or a typed error. A call has a
  deadline, can be cancelled and must not force an async server to block a
  worker thread.
- Allow several open sessions, since HTTP clients reconnect and overlap. Only
  one session at a time may hold input. Others get a typed refusal.

The application owns its listener, authentication, `Origin` checks, protocol
framing and mapping of connections to sessions. Document those duties. The
library opens no port.

### Results of step 0

[`tests/public_api.rs`](../crates/mcp/tests/public_api.rs) holds the checks,
written with the facade only. No runtime change was needed for 1A or 1B.

- **From an inspection id to a `WidgetId`.** `Runtime::find_inspected` (0.3.229)
  finds mounted components, also parts without a key path, and nothing for a
  replaced one or a drag preview. Until then the adapter walked down from the application's root,
  which stopped working when the application replaced that root.
- **Strict press.** `Runtime::press_target` gives the component a press would
  reach. Compare it and its ancestors with the target. A disabled control is
  still reported as reached, so read `Semantics::disabled` first.
- **Windows.** `Runtime::native_windows` and `NativeWindowId::id` match
  `ComponentInspection::window`. Selecting a window and cancelling held input
  need `HostIntegration` from `pert_ui::host`.
- **Commands.** A `Mailbox` handler can press, move, release, flush and read the
  result in one delivery. An atomic queued, started or cancelled state keeps an
  expired command from running.
- **Ending a session.** A revoked flag is enough also when the queue is full: the
  queued commands still wake the handler, which then cancels held input. A held
  drag ends without a commit.
- **Async callers.** A `Pending` capture can be waited for or polled, but does
  not tell when it is ready. The adapter needs one thread of its own that waits
  for captures and completes calls. This is acceptable for stdio. Make `Pending`
  notify only if that thread turns out to be a problem.
- **SDK.** `rmcp` 3.17.1 with `server` and `transport-io` builds on the pinned
  toolchain. It adds 25 packages to `Cargo.lock`, all with permissive licenses,
  and uses Tokio. Only the stdio feature needs them, except `serde_json`.

Not checked: that a request wakes an idle native window, popups and detached
windows, and other platforms.

Names of the public tool layer:

- `ToolHost`: the UI-thread end, attached to a runtime.
- `ToolClient`: the `Send` handle that opens sessions.
- `ToolGrants`: what a session may do. Reading is the only default.
- `ToolSession`: lists its `ToolDescription`s, starts calls and ends when dropped.
- `ToolCall`: one call, to wait for, poll, be notified about or cancel.
- `ToolOutput` and `ToolError`: the owned result.
- `serve_stdio`, behind the `stdio` feature.

Arguments, schemas and structured results are `serde_json::Value`, the one
third-party type in the public signatures.

## 1A. Read-only gallery session

Start on Linux with a single local stdio client. The application chooses when
to claim stdio, which capabilities to grant and when to attach to a mounted
runtime. Reserve stdout for protocol messages and send diagnostics to stderr.
A server starts only after attachment, so no client meets an application that
is not attached; messages that arrive earlier wait in the pipe. A bounded call
timeout covers an interface that is not drawn yet.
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
| `ui_info` | Report host mode, windows, tools, granted capabilities and versions. The protocol version is part of MCP's own `initialize`. Clock mode follows with virtual time in step 3. |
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
Run an early native smoke test before fixing the attachment API. Run the same
tool calls through a small test transport that uses only the public tool layer,
built without the stdio feature. Cover an overlapping session and a disconnect
during a call.

### Results of step 1A

`crates/mcp` has the tool layer, `run_headless` and, behind `stdio`,
`serve_stdio`. The gallery's `mcp` feature adds `pert-ui-gallery --mcp` and the
binary `pert-ui-gallery-mcp`, which needs no `native` feature.
[`tests/tool_layer.rs`](../crates/mcp/tests/tool_layer.rs) calls the tools from
a transport of its own, also without the `stdio` feature, and
[the gallery's test](../apps/gallery/tests/mcp.rs) starts the gallery as a
client would. Both pass in debug and release on Linux.

- **Calls.** Each call has a thread that waits for the interface, at most eight at
  once. That replaces the single waiting thread that step 0 expected. `Pending`
  needs no change.
- **Closed surfaces.** The owner of a closed dialog, popover or tooltip stays
  mounted and visible where its anchor is. `ui_inspect` calls it `closed` and
  lists it only when asked for hidden components.
- **Closing.** When the client leaves, the application is asked to close its main
  window and may refuse. `ToolClient::request_close` does the same for other
  transports.
- **Size.** A page of `ui_inspect` ends at about 24 kB of JSON, an image at 10
  million pixels or 8 MiB.
- **Native.** On Linux with Wayland, with GPU and CPU presentation, a request
  woke an idle window and was answered in about 1 ms, a capture of the window
  took around 0.1 s, and the idle application used no measurable processor time
  over three seconds. Closing standard input ended it.

Not done here: other platforms, a hidden or minimized window, and closing the
window by hand while a client is connected.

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

### Results of step 1B

`ui_input` takes up to 20 steps: click, hover, drag, scroll, key, text and
reveal. `ToolGrants::input` grants it. [`tests/input.rs`](../crates/mcp/tests/input.rs)
covers the exit check, and the gallery's test drags a slider over stdio.

- **One step, one turn.** A step runs whole in one mailbox callback and holds no
  key or button afterwards, also after an error. So nothing can be left held when
  a call expires, is cancelled or loses its client.
- **One call at a time.** Input from several sessions does not mix; the others
  get `input_in_use`. A cancelled call keeps its turn until the interface has
  dropped its step, at most until its deadline.
- **Target.** The middle of what is in view is used without `at`. A press is
  refused when a control inside the target would take it, unless `at` or a row
  chooses that place. Hovering, scrolling and dropping pass through such controls.
- **Clicks.** Two calls never add up to a double click: a press that a
  `ClickCounter` could join to the previous one waits. `count` makes a double or
  triple click. A component with a longer interval of its own can still join them.
- **Errors.** Refusals stay with the tool. A runtime error goes to the tool and to
  the host, as with a person's input.

There is no revision precondition: no application supplies one yet. Pinch,
input methods and gestures that stay held between calls are left out.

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

### Results of step 2

`ui_wait` and `ui_hit_test` read the interface and need no grant.
[`tests/waiting.rs`](../crates/mcp/tests/waiting.rs) and
[`tests/holding.rs`](../crates/mcp/tests/holding.rs) cover the cases above.

- **Waiting.** The call's own thread looks at the interface every 16 to 100 ms.
  `until` is `present`, optionally with a value or enabled, `absent` or
  `settled`. Time running out is an answer with `met: false`. A wait can take 50
  seconds, whatever the call timeout. Something that shows for less than the
  pause between two looks can be missed.
- **Hit tests.** They use a mailbox of their own, press nothing and select the
  previous window again.
- **Holding.** The UI thread owns what is held, for one session and one window. A
  thread that starts with the first hold reminds it when the time is up or a
  session has closed. Letting go cancels the input first and then releases the
  button outside the window.
- **Conflicts.** Before each step the held keys, the modifiers and the component
  that has the pointer must be as the last step left them. Otherwise the rest is
  let go of and the step is refused as `interrupted`. Mouse movement cannot be
  told apart, since the runtime does not report it.
- **Leaving.** The SDK keeps a connection for five seconds while an answer is
  due. The server now ends one second after the client has closed its end.

Left: a detached and a hidden window on a native desktop. Both are tested
without one.

## 3. Efficient AI verification

Add `ui_diff` over bounded observations of the same session and query scope.
Distinguish replacement from a value change, allow telemetry filters and
refuse expired, incomplete or incompatible baselines. Add optional annotated
images and scoped before/after checks. In headless mode, allow explicit
clock advances and viewport changes. Verify tooltip timing, double clicks
and layout at different scales. Keep native resize and virtual time outside
the initial contract.

### Results of step 3

- **Differences.** `ui_diff` takes the number of a kept `ui_inspect` or `ui_diff`
  answer and looks again with its filters, so a baseline of another scope cannot
  be given. A session keeps the eight that were made or used last. Another component in the same
  place is `replaced` only if both were alone there. One that is still mounted
  but no longer matches is told from one that is gone. `ignore` and `ignore_ids`
  leave out live values. Texts and lists that are reported in part are compared
  whole. Too many matches are refused.
- **Checks.** `ui_check` takes `within` and `since`. Findings are the same when
  their code and components are, since messages also tell sizes. Since 0.4.1 it
  also tells what does not fit (`cut_off`, `text_overflows`, `shortened_text`).
  That is read from the inspection, and so works in a release build.
- **Marks.** `ui_capture` frames the controls that a press would reach, at most
  100, and labels them with their ids. Capture and inspection are two requests,
  so it inspects before and after and tries three times to get the same answer.
  Otherwise the answer says that marks can be off.
- **Time and size.** `ui_clock` and `ui_resize` are for `run_headless` only and
  need the input grant. Advancing flushes at each deadline on the way. A click
  that the paused clock would join to the previous one is refused as `too_soon`.
  The clock runs again when the session that stopped it closes. Other threads
  do not follow the clock.

[`tests/comparing.rs`](../crates/mcp/tests/comparing.rs),
[`tests/marking.rs`](../crates/mcp/tests/marking.rs) and
[`tests/timing.rs`](../crates/mcp/tests/timing.rs) cover this, with tooltip timing,
double clicks and layout at two scales.

### Review of steps 0 to 3

Codex and Agy each reviewed the whole branch in four parts. Every finding was
checked against the code. Codex then reviewed the repairs, and found races and
edge cases in them, which were fixed too. The largest repairs:

- **A press has a number.** `HostIntegration::button_presses` tells a tool's press
  from a person's press of the same button on the same control.
- **A hold concerns its owner.** One that is lost no longer refuses other
  sessions, and any failing gesture lets go of its button.
- **One look per answer.** Differences, checks and marks each read all they need
  from one moment on the UI thread. Lists have a size limit in bytes.
- **A target is checked again on the way.** The second click of a double click, a
  drop, and keys after a focus change go only where they were meant to.
- **An answer counts once.** A call that is cancelled or late starts nothing, and
  leaves neither a hold nor a kept observation behind.
- **Endings.** Sessions close with the runtime. A clock stopped by several
  sessions runs when the last of them has closed. `run_headless` returns also
  when a flush fails on the way out.

Decided, and not to be changed without a new reason:

- An unlabeled `Plot` has no name, like a text field without one.
- An id follows its component into another window.
- A person who takes over presses again for what they wanted, since what they
  pressed first has been cancelled along with the hold.
- A person who presses a key that only a tool holds cannot be told from the
  tool.
- Tool schemas have no `anyOf`, `oneOf` or `allOf` at the top, which some AI
  services refuse. They have `minProperties`, and the tool checks the rest.
- A drop also counts when a component around the target takes it, which may be
  how that component makes room.
- One component can take more than a page of an answer, up to its own limits, so
  that every point of a plot can be read.
- What a wait finds in its last look counts, also when that look comes late.
- An interface that has more to do after sixteen rounds of its own work gets its
  keys all the same.
- A step's allowed combinations of fields are checked by the tool and not told in
  the schema.
- Encoding an image comes on top of the call timeout. The thread that reads
  standard input lives until the process ends or its client leaves.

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

### Application-owned tools in the gallery

The maintainer chose on 2026-12-29 to try them in the gallery before Studio.
`ToolHost::add_tool` takes an `ApplicationTool`, and the gallery offers
`gallery_pages` and `gallery_open_page`. Decisions:

- The function gets the runtime on the UI thread, like a mailbox handler, and
  JSON in and out. No SDK type is involved, so a transport of the application's
  own gets the tools through `ToolSession` like the others.
- A tool counts as changing something, and then needs the input grant, since both
  can do what a user can. One that the application marks as read-only is for every
  session.
- A session keeps the tools it opened with. The adapter sends no notice that the
  list has changed.
- The adapter checks the names of arguments against `required`, `properties` and
  `additionalProperties`, and leaves types and values to the function. A full
  validator would be another dependency.
- Clients are not told whether such a tool stays within the application, since the
  adapter does not know.
- Names that start with `ui_` are reserved, so that new tools of the adapter do
  not collide with those of applications.

Codex and Agy reviewed it. Repaired: a refused tool was dropped in the lock of
the sessions, where its destructor could wait for itself, a request that broke off
was reported as if it had not begun, and eight calls that had given up filled the
queue. It has room for four times as many now. An interface that stands still
for longer than that answers `busy` until its next flush.

### The Studio trial

Studio offered the tools here and its own over a transport of its own on
2026-12-29, and reported what got in the way. Repaired from the report, each with
a review by Codex and Agy:

- Components could not be revealed after the application had replaced its tree.
- Text could not be typed into concealed fields and inline numbers.
- Some help texts did not have the role of a tooltip.
- Tabs and rows that a component draws itself could not be found by name.
- Answers were long, most of all because of key paths, which are told on request
  now.
- A slider could not be set to an exact number. `set_value` does.
- An application whose clock stood still answered `expired` to a second click.
- Smaller gaps: text without an id, titles of windows, short numbers, and what a
  transport of one's own needs to know.

The questions that were left for the trial are settled:

- Long work: `ApplicationTool::with_work` runs it on the thread of the call, where
  it can see that the call was cancelled. It has no time limit and tells no
  progress; Studio did not need any.
- Codes: `ToolFailure` has one that the application chooses.
- Images in answers, tools that come and go in an open session, and a grant for
  each tool were not needed. They can be added without changing what is there.

Not tried: `serve_stdio`, `run_headless`, `ui_clock` and `ui_resize` in Studio,
several sessions at once, release builds, and Windows and macOS.

On 2027-01-02 the maintainer asked for the package to be prepared for publication
with 0.4.10. The upload waits for an instruction of its own.
