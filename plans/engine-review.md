# Engine and architecture review

Status: Active. State, input and rendering were reviewed at commit 93bd0950; their
fixes are in 0.3.195 to 0.3.198, see the end. Text, live data and
windows/overlays were reviewed at f5e0ee9d; of those, W1-W8, W10 and W11 are
fixed in 0.3.199 and 0.3.200, X1-X6 in 0.3.201, and L1-L7, W9, W13, W14 and X7-X10 in 0.3.202.
Of the simplifications, S2, S3, S7, S8, S10-S12, S18 and S19 are done in 0.3.203; S5, S6 and S9
are left on purpose.

Scope: package map, then the six flows from end to end. Phase 2 (generalize and
simplify) has started; phase 3 (visual and API consistency) remains.
Fixes need the maintainer's priorities first.

Evidence: **probe** = reproduced headlessly; **read** = follows from the code;
**platform** = also depends on OS, winit or browser behavior nobody ran.
RT = `crates/pert-ui-runtime/src/runtime`, NAT = `crates/pert-ui/src`,
WEB = `crates/pert-ui-web/src`, TXT = `crates/pert-ui-runtime/src/text`,
LIVE = `crates/pert-ui-runtime/src/live_data`, SF = `crates/pert-ui-system-fonts/src`.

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

### Text

- **X1** high, probe. `crates/pert-ui-widgets/src/text/text_fields/editing.rs:360` and
  `crates/pert-ui-extras/src/document/control.rs:1098`: the caret after typing is
  snapped back to a grapheme start. A character that joins its neighbours moves
  it before the whole cluster, so the next one lands in the wrong place: in
  "रसा", typing क, virama, य after र gives "रयक्सा", not "रक्यसा". A ZWJ between
  emoji does the same. Snapping forward is wrong too. Keep the insertion byte
  privately until the next caret movement or outside edit, and let undo restore it.
- **X2** medium, probe. `TXT/shape.rs:344`, `:375`, `:416`: when a fallback search uses
  up its 32 candidates, the layout with the missing-glyph box is kept and
  nothing tries again, although the next attempt would find the font. With the
  fonts installed here, 4 of 24 tried characters stay boxes. Retry on a later,
  paced turn, with a bound for a provider that never advances.
- **X3** medium, probe with a mock provider, read for the rest. `SF/lib.rs:391`, `:418`: a
  fallback candidate whose file cannot be read fails every flush, and the
  native host exits after three retries. The provider contract documents the
  error, so skipping such a face is a change of policy; keep the error for roles
  and the catalog, and report the skipped face.
- **X4** low, read. `TXT/shape.rs:387`: a family refused at admission ends the search
  for that character in this operation, though a smaller one could fit.
- **X5** low, read. `crates/pert-ui-runtime/src/layout/context.rs:154` says 128
  preparations; the limit is 4096.
- **X6** medium, read (Codex). `SF/lib.rs:389`: the budget is checked between
  families, not faces, so one large family exceeds the documented
  `candidate_budget` on the UI thread. Fix before X2.

### Live data

- **L1** medium, runtime probe, WEB read. The web host installs no wake delivery, so
  `UiSender::send` from a promise or a JS timer returns `Ok` but waits for the
  next event, though its rustdoc says it wakes the host. The callback should
  only post a coalesced task that looks the session up; it must not enter it.
- **L2** medium, read. `WEB/frame.rs:163`, `:352`, `:399`, `:429` return while the page is
  hidden, so intervals, mailboxes and deferred tasks stop, against the contract
  of `start_interval`. Arm a timeout for the application's own deadline. A pending
  inspection request keeps `service_deadline` due and `service_application`
  does not answer it, so that pair alone would spin (agy).
- **L3** low, probe, documentation or decision. `LIVE/series.rs:357` discards the backlog
  also at the first activation: a worker that publishes once and ends before
  the view is mounted never shows its value. A test pins the discard, but only
  with a connected producer. Say so in the rustdoc and point to a mailbox.
- **L4** low, probe. `RT/flush.rs:543` and `:606`: an update that fails before
  `read_series` loses its subscription, so its source discards data on recovery.
  `flush` documents that dependencies are replaced after an error (agy), so keep
  the source active through the retry instead of changing that rule.
- **L5** low, probe. `crates/pert-ui-runtime/src/parameter_binding.rs:903`: a refused
  remote commit reports `commit_sequence: None`; the local path reports it, as
  documented.
