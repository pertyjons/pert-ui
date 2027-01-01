# Simplify function by function

Status: Done

The structural reviews of [the components](simplify-components.md),
[the runtime](simplify-runtime.md) and
[the remaining libraries and examples](simplify-libraries-and-examples.md)
are done. This pass goes one level down, through every file, type and function,
first crate by crate and then component by component. It also covers what those
reviews left out: the MCP adapter and `apps/`.

## Rules for each step

- Behavior, public API, error order, callback timing, drawing and inspection
  stay the same. A bug found on the way is recorded, not fixed silently.
- A change must make the code easier to read. Leaving good code alone is a
  correct result. Keep the decisions of the earlier reviews.
- Run focused checks, then have Codex and agy review the step read-only. Both
  read `AGENTS.md` first. Fix what they confirm, and commit the step.
- Run the full gates once, after the last step.

## Steps

| Step | Scope | State |
|---|---|---|
| 1. Core and fonts | `core`, `system-fonts`, `noto` | done |
| 2. Scene | `scene` | done |
| 3. MCP adapter | `mcp` | done |
| 4. Renderers | `cpu`, `wgpu` | done |
| 5. Runtime tree | `runtime` — `runtime/` | done |
| 6. Runtime services | `runtime` — everything else | done |
| 7. Hosts | `ui`, `web` | done |
| 8. Shared layer and controls | `widgets` — `shared/`, `controls/` | done |
| 9. Text | `widgets` — `text/` | done |
| 10. Layout | `widgets` — `layout/` | done |
| 11. Collections | `widgets` — `collections/` | done |
| 12. Overlays | `widgets` — `overlays/` | done |
| 13. Windows | `widgets` — `windows/` | done |
| 14. Files and navigation | `widgets` — `files/`, `navigation/` | done |
| 15. Extras | `extras` | done |
| 16. Applications | `apps/` | done |
| 17. Examples | `examples/` | done |

## What each step found

**1.** The lattice rule of a stepped domain was written twice, and the distance to
a neighboring pointer value was a nested closure; both are methods of the
domain. Looking for fonts kept two parallel lists of scripts and dropped repeated
families in two closures. Reading a face repeated checks that the file format or
an earlier check guarantees. About 5.4 million results of `value_at`, `round` and
`offset` were the same before and after. Both reviewers approved; Codex found that
the test for repeated table tags passed without that check, which is repaired.
`live/` and `noto` are unchanged.

**2.** Lowering a scene and preparing a stroke were one function each, of 240 and
400 lines, and are `Lowering` and `Subpath`, `Drafter` and `TileLists`. A blurred
shadow was evaluated by two parallel functions with up to 13 arguments, and has
one `BlurredBox` with its bands. The vector and shadow caches share one lookup.
204,000 random shapes, strokes, shadows, gradients and scenes gave the same bits
and the same errors as before, at the same speed. Only the derived `Debug` text
of `DisplayList` and `PreparedStroke` names other private fields. agy approved.
Codex noted that the sum of a shadow's bands starts from zero, which adds nothing
to a value that is never negative zero, and that stays.

**3.** `input.rs` had 1,300 lines and holds the shared types now, beside
`operator`, `aim` and `typing`; `inspect` and the input tool are split the same way.
Schema parts, argument errors, a mailbox that refuses and a call's outcome were
each written three to eight times. Whether a tool only reads follows from the
grant it needs. Some 16 MB of answers over all tools and 26 gallery pages were the
same before and after, apart from real-time countdowns that also vary between
runs of the old code. Both reviewers saw that every visible control looked up its
scrolling ancestors; it does so only when it is cut off again. A cancelled gesture no
longer asks what the pointer is over before it ends, an answer nothing used.

**4.** On the GPU, `geometry_commands` and the layers' `plan` had about 300 lines
each, and retained geometry was three parallel vectors with a flag. A command is
encoded by `encode_command`, kept in a `Slot`, and pages are packed and composited in
steps of their own. On the CPU, images and external textures share one source, and
blending with a memory and the test for a source that adds nothing are written
once. Bounds checks that the callers had already made are gone. 211 GPU frames on
Intel UHD Graphics 770 and 252 gallery screenshots are the same bit for bit, and
preparation takes as long as before. The shaders are unchanged. The reviewers found a
test helper that started its record buffers anew for each command, which is repaired.

**5.** "Still mounted", the path up through what a component is presented in and
the held modifiers were each written out in three to six places. Tab traversal
computed indices modulo the number of stops and now puts the stops in the order they
are visited; Codex compared 40,962 cases. Composition kept a stack of hidden groups
beside a counter for them, and has the counter. Checks that a component found by its
serial is mounted were always true and are gone. Codex showed that the check of its
identity beside them is not: a deferred operation can replace the whole runtime,
whose serials start over. It is `entry_of` now, with a test. The same gap in the
cleanup after a failed pointer event is older and is INPUT-01 in `TODO.md`.

**6.** Little was left after the earlier review. The search for the longest cut
of a text and the sweep for overlapping components are functions of their own, and
a submitted token was checked twice in a row. Most of what is gone was repeated setup
in tests. Both reviewers approved. Codex found that the test for bitmap fonts
would pass if the wrong face was the one kept, and it checks the face now.

**7.** The native event loop's opening, suspending and detaching of windows are
steps with names, and retrying a failed step, creating renderers and returning focus are
each written once. A browser frame ends in one of the cases of an enum instead of three
variables. 57 test files built the same runtime, 11 the same clipboard and six the same
tool-window helpers. Every feature configuration of the facade passes, and the browser
checks pass in Chrome and Firefox. Windows and macOS are only read, by the author and
both reviewers; no `cfg` condition changed. Codex found that the text caret was
read after the native input method was reset and not before; it is read before again.

