# Code structure

Status: Done (2026-12-23)

Make the source easier to navigate and review without changing behavior or public API.
Package boundaries stay as they are. File names below may be adjusted when the code is split.

## Rules for every slice

- Move code only: no behavior, visibility or rustdoc changes beyond what a move needs. Record other findings in `TODO.md`.
- The public API must not change. `api/` listings print the private module path of types from other crates, so a move may change those paths and nothing else; commit the regenerated listings. Compare the test names before and after each move; none may be lost.
- Update `scripts/consistency-guard.sh` allowlists, Markdown links and design notes in the same commit.
- Give a directory to one responsibility with at least three or four files. Use `foo.rs` with `foo/`, never `mod.rs`. New modules import explicitly, not with `use super::*`.
- One commit per crate and slice, with a workspace patch version bump per slice.
- Run formatting, Clippy, package tests, `consistency`, `doc-hygiene` and `api`; run `dev-local` at the end of each slice, and `web` when a slice touches code built for `wasm32`. Run `feature-matrix` once, before the branch is merged.

## Slices

1. **Inline tests (done, 0.3.184).** Move every inline test module in `crates/`, `apps/` and `examples/` to its own file, whatever its size. Start with `text.rs`, `text/tabs.rs` and `vector_scene.rs`.
   - `foo.rs` gets `foo/tests.rs`; `lib.rs` and `main.rs` get `tests.rs` beside them. Several modules in one file keep their module names (`foo/rich_tests.rs`), so test paths do not change.
   - Doctests stay in the documentation. `#[cfg(test)]` helpers that production code calls, such as fault injection, stay beside that code.
   - Add a gate that rejects a `#[cfg(test)]` module with an inline body when it contains tests, including `cfg(all(test, ...))`. Give it a self-test with good and bad samples, and run it from `scripts/gate.sh consistency` and CI.
   - Enable the gate in the last commit of the slice, with no allowlist, and state the rule in `AGENTS.md`.
2. **Scene, renderers and platform (done, 0.3.185).**
   - `scene`: `color.rs` and `viewport.rs` left `display_list.rs`, `Rect` moved to `primitives.rs`, the mask types to `resources.rs`, and `geometry.rs` became `path.rs`.
   - `wgpu`: `lib.rs` became `renderer`, `pipelines`, `geometry` and `error`; parity, smoke and probe modules are under `src/tests/`.
   - `cpu`: `lib.rs` became `renderer`, `prepare`, `frame`, `blend` and `sampling`.
   - `web`: `lib.rs` became `app`, `session`, `events`, `frame`, `dom` and `error`.
   - `pert-ui`: the smoke modules are under `platform/smoke/` and keep their names. `platform/mod.rs` and `core`'s `live/mod.rs` became `platform.rs` and `live.rs`.
3. **Runtime.** Done in 0.3.186 (3a) and 0.3.187 (3b).
   - 3a: `runtime.rs` keeps the `Runtime` type and its lifecycle; `component`, `context`, `error`, `node`, `shared`, `flush`, `focus`, `input` and `diagnostics` left it. `text.rs` became `layout`, `cache`, `service`, `shape`, `coverage`, `style` and `error`.
   - 3b: modules are grouped under `theme/`, `painting/`, `input/`, `text/`, `layout/`, `live_data/`, `tooling/` and `workspace/`. `live` and `inspection` are public modules, so the groups are named `live_data` and `tooling`; `parameter_binding` already was one group and keeps its name.
   - Metrics and palettes left `runtime/theme.rs` for `theme/`, and path drawing is in `painting/paths.rs`. `layout`, `workspace` and `diagnostics` were divided by responsibility.
   - `docs/internals.md` describes where domain types and their `impl Runtime` files live. One cycle of 15 groups remains. It is real: `Runtime`, `Component`, `Element`, `Painter` and text preparation name each other in public signatures.
4. **Widgets (done, 0.3.188).** Shared focus, frame, caption, key and surface helpers moved to `shared/`.
   - `option_list`, `choice`, `list_source` and `filtering` became modules of their own. No module cycle remains, where there had been one of 12 modules and two of 3.
   - `controls` became `label` and `button`, and `containers` became `container`, `flow` and `grid`. `text_fields`, `table`, `virtual_list`, `select` and `choice_controls` were divided by responsibility.
   - Modules are grouped under `layout/`, `controls/`, `text/`, `collections/`, `overlays/`, `windows/`, `navigation/` and `files/`.
5. **Test names (done, 0.3.189).** The `audit` binary is gone: its files moved to the area they cover and are named by behavior.
   - Files that mixed areas were divided, and tests with an obvious home joined the existing file. The test count is unchanged.
   - `foundation/foundation.rs` became `foundation/changing_descriptions.rs`.
6. **Gallery (done, 0.3.190).** The interaction and workspace checks, screenshots and the watchdog are under `checks/`.
   - The generated `tests/teaching/recipes.rs` became one file for each workbench. The regeneration command is unchanged.
7. **Package decisions (decided 2026-12-23).** Neither `pert-ui-files` nor `pert-ui-text` is created now: no demonstrated need justifies the extra package, and the module boundaries already exist.
   - `pert-ui-text` would also have to break the remaining runtime cycle, which includes text preparation. That is a redesign, not a move.
   - Reconsider when someone needs text without the runtime, when the file browser gains heavy or platform-specific dependencies that applications want to avoid, or when measurements show that a split fixes a real build-time problem.
   - Either package then needs maintainer approval and its own plan.

## Unchanged

`core`, `extras`, `system-fonts`, `noto`, the icon packs, `native-checks` and the example applications keep their layout, apart from the test moves in slice 1.

## Risks

- Debug gates miss imports that only `cfg(debug_assertions)` code uses: slice 3a broke the release build until 0.3.191. Run `workspace-release` after dividing a file with such code.
- An independent review of 0.3.191 found no behavior or public API change. Its findings, wider visibility than needed, stale paths and two gaps in the test placement gate, are repaired in 0.3.192.
- Large moves conflict with parallel work: land each slice before starting other work in the same crate.
- Moved modules can need wider visibility: prefer `pub(super)` or `pub(crate)`, and never export an item to make a move compile.
- Cycles may prove real rather than misplaced code: report them and do not add abstractions only to hide them.