- **L6** low, probe. `RT/application.rs:515`: an interval whose tick flushes at a later
  time is due again at once.
- **L7** low, read (agy). `RT/flush.rs:287` and `RT/application.rs:403` pass the time from before
  the tasks and intervals to the timers and sources after them. If a task
  flushes at a later time, received values get the old time. Fix with L6.

### Windows and overlays

- **W1** high, probe. `RT/surfaces.rs:826`, `RT/native_windows.rs:463`: detaching a view with
  an open popover leaves its surface record in the source window, which then
  focuses the opener in the other window. Text typed in the source window went
  into the detached view. Drop the moved records and require the same window.
- **W2** medium, probe. `RT/surfaces.rs:920`, `:949`: a dialog opened by the handler that
  closed one in another window fails with `ModalConflict` if its window flushes
  first and either dialog is application-modal.
- **W3** medium, probe. `RT/surfaces.rs:294`: an application dialog closed while its window
  is hidden blocks every window until that window is shown. Same cause as W2:
  the modal state of another window is read from a declaration only its own
  flush refreshes. Ask the mounted owner whether its session is open; an open
  dialog must keep blocking while hidden.
- **W4** medium, probe. `RT/tree.rs:961`: `reparent` uses the selected window's focus and
  scene state, not the view's, so a field moved under a hidden parent keeps
  focus. Requested moves go through a runtime-wide queue and are affected too.
- **W5** low, probe. `RT/surfaces.rs:896`: hiding and showing a window without a flush
  between leaves an open dialog without focus. The native host restores it.
- **W6** low, probe, decision. `RT/native_windows.rs:766`: redocking restores the focus from
  the detach, not from the detached window. No document promises either.
- **W7** low, read. `NAT/platform/windows.rs:232`: an expected refusal to redock on close
  goes to `on_error`; an explicit request reports it to `on_window_error`.
  The documentation describes the present behavior.
- **W8** medium, read. `NAT/platform/windows.rs:164`: a recoverable error in one window
  request cancels the accepted requests queued after it.
- **W9** low, read (Codex). `WEB/session.rs:112` discards `take_shutdown_errors`, so a page
  cannot see that cleanup failed.
- **W10** low, probe (agy). `RT/focus.rs:520`: a view detached after its focused child
  was hidden, with no flush between, stays in the source window's
  `focus_fallback`. That window's next flush then focuses the view and goes on
  in the other window. The native host flushes before it detaches.
- **W11** low, read (agy). `RT/surfaces.rs:755`: a popover dismissal waiting for retry
  stays in the source window after a detach and can close the popover when it
  is opened again in the new window.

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
- **S13** One rule for "is this modal still active", used by admission, input and
  command queries. Fixes W2 and W3.
- **S14** One helper that runs an operation in a node's window and restores the
  selection. Prevents W4. Public `focus` and redock leave their window selected
  on purpose.
- **S15** One list of what a window keeps about a subtree, for moves and removal.
  Prevents W1, W10 and W11. Callbacks and receipts differ and stay with the callers.
- **S16** `shape` returns complete, unfinished or refused instead of a `bool`; X2 and
  X4 need it.
- **S17** One rule for the caret after an edit, shared by `Editor` and `Document`; X1.
- **S18** The characters that need no ink are listed in `TXT/fallback.rs:25` and
  `SF/lib.rs:488`; let `FontDiscoveryRequest` give the ones to cover.
- **S19** Live data: the polled due time and the wake reset with its carry are each
  written in three places; the two `refused()` helpers are identical.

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

Text, live data and windows/overlays: Codex refuted no entry. It raised W1, W4
and W8, lowered L3, and narrowed X3, X4, L3, W6 and W7 as written above. It also
raised W3 to high; it stays medium, because showing the window ends the block.
X6 and W9 are its own and were confirmed in the code.

agy refuted no entry either and narrowed L4. It kept W1, W3 and L3 at medium and W8
at low. L7, W10 and W11 are its own: W10 was reproduced, the others confirmed in
the code. The two disagree on L3: draining a source that has already ended
breaks no test, but makes an exception to the discard rule. For W8, Codex would
keep the remaining requests for after recovery, agy would finish them at once.

## Suggested order

