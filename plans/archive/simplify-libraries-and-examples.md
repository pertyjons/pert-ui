# Simplify the remaining libraries and examples

Status: Done

Continue [the component review](simplify-components.md) and
[the runtime review](simplify-runtime.md). Go through each package
below, including its tests, examples and documentation. Look for rules written
several ways, state kept in parallel and long files that mix responsibilities.
Keep each example easy to read and run on its own.

The scope includes all of [examples/](../../examples/). The MCP adapter and
`apps/` are outside the review. Use the gallery for verification where helpful.

## Rules for each step

- Read the applicable `AGENTS.md` files and contracts first. Check the current
  code against the plan, including files added since it was written.
- Share a helper only where at least two callers need the same rule. Keep real
  differences visible. Prefer a type that rules out an invalid combination.
  Split files by responsibility. A review may end with no change.
- Preserve package boundaries and supported features. Public API changes,
  including breaking changes, are welcome when they make the library easier
  to learn or use. Document each break and its replacement in the changelog.
  Update rustdoc, examples, tests and API listings together.
- Run focused checks, then have Claude Code and agy independently review the step
  read-only. Both read `AGENTS.md` first and check for missed paths and
  regressions. Fix confirmed issues in scope, recheck, record the result below
  and commit the step. Record missing review or platform evidence explicitly.

## Libraries

Paths are relative to `crates/<package>/src/` unless stated otherwise.
The questions guide the review. They do not assume a defect.

| Step | Scope | What to check | State |
|---|---|---|---|
| 1. Core values | `core` — `choice`, `normalized`, `parameter_id`, `parameter`, `family`, `erased` | Do typed and erased values enforce the same identity, range and mapping rules? | done |
| 2. Edits | `core` — `edit`, snapshots and outcomes | Trace begin, preview, commit, cancellation and conflicts. Keep stale tokens distinct from current edits and preserve terminal outcomes. | done |
| 3. Live data | `core` — `live`, including item, series, sync and wake | Trace ownership through publish, overflow, drain, removal and shutdown. Preserve bounded producer work, gaps, wake ordering and reclamation. | done |
| 4. Geometry and paint | `scene` — `primitives`, `transform`, `viewport`, `color`, `gradient`, `shapes`, `path` | Compare validation, clipping, projection and rounding across fills, strokes and shadows. Check fractional scales and empty bounds. | done |
| 5. Scene and frame | `scene` — `display_list`, `vector_scene`, `layers`, `resources`, `render_limits`, `error`, `frame` and PNG | Trace resource identity, nesting, limits and failure order. Check that capture preserves target, crop, scale and frame identity. | done |
| 6. CPU rendering | `cpu` — renderer, preparation, frame, runs, sampling, gradients, blend, sRGB and cost examples | Compare pixel and span paths, mask coverage and compositing. Test refusal before cache mutation and compare rendered frames. | done |
| 7. GPU preparation and drawing | `wgpu` — backend geometry, shapes, strokes, gradients, shadows, layers, pipelines and `shaders/` | Compare batch selection, pipeline state and shader inputs. Check clipping, masks and blending against the same CPU scenes. | done |
| 8. GPU resources and hosts | `wgpu` — textures, external textures, retained data, scene renderer, target, renderer, errors, `v30` and `wgpu_compat/` | Follow reuse, eviction, acquisition failure, retry and readback. Keep host devices and callbacks host-owned and version differences isolated. | done |
| 9. Fonts | `system-fonts` — discovery and `sfnt`. `noto` — static font and asset tests | Trace fallback order, duplicate faces, search limits, malformed data and I/O failures. Preserve borrowing of the unmodified bundled font. | done |
| 10. Facade | `ui` — exports, `app`, headless sessions, close, `cpu`, `images`, `svg_images`, guides and `crates/ui/examples/` | Compare setup, validation and error paths across features. Check the short examples as consumers. Keep the earlier `Svg` simplification intact. | done |
| 11. Native host | `ui` — `platform` and all submodules | Trace input, IME, clipboard, focus loss, window closure, scheduling, presentation and recovery. Keep native software rendering opt-in. | done |
| 12. Browser host | `web` — app, session, DOM, events, keyboard, IME, clipboard, wake, frame, renderer and errors | Trace listener cleanup, hidden pages, idle wakes, retries, resize and WebGPU fallback to Canvas 2D. Check browser sessions. | done |

