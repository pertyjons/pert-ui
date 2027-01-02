# Follow-up index

Status: Active (living index of optional and deferred follow-up items).

Optional and deferred work that the completed plans leave open. Each item
is taken up only when an application needs it. That need must be shown by
a probe or a real consumer. Each item then gets a plan of its own with a
design checkpoint. This index records where an item came from and what
is already decided. It is not a design: decisions that hold stay in
[contracts](../docs/contracts.md), [architecture](../docs/architecture.md)
or the plan that made them. Verified deviations from AGENTS.md or the
design notes belong in [TODO.md](../TODO.md), not here.

For active work see [application authors](app-author-improvements.md).
The [gallery presentation review](archive/gallery-presentation.md#progress) is complete. Historical
plans retired on 2026-11-05 are available at `f5fde76`. For the plans
retired on 2026-12-15 use `git show 321c58c:plans/<filename>`.
The [rendering study](rendering/phase0-report.md) and
[usability kit](usability/README.md) remain available for reference.

Remove an item when a plan takes it up, and link that plan from the item
until then if one is being written.

## Application structure

- **General signal observer outside components.** From the
  [app-author plan](app-author-improvements.md). Declined by the
  mixer-probe plan (`plans/archive/mixer-probe-improvements.md`) slice 3 checkpoint and in
  [user-write callbacks](../docs/contracts/composition.md#user-write-callbacks):
  user writes report through the controls' callbacks, application writes
  are known to the code that makes them. It would need ownership,
  event-phase delivery, batching, reentrancy, failure and feedback budgets
  defined first, since writes are forbidden during update, layout, paint,
  inspection and delivery. Reopen only for a need those callbacks cannot
  serve.
- **Writable model projection.** From the
  diagram-probe plan (`plans/archive/diagram-probe-improvements.md`): a field of an
  application model as a control binding. It must define validation, write
  revisions, transaction failure and external-write conflicts, and route
  writes through the application rather than treating a document mutation as
  an undo step or an authoritative acceptance. Round 2 of the usability
  study: both task 1 runs bound each control to its own field signal and
  derived the edited record with chained `combine` calls, which the tuple
  form of `ReadSignal::combine` (0.3.85) replaces; neither needed to write
  through a projection. The follow-up stays for a control bound to a field
  of one model signal, with its validation, revision and conflict rules.
- **Default insets.** From the app-author plan slice 4: list rows and a
  bottom status region touch the window edge. It is a visual default
  decision, separate from flex layout.
- **Retained-controller replacement, a universal rejection callback and a
  shared reveal controller.** Declined by the maintainer during the
  component API review and recorded in the former `NOW.md` handoff
  (removed 2026-11-04). The maintainer chose to keep the current
  ownership: a retained controller stays with its mounted component across
  same-key redescription (see
  [controller ownership](../docs/contracts/composition.md#controller-ownership)),
  refusals are reported per control family, and a reveal controller serves
  one mounted view. Reopen only for an application need that the current
  ownership cannot serve.

## Layout and rendering

- The layout audit left baseline alignment across a row, keyboard-only
  focus indication, shared popup placement and further control state
  migrations for separate decisions. The original rationale is in
  `git show 321c58c:plans/layout-consistency.md` under “Explicitly deferred”.
- The rendering study deferred further CPU speed and latency work,
  renderer-side fill coverage, a glyph atlas and general affine transforms.
  Revisit them with a measured workload. Native platform parity checks
  remain in [TODO.md](../TODO.md#needs-another-platform).

- **Embedded hosts.** From the
  [embedded host plan](archive/embedded-host-and-renderer.md): `Rgba16Float`
  root targets, which need a color and precision contract first, and shared
  `ModifierTracker` and `MotionCoalescer` helpers, which wait for a second
  consumer.

## Input, focus and dialogs

Low-priority points that the [engine review](archive/engine-review.md) left
open, found by reading the code or by review. Its "Fixed in" sections have the
details.

- A command's own flush runs a task that the previous task queued and takes its
  error. A task that hides another window during that flush clears the shared
  modifiers before the key is delivered.
- On macOS winit reports a modifier key before the new modifiers, so the press
  handler of Shift itself reads Shift as up.
- If the native host reconciles while the focused caret is clipped, the preedit
  stays in the field until its next change.
- Text from an ordinary key press goes to whatever has the focus when it is
  delivered, also if the focus moved after `command_key_input`.
- In a browser, the base of a shifted key is known only for some layouts, and a
  character entered by other means is dropped when the page cancelled the same
  key and it is still held.
- A controller whose dialog ended while its window was hidden answers
  `DialogBusy` to `open` until that window is shown.

## Text and editing

- **A controlled `RangeSlider`.** From the
  [widget priorities](archive/widget-and-rendering-priorities.md#range-validation):
  a form that proposes a pair of endpoints and lets the application refuse it
  without restoring the old value itself. Ship it only if a trial removes that
  rollback without a second copy of the gesture code.

- **Initial caret or selection for a `TextField` focused from code.** From
  the diagram-probe plan. Partly answered by `TextField::session` with
  `EditorStart` (table-editing plan, 0.3.39). Still open is whether a
  standalone policy without a session is wanted.
- **Find in an editor buffer** and **a longer editor undo history.** From
  the app-author plan.
- **Sessions for more editors.** From the
  table-editing plan (`plans/archive/table-editing-improvements.md`) slice 5: `InlineText`,
  the inline number rows, `TextArea` and `SearchField` ignore editor
  sessions today. The inline rows already own a resting and editing policy
  that a later slice can map onto the protocol. Parameter-backed numbers
  ignore sessions too.
  The developer-usability blind tests (F15) supply application evidence for
  `InlineText`: two task-list testers needed to start a row's rename from
  the list and sent synthetic key presses instead. API audit part 6f2 met
  that need with `TextCommand::BeginEdit`, which begins editing a mounted
  label; a session-attached `InlineText` would still need a host that
  describes the label again for each edit.
- **Controlled forms of more controls** (a control built from a value that
  reports a change). From table-editing slice 6. API audit part 6f3 added
  controlled `Checkbox`, `Toggle` and `InlineText` for the developer-usability
  blind tests' per-row state (F16), with the rules in contracts.md's
  "Controlled controls". `RadioGroup`, `Select`, `Slider` and the number
  inputs, and `TextField` have no controlled form; each is considered only
  with its refusal, presentation and callback timing specified, and
  `TextField`'s normalizer contract would then widen as `InlineText`'s did.
  Round 2's evidence: F16 recurred only for display controls, which round 2
  part P6 gave described values (`ProgressBar::new`, `Spinner::new`,
  `Field::status`); no round 2 run needed an editing control without a
  controlled form per row.

- **A form discard from a command action.** From round 2 part P12
  (design `plans/usability/round-2-design-P12.md`, decision P12-D3):
  `FormFields::discard_drafts` takes the `EventContext` a button's or a
  `MenuItem::new` action receives, but a command action, such as a Revert
  bound to a shortcut or the command palette, receives `&mut Runtime` and
  cannot call it. The alternative not taken is a sealed receiver trait
  implemented by `EventContext` and `Runtime` that queues on the same queue,
  delivered at the next flush from a `Runtime`. Round 2's runs and the
  settings-form recipe use buttons; take it up when an application needs a
  Revert command.
- **Refusal for other captioned controls.** From
  plan-audit-repairs (`plans/plan-audit-repairs.md`) slice 2: `Label` and the
  components built on it refuse display text they cannot prepare, but
  buttons, chips, links, menu rows and tab and window titles prepare their
  captions themselves and still fail on such text. Extend the refusal to
  them if a consumer binds data to those captions.
- **A sendable font key for styled text.** From the
  API audit fix plan (`plans/usability/api-audit/fix-plan.md`) part 5b (decision
  G4-7): `RichText` and `TextSpan` are UI-thread values because a span can
  name a runtime-local `FontId`, so a worker cannot build styled text for
  `Runtime::spawn` to return. A sendable key would change `FontId` and
  `FontManager` identity. No run has shown the need; the restriction is
  documented on both types.
- **Script coverage and Linux IME composition hand check.** From the
  TODO repair plan (`plans/todo-repairs.md`) slice 8 hand checks (2026-11-05):
  Chinese text pasted into an inventory cell editor previously rendered as
  missing-glyph marks under the bundled-only Noto baseline. That font-coverage
  gap is now addressed by F4/F5: native `App::new` defaults to
  `pert_ui::system_fonts()` with per-cluster drawable-glyph fallback across
  discovered OS fonts (and fixed-font apps also fall back across their
  configured `FontSource` families after an explicit role replacement). The
  remaining open check from that item is the **Linux IME composition hand
  check** (`NATIVE-05`), still tracked separately.
- **Extended typography (T4).** Deferred on 2026-12-22 when archiving the
  [fonts and typography plan](archive/fonts-and-typography.md); pick up only
  for a demonstrated consumer need:
  - `LetterSpacing`, `WordSpacing`, OpenType `FontFeatures` (`tnum`, `smcp`,
    `liga`), line-height overrides and multi-line text alignment.
  - Wavy/dashed diagnostic underlines via `Painter::stroke_path`.
  - Span-styled `ParagraphLayout` for bold/italic syntax highlighting in
    `pert-ui-extras`'s `Document` control (revisiting `NumberKey`, retained
    view geometry and font identity comparisons in
    `crates/extras/src/document/control.rs`).
  - Named installed system fonts (`system_font("Inter")`).

## Collections

- **Table editing extensions.** From table-editing slice 6 and its
  follow-ups:
  - Cell range selection (D1). Multi-cell copy (D2) and paste (D3) were
    deferred on 2026-12-20 until requested by a consumer.
  - A fill handle.
  - A row-level edit transaction across several cells.
  - The session protocol in `Tree` rows and `PropertyGrid`.
- **The removed-column rule.** From table-editing slice 6: an open edit
  whose column is removed. Columns cannot be removed from a mounted table
  today, so the rule has no trigger. It gets one, and a test, when columns
  become removable.
- **Large collections.** From the
  log-explorer plan (`plans/archive/log-explorer-improvements.md`):
  - An indexed or paged child source for trees with extreme fan-out, with
    incremental flattening.
  - Horizontal virtualization of table cells.
  - An incremental source-update API (append, replace a range) with its
    consistency and invalidation contract.
  - Text selection across collection rows.

## Build and dependencies

- **Duplicate dependency pruning.** From the app-author plan slice 7: two
  `tiny-skia` versions, `thiserror` 1 and 2, winit's Adwaita decorations and
  arboard's X11 fallback, once their cost is measured.