1. T1, T2, T3 with S1.
2. Native focus and recovery: I1, I2, I3, I8, I9 with S4.
3. Web host: I4, I5, I6, I10, I12, then I7, I11, I13, R4, R5.
4. Rendering: R1, R2, R3, R6; T4.
5. Windows: W1, W10, W11, W4 with S14 and S15; W2, W3 with S13; then W8, W5, W7.
6. Text: X1 with S17; X6, then X2, X4 with S16; X3 after a decision; X5.
7. Web host and live data: L1, L2, W9; then L4, L5, L6, L7.
8. Simplifications: S8, S7 and S11 first, then S2; the others when touched.

Decided by the maintainer: X3, skip an unreadable fallback face and report it; L3, keep
the discard and document it; W6, focus what was focused last in the detached
window.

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

## Fixed in 0.3.199

Each has a test that failed before the fix.

- **W1**, **W10**, **W11** with S15: once nothing can refuse the move,
  `forget_moved_subtree` drops what the source window keeps about the subtree.
  Focus restoration also requires the same window.
- **W2**, **W3** with S13: `surface_shown` asks the owners through `child_visible`, and
  `Dialog` and `QuickPick` answer `false` as soon as their session has ended. Within
  its own window a dialog blocks until that window observes the end, as before.
- **W4**: `reparent` runs in the window of the moved component. No shared helper
  (S14): the existing `restore_window` was enough.
- **W6**: a detached window remembers what was focused last in it, since closing it
  clears focus before it redocks.
- Codex reviewed five versions of these fixes and found 19 defects, most in the
  cross-window modal rules. All are fixed but one, which is W5: showing a window
  after `flush_windows` also leaves its dialog without focus. Untested: that a picker
  resolves no pending choice when asked whether it is shown, and the focus after a
  redock that failed once.
- Found on the way: an outer application dialog stopped blocking other windows once
  the one inside it closed, and a direct `flush` of a hidden window forgot its
  open dialog. A new dialog painted earlier than an open one was admitted beside it.
  All three are fixed.
- Open, low: a controller whose dialog ended while its window was hidden
  answers `DialogBusy` to `open` until that window is shown.
- Not run: a native desktop.

## Fixed in 0.3.200

- **W5**: a modal remembers what had focus in it, and the flush after its window is
  shown focuses that. A host that shows a window without keyboard focus calls
  the new `HostIntegration::forget_suspended_focus`, as the native and web hosts do.
  Tested headlessly.
- **W7**: `App::on_window_error` gets an expected refusal, the window stays open and an
  immediate close gives focus back. The host asks the new
  `HostIntegration::detached_close_refusal` first, which is tested.
- **W8**: the native host keeps unattempted requests until recovery continues. Read
  only: no test drives the native event loop with a failing close.
- Codex reviewed two versions and found 13 defects in W5 and W7; ten are fixed. The
  others are W12 and W13.
- **W12** low, read, left: a dialog that opens or ends in an inactive window moves
  focus within that window at once, also when the window was hidden meanwhile
  (`surfaces.rs`, admission and opener focus). The runtime does not know which window
  is active, so this holds for every focus change made there.
- **W13** low, read, fixed in 0.3.202: two rare ways past the close check. A cleanup callback that
  hides the redock destination fails the close through `App::on_error`, and a dialog
  that `App::on_close` opens before it returns `Close` is redocked as if closed, since
  its session starts at the next flush.

## Fixed in 0.3.201

- **X1**: `Editor` and `Document` keep the insertion byte beside the visible selection until
  the caret moves or the text changes from outside; undo and redo restore it.
- **S17** not done: sharing the rule between the two packages would need public API, so
  both have the same few lines.
- **X2**: a component whose text waits for a font search is marked in its font
  dependency mask. 50 ms later only those components are prepared again. Every
  character's search gets one budget a turn, and after 256 turns the character
  counts as absent. More than 4096 missing characters at once are not all searched
  for, so the turns always end. A turn leaves gestures alone, hidden components do
  not wait, and a run ends a second after nobody waits.
- **X4**: the search goes on past a family that cannot be admitted, and ends when no
  more families can be.
- **S16**: a search ends as found, absent or unfinished; only the last is retried.
- **X6**: the budget is checked before each face, and the position within a family is
  kept between queries. Admitting a matching family still reads all its faces.
- **X3**: a fallback face that cannot be read is skipped and listed by
  `FontManager::unreadable_fallback_fonts`; debug builds also print it. A default font
  or the catalog still fails.
- **X5**: the number is corrected. **S18** is left.
- Codex reviewed three versions. In the first it found nine defects, all fixed: retries were
  counted for all searches together, which could wake an idle application for
  ever, and a completion or a concealed field used another place than typing. It
  also found five older defects. Two are fixed: a refused reveal of a concealed
  field no longer leaves offsets in the wrong text, which could panic, and the
  system search keeps its position in one candidate list.