**8.** The slider's pointer handling, the select's two looks and the color
picker's painting were one long function each and are split by what they answer or
draw. An inline choice described its face with two flags and has one `Face`. The
highlighted row of a multi-select, the end of a slider's gesture and the color kept
while typing were each decided twice. 95 scenes with input gave the same drawing,
inspection, focus and callbacks. Both reviewers found no change in behavior. Codex
found that a rewritten scroll bar test computed what it expects with the code under test,
and it has its written-out coordinates back.

**9.** The editor answered keys, pointers, paste and undo in long nested functions,
which are split and return early. The byte limit, the offsets of concealed text, a pending
search and a number's step were each decided in several places. 384,000 steps of random
input over 16 text components gave the same drawing, inspection and callbacks. Both
reviewers approved it. Committing a number evaluates its draft once and not twice, so a
normalizer, which has to be pure, runs fewer times.

**10.** A region layout built its regions, splits and lone region in one function that
asked whether a key was "center", and has a function for each. A grid's tracks and a
toolbar's shrinking groups are computed apart from placing them, and a tab strip is
painted part by part. Every child measurement, placement, drawing and inspection of the
tests was logged before and after, and all were equal except in eleven tests that show
timings or wait for background work. Five containers had a key handler that only
declined the key, as the trait's default does. Both reviewers found no change in
behavior.

**11.** The virtual list and the table answered updates, layout, pointers and keys in
long functions, which call named steps in the same order. A reveal ended in five copies
of the same lines. A table's header target is an enum and not a pair of an index and a
flag, and a cell edit that closes is handed to its caller instead of read again. The
drawing, inspection and flushes of 3,565 tests were recorded before and after: all but
eight are equal, and those eight also differ between two runs of the old code. A table
that is not sorted no longer repaints its header when only the icon size changes. Both
reviewers saw that a filtered tree looked up children twice; it does so once.

**12.** Menu branches, option lists and toast stacks did several things in one
function each and are split by what they read, lay out and draw. A menu's items are
checked before its branches are built, so building one returns no error. 91,800 steps of
random input over 17 overlays gave the same drawing, inspection, focus and callbacks.
Codex found that an empty toast stack no longer depended on two theme metrics, so a
change of them would not have ended a gesture as before; the metrics are read without
toasts again.

**13.** Describing the tool windows again, arranging them and following their
requests were long functions and are split by step. A panel's header gave up its controls
in a closure with four copies of the same width. The workspace document was written in
the layout and read in a file of its own; both are in that file now. 111 runs of 120
random steps gave the same drawing, inspection and reported changes before the document
was moved, and the workspace tests pass after it. Both reviewers approved it, and Codex
corrected two comments.

**14.** Creating a file dialog was one function of 230 lines and is split by the
signals it derives. Arranging the dialog and decoding its stored memory are split, and
the decoder's numbered stages are an ordered enum. Keys and paths of rows are converted
in one place. 800 runs of random input gave the same drawing, inspection, requests and
stored memory. Both reviewers approved it. The rustdoc of `FileBrowserController::new`
and `FileDialogController::new` left out `InvalidRoot`, and names it now.

**15.** Arranging a document was one function of 300 lines with two closures, and is
a sequence of steps on its paragraphs and its viewport. Painting a document, a plot and
a plot's marks are split by what they draw, and a plot's pointer by what it answers.
64,740 steps of random input gave the same drawing, inspection and events. Both reviewers
found that a plot dropped its prepared view when preparing the next one failed; it keeps
it again. A plot that draws nothing in the text color no longer repaints when only
that color changes.

**16.** Five files held several subjects and are split by them: the controls page,
the live data, the interaction check, the transform benchmark and the painted tools.
Mounting the gallery was one function and calls one per part, in the same order. All 64
pages gave the same screenshots and inspection in both themes, except the profiler's
timings. Both reviewers found that the source listing on the canvas page had lost a
function; it has it again, and a test holds it. `gate.sh web` cannot run in a worktree
inside the repository, where cargo finds the outer manifest; it passes in a copy.

**17.** The two editors mounted everything in one function and now have one for the
menus, the outline and each dialog. The diagram editor's commands cloned the editor one
by one. The inventory undid and redid through a flag; the log explorer asked whether a
message was stale in each arm. Long paint functions are split by what they draw. Random
input over each application gave the same pixels and inspection as before, except in
the live mixer, whose meters run on a timer, and all twelve headless sessions pass. The
reviewers found that the log explorer shortened the message for every column and
not only its own, which is repaired, and that two READMEs described the wrong file.

## Final verification

Run on 2027-01-01 with all steps and version 0.4.3:

- `dev-local`, `workspace-release`, `loom`, `feature-matrix`, `web`, `web-browser` and
  `packaging` passed, in parallel and in checkouts outside the repository.
- The API listings changed without a change for callers: five containers inherit
  `keyboard_event` instead of repeating it, and the serde methods of
  `NormalizedValue` name their type parameter differently.
- Screenshots of all 64 gallery pages in the dark, light and Aqua themes are the same
  bytes as at `d043e8e0`, except the profiler's, which differ between two runs.
- The native checks passed on Fedora 45 GNOME Wayland, but for one run of the
  interaction check on the CPU. It passed when repeated; see the
  [native evidence](../../docs/verification.md#native-evidence). The clipboard
  check was left out. Windows and macOS were not run.

INPUT-01 and GALLERY-02 in [TODO.md](../../TODO.md) were found on the way and not fixed.
