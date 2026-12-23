# Engine and architecture review

Status: Active (phase 1a and the first three flows reviewed at commit 93bd0950 and
checked by Codex and agy; fixes of T1-T3, I1-I3, I8, I9,
S1 and S4 are in 0.3.195, see the end).

Scope: package map, then the state, input and rendering flows from end to end.
Text, live data and the window/overlay flow remain, as do phase 2
(generalize and simplify) and phase 3 (visual and API consistency).
Fixes need the maintainer's priorities first.

Evidence: **probe** = reproduced headlessly; **read** = follows from the code;
**platform** = also depends on OS, winit or browser behavior nobody ran.
RT = `crates/pert-ui-runtime/src/runtime`, NAT = `crates/pert-ui/src`,
WEB = `crates/pert-ui-web/src`.

## Package map

Dependencies are acyclic and point toward core and scene, as
`docs/architecture.md` says. The API listings name no `winit`, `parley`,
`swash`, `skrifa`, `fontique` or `softbuffer` path; `wgpu` appears only in
`pert-ui-wgpu`. One stale path: `crates/pert-ui-runtime/AGENTS.md:22` names
`src/mailbox.rs`, now `src/live_data/mailbox.rs`.

## Bugs

- **T1** medium, probe. `RT/flush.rs:391` `settle_notification_presentation`:
  the loop's exit test omits `requested_text_commands` (and the other
  structural queues). A text command requested by `hover_changed` during
  layout, or by another text command's handler, stays queued when `flush`
  returns, and `paint` then fails with `DrawError::PendingUpdates`.
- **T2** medium, read. `NAT/platform.rs` `redraw` flushes once and paints. If a
  timer or notification in that flush queues a command
  (`EventContext::invoke_command`), or T1 leaves work, `paint` returns
  `PendingUpdates`, which `fail` treats as a component failure: input is
  cancelled, an error is reported, retry waits 100 ms or more, and a host
  whose error policy is Exit quits.
- **T3** low, probe. `RT/native_windows.rs:1462` `application_deadline`: with
  every window hidden, a queued text command keeps the deadline at "now" for
  ever, because `service_application` does not drain it. A custom host that
  follows `flush_windows`' deadline spins. The native and web hosts do not.
- **T4** low, read. `RT/flush.rs:494` `resolve_child_labels`: when a later
  child's binding fails, labels already replaced for earlier children are lost
  from the rollback, against the comment at line 601.
- **I1** medium, probe. `RT/input.rs:465` `cancel_input` and `RT/focus.rs:319`
  `clear_focus` reset the runtime-wide modifier snapshot. Native modifiers
  arrive only on change, so a still-held Ctrl is unknown after any component
  error, after another window hides, or when an ApplicationDialog opens with
  two windows (`RT/surfaces.rs:991`).
- **I2** medium, read + platform. `NAT/platform.rs:746` drops events in error
  backoff. `fail` bumps the text session, `sync_ime` toggles IME off and on,
  and `Ime::Enabled` can arrive inside the backoff and be dropped, after which
  preedit and commit are ignored. Pointer moves and modifier changes are lost too.
- **I3** low, read. `NAT/platform.rs:779`: `Focused(true)` is lost when the
  flush before it fails, so the next loss is ignored too.
- **I4** medium (high within the web host), probe + platform. `WEB/events.rs:422`: browsers report
  chorded button changes as `pointermove`; the host never diffs `buttons()`,
  so a button and its capture can stay held.
- **I5** medium (high on macOS browsers), probe + platform. `WEB/events.rs:600`: no
  `keyup` arrives for a key released while Cmd is held, so a repeated shortcut
  runs once and the next plain key is swallowed.
- **I6** medium, read. `WEB/events.rs:378`: blur clears widget focus and nothing
  restores it, unlike `NAT/platform.rs:1143`.
- **I7** low, read. `WEB/keyboard.rs:239`: `base` for shifted digits and
  punctuation is the shifted character, so Ctrl+Shift+1 does not match.
- **I8** low, read. `RT/drag.rs:421` does not clear `dismissed_buttons` on a
  release during a drag; that button's next release is swallowed. `cancel_input`
  also keeps the marker, so a release dropped in native backoff does the same.
- **I9** medium, runtime probe (Codex). `NAT/platform.rs:1150` restores focus with
  `Runtime::focus`, which accepts a component disabled meanwhile. `can_focus`
  documents that a host asks it first.