- **X7** medium, read, fixed in 0.3.202: `TXT/shape.rs` tries one admitted family per shaping pass for
  a character the primary font draws blank, so with 15 unsuitable ones the box
  stays. No later turn goes on, since the position is not kept.
- **X8** medium, read, fixed in 0.3.202: `DocumentLayout::place` after `replace_selection` and before the
  next arrangement reads the old rows, so its offset can lie outside the text.
- **X10** low, read, fixed in 0.3.202: when the primary font claims a character but shapes it to a
  missing glyph, a fallback family admitted earlier for another character is not
  tried first for it, and the character is remembered as absent.
- **X9** low, read, fixed in 0.3.202: `Document` keeps the width of its line-number margin when a digit was
  measured before its fallback font was found.

## Fixed in 0.3.202

- **L1**: the web host installs a wake delivery. It posts one task for any number of wakes,
  which finds the session by a number and only schedules its next step.
- **L2**: a hidden page arms a timer for the application's deadline and flushes the hidden
  window, which runs its tasks, intervals, mailboxes and commands and answers
  inspection. Nothing is drawn and `on_frame` does not run. Tested in Chrome and Firefox
  with a simulated hidden page, not with a real background tab.
- **W9**: `WebSession::shutdown` returns the cleanup errors; a dropped session logs them.
- **L3**: the behavior stays. `SeriesSource` and the data contract say that the first
  subscriber discards what came before it, and point to a mailbox.
- Codex reviewed three versions. Its findings are fixed, among them an older one: a session
  dropped inside its own frame or handler was never ended. `HostIntegration::is_closed`
  tells the host that the application shut its runtime down.
- The older findings that were left, on the maintainer's request:
  - **L4**: a failed update subscribes again to the series the last one read.
  - **L5**: the sequence is noted before the attempt, local or remote.
  - **L6**, **L7**: intervals, timers and sources take the runtime's time after a task or
    tick that flushed.
  - **X7**, **X10**: before a search, every admitted family that maps the character is tried,
    for blank and missing glyphs alike, and no other. Eight are tried before
    the search, which leaves passes for what it finds. Left: a ninth admitted family is
    not tried, and a font that has only a partly composed form, such as the ring letter
    of a letter with ring and acute, is passed over. X10 has no test, which would need a
    font whose shaping drops a mapped glyph.
  - **X8**: an edit clears the rows of `DocumentLayout`. `Document` did not have the fault.
  - **X9**: the width of a text with every pair of digits belongs to the margin's cache
    key. A late font that differs only in how far a digit's ink passes its advance is
    not noticed, nor one whose kerning changes cancel each other. No test finds a digit's
    font late.
  - **W13**: a destination that the cleanup hides gives `PresentationStatus::Failed`. No test drives the
    native close. A dialog that `App::on_close` opens while it returns `Close` is left:
    the application asked for both, and the dialog opens in the main window.
  - **W14**: a refused animation frame is logged and requested again after a second, and a
    refused timer is only logged. Tested in both browsers for the frame.
- **W12** stays as it is: every window has a focus of its own, and a dialog takes the one
  of its window, active or not.

## Simplified in 0.3.203

No drawing changed: the CPU screenshots of every gallery page at three scales are
identical to 0.3.202, except the page that shows timings.

- **S8**: the runtime uses `Viewport::raster_scale`.
- **S7**: `paint_scene` is a loop that records a component and places its drawing.
  `RT/compose/placement.rs` has one rule each for a command's clip, a vector's position,
  a shaped clip's visible box and the commands outside a layer.
- **S11**: `RT/surfaces.rs` places every kind of surface with functions that have tests of
  their own; `arrange_surface` in `RT/tree.rs` chooses among them.
- **S2**: `PreparedLayer::of_scene` checks the nesting and derives what each layer shows.
  Packing, scratch bands and budgets stay in the renderers. Of several faults in one
  scene, the CPU renderer now reports a layer's first.
- **S3**: `Entry::cancel_input` and `cancel_input_once` end a component's input at nine sites;
  hiding and removal keep their own order. `WindowShared::forget_focus` clears the focus copies.
- **S10**: a mask batch carries its blend and paint as one `MaskVariant`, which finds the pipeline.
- **S12**: the merged comments are separated or removed.
- **S18**: `FontDiscoveryRequest::required_chars` replaces the list in `pert-ui-system-fonts`.
- **S19**: one function paces a polled source and one `refused` serves both controls. The wake and
  its carry are not repeated: one place keeps the wake for a later flush, the other takes it.