Preserve the decisions in [the engine review](../engine-review.md#simplified-in-03203).
In particular, CPU validation precedes vector cache changes (S9), and sharing
the small IME check across hosts did not justify adding public API (S6).

## Example applications

Review each application's model, UI, startup, headless session, tests and README
together. Follow one user action from input to visible result and through its
failure or cancellation path. Prefer documented public APIs and keep domain
rules in the example. Avoid a shared example framework that hides how to build
a standalone application.

| Step | Under `examples/` | What to check | State |
|---|---|---|---|
| 13. Documents and diagrams | `text-editor`, `diagram-editor` | Trace dirty state, background file operations and errors. Check close confirmation in the text editor and undo, export and both property modes in the diagram editor. | done |
| 14. Direct manipulation | `interval-editor`, `tone-curve` | Compare model and screen coordinates, rounding, snapping, drag previews and cancellation. Preserve linked views and point ordering. | done |
| 15. Live controls | `live-mixer` | Follow edits, retries, undo and shutdown across the producer boundary. Keep lossy meter readings separate from committed changes and saved layout. | done |
| 16. Collections | `log-explorer`, `inventory` | Trace row identity through sorting, filtering and updates. Check bounded mounting, worker delivery, validation and undo where applicable. | done |
| 17. Plots | `plot-records` | Follow selection and edits across table, list and plot. Compare navigation, transforms and drawing in default, linked, frequency and dense modes. | done |

## Verification

- For each step follow the [change-to-gate table](../../AGENTS.md#verification-and-review).
  Run formatting, targeted Clippy, package tests and doctests for Rust changes.
  Run affected headless sessions with the arguments in [the gate](../../scripts/gate.sh).
  Keep their assertions and exercise failure paths when simplifying cleanup.
- Run `scripts/gate.sh loom` for changes to core live protocols and
  `scripts/gate.sh consistency` for scene changes. Check renderer parity,
  supported wgpu versions separately and together, and shader validation.
  Record hardware and native results in [verification](../../docs/verification.md#native-evidence).
- The browser host is outside the desktop workspace. Run
  `scripts/gate.sh web web-browser` for affected paths and record which
  browsers and rendering paths actually ran.
- After the last step run `scripts/gate.sh dev-local` including the full
  examples profile. Apply release, API, feature, packaging, MSRV and consumer
  checks as required by the changes. Review the final diff and run
  `git diff --check`.

## What each step found

Claude Code and agy independently inspected the Git diff for each step.
The notes below record the changes and the checks that informed them.
Areas left unchanged already separated responsibilities or used different
rules for different contracts.

**1.** Snapshot construction and serde share field checks. Choice groups
normalize blank headings once. Both reviewers caught sealed bounds exposed by
trait derives, so the manual implementations stay. Added error order and field
tests and clarified overlays. Core tests with and without serde, Clippy,
rustdoc and the core API comparison passed.

**2.** Cancellation and both rejection paths share one transition. Both
reviewers suggested using the same receipt lookup on commit. Tested stale
replies during a newer edit and active delivery failure. Core Clippy and tests
with serde passed.

**3.** All assigned sequences become visible at one release store. A test
combines invalid and overflowed samples in a single gap. Both reviewers
checked the ordering and found no regression. Core Clippy, tests and loom
passed.

**4.** Viewport updates now enforce the constructor and serde invariants. Both
reviewers found ambiguous extent docs. Clarified both attachment paths,
recorded paint failures and documented the breaking migration. Scene tests
with serde, Clippy, rustdoc, consistency and doc hygiene passed. Reviewed both
scene API listings.

**5.** `FrameImage::required_bytes` checks the pixel count before multiplying
by four. Both reviews clarified the host owns suspension. Scene tests, Clippy,
workspace test compilation, consistency and doc hygiene passed. Checked both
generated signatures.

**6.** Both reviews identified duplicated band clipping and a dead fill arm.
Solid and gradient strokes share traversal. Rechecked the clipped path with
both reviewers and compared it with whole-stroke coverage. CPU tests and
Clippy passed.

**7.** The record layout selects the gradient fragment only with its extra
group. Both reviewers flagged changed debug labels. Restored them. Combined
wgpu 30 and 31 tests, Clippy, doctests and hardware CPU/GPU parity passed.

**8.** Both reviewers checked the weak cache. Kept duplicate suppression
because each unique image must upload only once. Added a collision test
against a populated cache and narrowed the lock scope. Both wgpu versions
passed separately and together. Combined Clippy, doctests and hardware texture
tests passed.

**9.** Unified skip handling while retaining the distinction between fallback
and default I/O errors. Both reviewers found the memory deduplication gap.
Added a shared-blob regression including a distinct blob with identical bytes.
Noto remains borrowed. Both packages passed formatting, Clippy, tests and
doctests.

**10.** The facade now derives recognition, decoder selection, feature flags
and file filters from the same variants. App and headless setup, public
exports and `Svg` stay unchanged. Both reviews found no regressions. Clarified
decoder availability per Claude. Formatting, Clippy, facade tests, doctests
and the dynamic document and layout checks passed with image formats, SVG and
desktop CPU enabled.

**11.** Shared retry handling after window input cancellation and merged
deadlines consistently across windows. Kept service failures independent of
input and software presentation opt-in. Both reviews found no regressions.
Applied the simpler first deadline assignment suggested by agy. Formatting,
Clippy, facade tests, doctests and the new deadline cases passed. See the
final verification for desktop evidence.

**12.** Replaced the frame flag and timer pair with `Wake`, and shared the
retry path for refused animation frames. Both reviewers called out the borrow
comment. Clarified it and applied the scoped borrow to both schedulers as agy
suggested. Both rechecked without findings. Wasm Clippy and Chrome and Firefox
CPU Canvas 2D sessions passed, with headless Firefox composition and focus
skips. No WebGPU execution claimed.

**13.** Kept document revision, close and worker handling separate from
Unicode search and completion. Diagram undo and redo move the label with the
document and release the history borrow before installation. Both reviews
found no regressions. Formatting, Clippy, package tests and headless sessions
passed, including original UTF-8 byte positions and both diagram property
modes.

**14.** The same point replacement now drives painting and release. Preserved
interval geometry, grid stepping with snapping off and independent navigation.
Formatting, Clippy, tests and both headless sessions passed, including
cancellation and ordered points. Both reviewers found no behavior issues. Kept
the generated facade listings separate as agy advised.

**15.** Both hosts use the same gain and mute state, sample calculation,
timestamps and interval. The worker queue and browser catch-up limit remain
distinct. Both reviews flagged a redundant alias. Restored unit documentation
and reused `mount` for native startup per Claude. Formatting, Clippy on native
and wasm, package tests and the headless retry, undo and shutdown session
passed.

**16.** A single set tracks live identities across structural edits. Reject
duplicate inserts before mutation so undo cannot delete the original. Added
tests for rejection and remove/reinsert through undo and redo. Log filters own
membership, and sorting only compares rows with an active sort. Both reviewers
found no issues. Formatting, Clippy, tests and headless sessions with 10,000
lines and 2,000 items passed.

**17.** Replaced the linked plot flag with named views, shared their title and
selection key mapping and propagated font errors. Preserved chronological
identity, selection, navigation and separate dense rendering. Both reviewers
found no issues. Formatting, Clippy, tests and all four headless sessions
passed. Repeated and conflicting modes were rejected.

## Follow-up and verification on 2026-12-29

The API check detected a change in the listing order of
`ImageFormat::enabled`. Only its position changed. The workspace diagnostics
also caught an incomplete `testing` module after step 5. Both testing modules
now export `LimitError` and `ResourceKind`. The original closure test passes
without exclusions. Claude Code and agy checked both follow-ups.

The unreadable-font test now owns and removes its temporary directory.
After review, it retries a name collision without touching existing files.
A run in an isolated temporary directory left it empty. Another run with the
first name occupied preserved the existing directory.

- `dev-local`, `workspace-release`, `api` and `web` passed with the code in
  `3f010441`. The core in `b8e581f2` passed `loom` and stayed unchanged.
  The library sources from step 11 passed `feature-matrix` in a separate
  directory. The later testing exports were compiled in each generated API
  configuration and verified by the workspace diagnostics.
- The package gate and workspace publication dry run passed on an export of
  `3f010441` with Rust 1.101.0 (MSRV). No upload took place. An offline
  consumer using the extracted packages ran the dynamic document and layout
  examples, including custom components, and exercised the frame byte limit
  through the testing imports.
- `web-browser` passed in Chrome and Firefox using CPU Canvas 2D with
  the browser host in `32e03b1e`.
  Headless Firefox skipped composition and focus cases. WebGPU execution
  was not tested.
- On Fedora 45 GNOME Wayland, the native runner skipped the clipboard.
  Pacing and both gallery interaction checks failed on the first run and
  passed on isolated reruns. See the [native evidence](../../docs/verification.md#native-evidence).
  Windows and macOS remain unverified.
