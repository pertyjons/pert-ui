# Code structure

Status: Active

Make the source easier to navigate and review without changing behavior or public API.
Package boundaries stay as they are until slice 7. File names below may be adjusted when the code is split.

## Rules for every slice

- Move code only: no behavior, visibility or rustdoc changes beyond what a move needs. Record other findings in `TODO.md`.
- Regenerating `api/` must give no diff. Compare the test names before and after each move; none may be lost.
- Update `scripts/consistency-guard.sh` allowlists, Markdown links and design notes in the same commit.
- Give a directory to one responsibility with at least three or four files. Use `foo.rs` with `foo/`, never `mod.rs`.
- One commit per crate and slice, with a workspace patch version bump per slice.
- Run formatting, Clippy, package tests, `consistency`, `doc-hygiene` and `api`; run `dev-local` at the end of each slice.

## Slices

1. **Inline tests.** Move every inline test module in `crates/`, `apps/` and `examples/` to its own file, whatever its size. Start with `text.rs`, `text/tabs.rs` and `vector_scene.rs`.
   - `foo.rs` gets `foo/tests.rs`; `lib.rs` and `main.rs` get `tests.rs` beside them. Several modules in one file keep their module names (`foo/rich_tests.rs`), so test paths do not change.
   - Doctests stay in the documentation. `#[cfg(test)]` helpers that production code calls, such as fault injection, stay beside that code.
   - Add a gate that rejects a `#[cfg(test)]` module with an inline body when it contains tests, including `cfg(all(test, ...))`. Give it a self-test with good and bad samples, and run it from `scripts/gate.sh consistency` and CI.
   - Enable the gate in the last commit of the slice, with no allowlist, and state the rule in `AGENTS.md`.
2. **Scene, renderers and platform.**
   - `scene`: extract `color.rs`, move `Rect` to `primitives.rs` and `MaskImage` to `resources.rs`, rename `geometry.rs` to `path.rs`.
   - `wgpu`: split `lib.rs` into `renderer`, `pipelines` and `geometry`; gather parity, smoke and probe modules under `src/tests/`.
   - `cpu`: split `lib.rs` into `renderer`, `layers`, `sampling` and `blend`.
   - `web`: split `lib.rs` into `app`, `session`, `events` and `error`.
   - `pert-ui`: gather the `*_smoke.rs` files under `platform/smoke/`.
3. **Runtime.** First split `runtime.rs` (`component`, `context`, `error`, `node`, `flush`) and `text.rs` (`layout`, `cache`, `service`).
   - Then group modules: `runtime/`, `theme/`, `text/`, `painting/`, `input/`, `layout/`, `parameters/`, `live/`, `inspection/`, `workspace/`.
   - Move theme roles out of `runtime/theme.rs` and vector path drawing from `geometry.rs` to `painting/paths.rs`.
   - Document the split between domain types and their `impl Runtime` files. Measure which module cycles remain.
4. **Widgets.** First move shared focus, frame, caption, key and binding helpers to `shared/`, to break the 12-module cycle.
   - Then split `controls`, `text_fields`, `table`, `virtual_list` and `select` by responsibility.
   - Then group modules: `layout/`, `controls/`, `text/`, `collections/`, `overlays/`, `windows/`, `files/`.
5. **Test names.** Move `audit_*` and `sweep_*` in `crates/pert-ui/tests/` to the area they cover and name them by behavior. Rename `foundation/foundation.rs`.
6. **Gallery.** Gather check, screenshot and watchdog modules under `checks/`; split `tests/teaching/recipes.rs` by topic.
7. **Package decisions.** Evaluate `pert-ui-files` (file browser and dialog), then `pert-ui-text`. Each needs maintainer approval and its own plan.

## Unchanged

`core` (except `live/mod.rs`), `extras`, `system-fonts`, `noto`, the icon packs, `native-checks` and the example applications keep their layout, apart from the test moves in slice 1.

## Risks

- Large moves conflict with parallel work: land each slice before starting other work in the same crate.
- Moved modules can need wider visibility: prefer `pub(super)` or `pub(crate)`, and never export an item to make a move compile.
- Cycles may prove real rather than misplaced code: report them and do not add abstractions only to hide them.