- **S5** not done: the two key routers have different, documented contracts, and what they
  could share is already in functions.
- **S6** not done: only the check of a preedit and a commit repeats, about ten lines, and
  sharing it between the packages would need public API.
- **S9** not done: the first pass refuses a scene before the vector cache changes, as
  `CpuRenderer::render` promises. Preparing mask gradients per band costs time, not clarity.

## Look and API consistency (phase 3)

A read-only pass over 0.3.203: the public API listings, the documented policies, gallery
pages in the built-in themes, and a temporary view of the common controls at rest, focused,
read-only, disabled and stretched, in dark and light. `WG` is `crates/pert-ui-widgets/src`.

What is consistent: control heights, the rounded focus ring, disabled text, permission
builders, `on_change`, binding constructors and the panel frame of popups.

### Misleading or visibly wrong

- **V1**: a read-only `MultiSelect` has the fill of an editable one, while a read-only
  `Select` takes the outlined frame (`WG/controls/multi_select.rs`, `paint` of the anchor).
  Its popup still opens, by contract, but only the missing remove marks show the state.
- **V2**: a read-only `SegmentedControl` or `InlineChoice` is drawn as an editable one
  (`WG/controls/choice_controls.rs`, `paint_segments`). Every other choice control drops
  its accent.
- **V3**: the remove mark of a `Chip`, also inside `MultiSelect`, sits about two logical
  pixels below the center. It is laid out as inline text; the clear mark of `SearchField`
  is painted as an icon and is centered.
- **V4**: a unit touches the minus button in `InlineInteger` and `InlineDecimal`.
  `stepper_width` in `WG/text/text_fields/inline.rs` promises a gap before the buttons but
  counts only the one between them.

### Different without a stated reason

- **V5**: the chevron of a stretched `Select` follows its text; `MultiSelect`, and `Select`
  itself when narrow, keep it at the trailing edge.
- **V6**: the active row of `QuickPick` and `CommandPalette` uses `Selection`; menus, `Select`,
  `MultiSelect` and `Document` completions use `Primary`, which the `Selection` rustdoc
  names as the mark of the row a choice popup would act on.
- **V7**: `QuickPick` pads its panel with `ItemGap`; the other popups have a wider margin.
- **V8**: `ColorSwatch` has square corners and a square focus ring beside rounded controls.
  `Collapsible` is square too, with a stated reason.
- **V9**: the first editor of a `PropertyGrid` touches the rule under a `Collapsible` header.
  Whether the gap belongs to the section or the application is not documented.
- **V10**: gallery only: the rows of the second list on Collections are not centered or
  padded like the table beside it.

### API

- **P1**: `LevelMeter::color` and `Trace::color` take a `ColorRole`. Elsewhere `color` takes a
  `Color` and `color_role` a role (`Label`). Breaking: rename to `color_role`.
- **P2**: `RangeSlider` stands apart from `Slider`: no `editable` or `read_only`, a name that is
  a fixed `String` instead of a `TextSource`, and a `Signal` instead of `impl Into<Signal>`.
- **P3**: `HistoryButtons` has `enabled` without the `disabled` shorthand.

Not checked: pressed and hovered states, an open `Menu`, density and metric changes, native
windows, and the new states in the four themes other than dark and light.

## Made consistent in 0.3.204

Every point above except V6 is done; the changelog lists what an application notices.

- **V6** was a mistake in the review: `docs/contracts/theme-and-workspace.md` and the
  `SelectionFocused` rustdoc choose that fill for a quick pick, where match highlights must
  stay readable. Nothing changed.
- **V2** also gives a disabled `SegmentedControl` or `InlineChoice` the outlined frame, so
  that a disabled group does not look more active than a read-only one.
- **V9** adds `ItemGap` inside `Collapsible` and `Accordion`, not in `PropertyGrid`.
- **P2**: read-only takes no pointer input, as `Slider`'s does.
- Codex reviewed the round. Its findings in the code and texts are fixed: a `RangeSlider`
  drag surviving a fixed denial, its name lost on a new blank binding, the frame of a group
  whose choices are all disabled, and the doubled edge coverage of a translucent swatch.
  A second pass found that a refused name postponed the end of a denied drag, also fixed.
  The `api/` listings are regenerated before the merge.