- **I10** medium, read + platform (Codex). `WEB/events.rs:674`: pasting an item
  without text keeps the previous text and still sends the paste chord, so stale
  text is inserted.
- **I11** low, read (Codex). `WEB/frame.rs:158` samples the time before
  `on_frame`; if the hook flushes at a later time, the next flush fails with
  `TimeReversed`. Native takes the later of the two times.
- **I12** medium, read + platform (agy). `WEB/ime.rs:146` `fallback_input` cannot
  tell "the runtime refused this text" from "no keydown delivered it", so a
  printable key taken by a capture shortcut is still typed into the editor.
- **I13** low, read (agy). `WEB/events.rs:344`: hiding the tab does not reset the IME
  state or `pointer_captured`, as blur does.
- **R1** medium, probe. `RT/compose.rs:277`: a shaped clip layer is bounded by
  the component's own clip. When the clip shape reaches outside the component,
  an outer shadow is still cut to the component's box; the same clip as a plain
  rectangle does not cut it (`docs/contracts/composition.md`).
- **R2** low, probe. `RT/compose.rs:879` `vector_bounds` allows one frame pixel
  of antialiasing for fills; above the raster cap a texel covers more, so a
  layer cuts the soft edge.
- **R3** low, CPU probe, GPU read. `crates/pert-ui-wgpu/src/shaders/layer_composite.wgsl:59`
  drops texels whose stored alpha is 0 although RGB is not; the CPU keeps them.
- **R4** low, read. `WEB/frame.rs` retries a failing paint every animation
  frame, with a console line each time and no backoff.
- **R5** low, read. `WEB/dom.rs:9` caps canvas area, not each side, against
  the device's texture limit. The renderer refuses the size, but the canvas and
  the runtime viewport still take it.
- **R6** low, read (agy). GPU skips shape, shadow and stroke validation inside
  invisible layers; the CPU validates it. Only hand-built display lists show it.

## Improvements and simplifications

- **S1** Shared checks for the queues all pending-work lists have in common. `RT/flush.rs:89` and `:402`,
  `RT/compose.rs:54` and `:694`, and `RT/native_windows.rs:1462` list it by hand
  and differ; T1 and T3 follow from that. `notifications_pending` duplicates
  `Shared::notifications_due`. One merged predicate would be wrong: deadlines,
  damage and settlement ask different questions.
- **S2** One layer validator and walker in `pert-ui-scene`; packing and budgets stay
  per renderer. Span rounding, balance, depth and
  skip rules exist in both `crates/pert-ui-wgpu/src/layers.rs` and
  `crates/pert-ui-cpu/src/prepare.rs`/`renderer.rs`.
- **S3** One helper per cancelled recipient, not one sequence: the sites differ by
  contract. "Clear focus, lose context, mark cancelled, call
  `cancel_input`" is written out in about eight places with small differences.
- **S4** One owner of "does this error cancel input". The runtime attributes
  errors to the current input (`RT/notify.rs:305`); the native host then
  cancels for every component error (`NAT/platform/schedule.rs:21`).
- **S5** Shared stages for the two key routers, `RT/input.rs:92` and
  `RT/commands.rs:1412`; tests mostly use the one hosts do not.
- **S6** Shared host helpers for IME target tracking and focus restoration,
  native and web.
- **S7** `RT/compose.rs` `paint_scene` is about 650 lines and repeats the clip
  combination five times and vector placement twice.
- **S8** `raster_scale` and its cap exist in both runtime and `Viewport`.
- **S9** CPU: a two-pass `render_frame` joined by parallel iterators, and mask
  gradients prepared again per 64-row band.
- **S10** wgpu: six mask pipeline variants held as optional fields.
- **S11** Anchored-surface placement is inline in `RT/tree.rs`
  `arrange_with_shadow_clip`; only help uses a function in `surfaces.rs`.
- **S12** Merged rustdoc in
  `crates/pert-ui-scene/src/shapes/prepare.rs:229` and `shapes/shadow.rs`.

## Independent verification

Codex (`gpt-6.2-astra`) and agy each read the code for every entry with the
instruction to refute it first; neither ran code. Both confirmed T1-T4, I1-I8,
R2-R4. Codex called R5 partial and agy R1; both entries are narrowed above.
Both narrowed S1-S3 and S6.

Settled against the code afterwards:

- Dropped: the "dead" release branch at `RT/surfaces.rs:617`. agy agreed it was
  dead, but `prepare_input` can flush a mailbox handler that sends input, as
  Codex showed, so it stays.
- Refuted by probe: agy's claim that focus requested from `hover_changed` is
  stranded. The request invalidates its target, so the loop runs again.
- By design: agy's claim about the pre-flush in `command_key_input`; its rustdoc
  states that such failures cancel input.

## Suggested order

1. T1, T2, T3 with S1.
2. Native focus and recovery: I1, I2, I3, I8, I9 with S4.
3. Web host: I4, I5, I6, I10, I12, then I7, I11, I13, R4, R5.
4. Rendering: R1, R2, R3, R6; T4.
5. Simplifications: S8, S7 and S11 first, then S2; the others when touched.

## Fixed in 0.3.195

- T1, T2, T3 and S1: shared checks `Shared::component_requests_pending`,
  `WindowShared::presentation_pending` and `WindowData::unsettled`; the native
  redraw flushes until the scene can be painted.
- Found on the way: a queued command kept the application due while every window
  was hidden if the host called only `flush_windows`.
- I1, I2, I3, I8, I9: the native host keeps the reported modifiers and the
  lasting state of withheld events, and asks `can_focus`.
- S4: decided, not changed. The host drops input while it backs off, so it must
  cancel for every failure; the reason is now in the custom hosts contract.
- Open, low: work queued by the work of the same turn. A command's own flush
  runs a task the previous task queued and takes its error, in shown and hidden
  windows alike; and a task that hides another window during that flush clears
  the shared modifiers before the key is delivered.
- Open, low: winit on macOS reports a modifier key before the new modifiers, so
  the press handler of Shift itself reads Shift as up.

## Fixed in 0.3.196

- **I14** medium, reproduced (Codex, in the review of the fixes above). The hosts
  compared the recipient before `text_input` and `text_preedit` flushed again, so
  a deferred task that moved focus there gave one field the other's composed
  text. `HostIntegration::text_input_to` and `text_preedit_to` compare it after
  that flush; both hosts use them.
- The web host binds a composition to the editor it started in and ignores the
  repeated `input` event after its end. A change of editor ends the browser's
  composition through a focus change. Run in Chrome since 0.3.197.
- Open, low: if the native host reconciles while the focused caret is clipped,
  the preedit stays in the field until its next change. In the same state an
  event noted without delivery can mark a composition that has ended, until the
  host reconciles.
- Open question: text from an ordinary key press has the same gap between
  `command_key_input` and `text_input`, and still goes to whatever has focus when
  it is delivered.

## Fixed in 0.3.197

`scripts/gate.sh web-browser` drives the web host in headless Chrome and Firefox
with the browsers' own input. In Chrome it failed for each entry below except
where noted, and passes now.

- I4, I5, I6, I7, I10, I11, I12, R4, R5. I12 was reproduced as a shortcut that
  focuses a field and then types its own key there.
- I13, with focus restoration when the page is shown again.
- The web host now flushes until the scene can be painted, as the native one
  does (left open in 0.3.195). Read only, no check covers it.
- Open, low: the base of a shifted key is known only on the digit row of layouts
  that type digits without Shift, and where a key types what a US layout does,
  because browsers do not report it.
- Open, low (Codex): when the page cancels a key's default after the host saw it,
  the same character entered by other means before the key's release is dropped.
- By choice: a press into the canvas from another control of the page does not
  give the earlier widget its focus back; on macOS every held key ends with
  Command, since the browser does not tell which still are held.
- Not run: IME and focus loss in Firefox, whose headless page never has focus;
  Safari, macOS, Windows, Android and an installed IME.

## Fixed in 0.3.198

Each has a test that failed before the fix.

- **R1**: a component's own shaped clip layer is bounded by the inherited clip;
  every command inside keeps its own clip.
- **R2**: fill bounds allow one coverage pixel, not one frame pixel, also in a
  frame denser along one axis (Codex).
- **R3**: the composite shader drops a texel only when all its channels are zero.
  The new parity fixture differed by 6 before, on Intel UHD Graphics 770,
  Vulkan.
- **R6**: the GPU prepares commands in invisible layers and drops the result.
- **T4**: labels replaced before the failing one are rolled back too.
- Found by Codex in the review: a stroke whose out-of-range gradient falls back
  to a transparent stop was refused by the GPU when the CPU skipped it, and a
  retained one stayed hidden when only the gradient changed. Fixed.
- By choice: a hidden stroke that changes each frame is encoded and dropped, and
  vector shadow bounds use the denser axis for both. Only hand-built lists and
  strongly stretched frames show it.
