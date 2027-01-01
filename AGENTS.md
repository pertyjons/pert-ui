# Project instructions for pert-ui

## Scope and routing

These instructions apply throughout this repository. More specific nested
`AGENTS.md` files govern their subtree (each has a sibling `CLAUDE.md`
containing `@AGENTS.md` so Claude Code loads it too); user instructions take
precedence. Code, comments, documentation, UI strings and commit messages are
in English; respond to the user in their language. This file is the single
authoritative root instruction file; root `CLAUDE.md` only contains
`@AGENTS.md`. Put root instructions here, never there.

This is a public Rust GUI library built from scratch, with general widgets and
opinionated defaults. Application requirements guide capabilities, not
domain-specific widget types. Future unit presets may compose general
parameter/mapping/formatting APIs; do not bake application semantics into base
controls or the data model. Both the headless and native gallery use the public
facade. MCP support belongs only in the optional, unpublished `pert-ui-mcp`
adapter (`crates/mcp`, under construction). It serves stdio and opens no port;
applications serve its tools over any other transport, such as HTTP, with their
own implementation. No other library package depends on it or knows a tooling
protocol, and applications can still build their own tooling on the public
inspection contract. The libraries are on crates.io since 0.3.220. Do not
describe proposed APIs, platforms or performance targets as verified;
[CHANGELOG.md](CHANGELOG.md) and the design notes record what exists.

Outside initial scope: AccessKit, legacy OS support, X11 and plugin hosting.
Earlier consumer inventories are historical research; their architecture and
sibling-repository paths are not library requirements. The CPU renderer
(`pert-ui-cpu`, facade `cpu` feature) is in scope and is presented in native
windows through `softbuffer` only when opted in (`App::software_rendering` or
`desktop-cpu`, no automatic fallback). Experimental WebAssembly browser
presentation lives in `crates/web` (`pert-ui-wgpu` WebGPU with
automatic `pert-ui-cpu` Canvas 2D fallback; see [docs/web-guide.md](docs/web-guide.md)).

Read the governing document before changing an area:

| Area | Read first |
|---|---|
| Package boundaries & architecture | [docs/architecture.md](docs/architecture.md) |
| State, composition, input, editing, naming & errors | [docs/contracts.md](docs/contracts.md) (index to `docs/contracts/*.md`) |
| Runtime implementation notes | [docs/internals.md](docs/internals.md) |
| Rendering, GPU/CPU parity & platform contract | [docs/rendering-platform.md](docs/rendering-platform.md) |
| Verification, native evidence & structural searches | [docs/verification.md](docs/verification.md) |
| Application manual | [docs/manual.md](docs/manual.md) |
| WebAssembly & browser host guide | [docs/web-guide.md](docs/web-guide.md) |
| Packaging, breaking changes & release | [docs/releasing.md](docs/releasing.md) |
| Plans, evaluations & archive lifecycle | [plans/README.md](plans/README.md) |
| Facade & platform integration | [crates/ui/AGENTS.md](crates/ui/AGENTS.md) |
| Core real-time & `live` (`loom`) rules | [crates/core/AGENTS.md](crates/core/AGENTS.md) |
| Scene geometry, paints, shadows & `DisplayList` | [crates/scene/AGENTS.md](crates/scene/AGENTS.md) |
| Runtime scheduling, input, callbacks & inspection | [crates/runtime/AGENTS.md](crates/runtime/AGENTS.md) |
| Widget & optional-control API conventions | [crates/widgets/AGENTS.md](crates/widgets/AGENTS.md), [crates/extras/AGENTS.md](crates/extras/AGENTS.md) |
| GPU & CPU renderer boundaries | [crates/wgpu/AGENTS.md](crates/wgpu/AGENTS.md), [crates/cpu/AGENTS.md](crates/cpu/AGENTS.md) |

## Working practice

- `ast-grep` is the tool for structural Rust searches and scoped rewrites; `rg`
  is for file discovery and literal text. Run `ast-grep --version` before
  relying on it; if absent, say so and fall back to `rg` for ad-hoc searches
  rather than presenting a text search as a structural result
  ([verification.md](docs/verification.md#structural-searches)). An `rg`
  fallback does **not** satisfy `scripts/gate.sh consistency`, which requires
  `ast-grep`.
- Inspect existing work before editing and preserve unrelated changes. When
  Git metadata is available, inspect status and staged/unstaged diffs before
  committing, run `git diff --check`, and stage only intended paths. If Git
  metadata is absent, report that limitation and review files directly; do not
  claim a clean diff or invent a commit.
- Keep changes small enough to review and tie tests to behavior or contracts.
- Unit tests live in their own files: `foo.rs` declares `#[cfg(test)] mod tests;`
  and the tests are in `foo/tests.rs` (`tests.rs` beside `lib.rs` or `main.rs`).
  `scripts/gate.sh consistency` rejects a `#[test]` in production source.
  No consumer-specific release scripts, evidence gates, tooling endpoints or
  widget conventions apply here. Updating this file does not authorize changes
  to a sibling checkout.
- Run only checks that exist; never claim a check, platform result, real-time
  guarantee or performance target you did not verify.
- Preparing or packaging libraries is not uploading them; never publish without
  an explicit publication instruction ([docs/releasing.md](docs/releasing.md)).

## Separation of concerns

Use the package boundaries in [docs/architecture.md](docs/architecture.md).
Keep dependencies acyclic and directed toward `pert-ui-core`. A directory name
alone is not proof of a boundary: inspect imports, `Cargo.toml` dependencies
and public signatures.

- `pert-ui-core` and `pert-ui-runtime` build and test without window, GPU or
  OS-service dependencies.
- The facade exposes pert-ui-owned types. `winit`, `wgpu`, `parley` and OS
  handles stay behind internal boundaries; never leak them through re-exports,
  bounds, errors or callback signatures.
- Runtime/state, layout, widgets, text, renderer and platform integration have
  separate responsibilities. Widgets draw through `Painter`, not GPU commands;
  platform adapters translate events, not application actions.
- No dependency, build script, test or shipped example may require a specific
  consumer, sibling checkout, developer home directory, specialized device or
  application-owned tooling server. Domain adapters belong in the host.
- The library does not own the application's data model, background processor
  or undo history. Local state, authoritative edits and lossy telemetry are
  separate contracts with explicit ownership and failure behavior.
- Application consumers choose content and domain meaning, not repaint timers,
  renderer types or cache bookkeeping; keep the supported default path complete.
- Ordinary application code uses the public facade, bindings and defaults;
  custom widgets must be possible through documented public extension points
  without privileged built-in paths. Add abstractions only for demonstrated
  responsibilities.
- Real-time producer callback boundaries (no allocation, locking, panics,
  logging, I/O, event-loop wakes or heap drops) and retained-invalidation rules
  apply wherever callback-facing endpoints or UI updates live — including
  `pert-ui-core`, `pert-ui-runtime`, `pert-ui` and examples.

## Public API and documentation are one deliverable

- Every exposed item (including public fields, variants and trait methods)
  needs useful rustdoc in the same change: purpose, defaults, valid
  values/units, ownership, thread restrictions, lifecycle, errors, relevant
  performance behavior, gesture/cancellation/freshness/dropped-data semantics
  and trait invariants. Keep private implementation private (`pub(crate)` when
  internal sharing is needed); never use `#[doc(hidden)]` to bypass
  documentation.
- Each important use case needs a complete example importing only the public
  API. Rustdoc examples run as doctests (`no_run` only for windows/GPU, still
  compiled; `compile_fail` for type-level restrictions; never `ignore` to hide
  broken examples). Public examples and packaged docs must work without
  workspace-only files. Distinguish design sketches from available APIs.
- When behavior changes, update rustdoc, examples, tests and affected design
  notes together. Keep [CHANGELOG.md](CHANGELOG.md) concise (one section per
  milestone: name added/removed public items and every breaking change with its
  one-line replacement; summarize other changes by user-visible effect; note
  dependency or toolchain churn as such; no plan, review or evidence narrative).
- Root `[workspace.lints]` in [Cargo.toml](Cargo.toml) denies documentation,
  `unsafe_code`, `Debug`, `#[must_use]` and excessive-bool lints; every member
  inherits `[lints] workspace = true`. Never relax them without asking the
  user. Treat rustdoc warnings as errors (`RUSTDOCFLAGS="-D warnings"`). Lints
  cannot prove semantic completeness: review docs as a first-time consumer.
- Do not state volatile counts (tabs, pages, widgets, crates, tests) or
  growing enumerations that go stale; name items only where they matter. Exact
  contract numbers (capacities, limits, supported versions, MSRV) stay exact.

## Rust and data invariants

- Centralize dependency versions in root `[workspace.dependencies]`; published
  local crates still keep a version beside their workspace path.
- Follow the pinned MSRV/toolchain (`rust-toolchain.toml`) and stable Rust.
  The sole `RUSTC_BOOTSTRAP=1` exception is `api/generate.sh` for rustdoc JSON;
  nothing else may use it. Use `Self` in impls, conventional conversion traits
  and focused public types.
- Give domain quantities and identities validated types with private
  invariants. Keep IDs distinct from indices, labels, display order and
  samples/ticks so reordering or recreation cannot retarget stale events.
- Key tables of defaults/per-variant data by typed role or variant with
  compile-time completeness and duplicate checks, never by array position.
- Reject invalid external values (including non-finite numbers where
  forbidden) via `TryFrom`/fallible constructors. Clamp only for documented
  control/layout limits or total presentation mappings (`ProgressStatus::of`);
  reject, never coerce, invalid text offsets, identities or stored preferences.
  Keep presentation formatting separate from canonical values.
- Return typed errors (`thiserror` where appropriate). Do not discard I/O,
  command, persistence or state-reconstruction failures. Avoid `unwrap`/
  `expect` in production paths; explicit fallbacks must have defined semantics.
- Use `#[must_use]` where discarding a value/handle/builder is a mistake.
  Avoid global mutable state, implicit background executors and public shared
  mutexes as a default ownership model.
- Deny `unsafe` in ordinary modules; discuss any new `unsafe` boundary with
  the user first, document safety invariants and test it.
- Version persisted schemas separately from crate versions. Validate closed
  schemas, required fields, identities and ranges; test round trips and
  rejection of invalid/unsupported versions; never reinterpret old data
  silently. Persist deterministic workspace state separately from application
  data.

## Verification and review

During active development, run only targeted tests covering what you changed or
added; do not run full workspace gates on every edit. Before pushing, run the
full gates required for the change from [`scripts/gate.sh`](scripts/gate.sh)
(at least `scripts/gate.sh dev-local`, plus the applicable profiles in the
table below). [`.github/workflows/ci.yml`](.github/workflows/ci.yml)
and [`scripts/gate.sh`](scripts/gate.sh) are the shared authoritative gates
(local script prerequisites: Bash, Python 3 and `ast-grep`).

| Change | Required checks |
|---|---|
| Markdown only | Author review, `scripts/gate.sh doc-hygiene`, `git diff --check`, consistency with existing decisions. |
| Rustdoc / public examples | Targeted doctests, example compilation, affected headless session, warning-free rustdoc, `scripts/gate.sh doc-hygiene`. |
| Package-local ordinary implementation | Formatting, targeted Clippy and package tests (including doctests), `scripts/gate.sh consistency` when touching scene/runtime/widgets, and `scripts/gate.sh diagnostics` when shaped compiler messages change. |
| Public API, identity, scheduling, concurrency, persistence, real-time boundary or cross-package change | `scripts/gate.sh dev-local`, `api-update` (on x86_64 Linux, committing `api/`, then `api` clean), `loom` (if `pert-ui-core::live` changed), `workspace-release` when debug/release behavior can differ, focused contract tests and semantic review. |
| Dependencies, features, toolchain, platform integration or release | All checks above plus `workspace-release`, `feature-matrix`, `packaging`, MSRV, consumer checks ([docs/releasing.md](docs/releasing.md)) and affected native checks. |

Key verification rules:
- Run `scripts/gate.sh --help` for profile commands. An example application
  lives in its own package under `examples/` (window by default, headless with
  `--headless`) and joins `scripts/gate.sh examples`; short API examples live
  in `crates/ui/examples`.
- A new feature defines its supported configurations in
  `scripts/gate.sh feature-matrix`; never rely on an incoherent
  `--all-features` combination.
- Run release-profile boundary tests (`scripts/gate.sh workspace-release`) when
  debug and release behavior can differ (including real-time boundaries).
- Public API listings in `api/` must match the code; regenerate locally with
  `scripts/gate.sh api-update` (or `api/generate.sh`, using the pinned
  `cargo-public-api` version), review the `api/` diff, commit it, and verify
  cleanliness with `scripts/gate.sh api` (which CI runs).
- Headless CI does not establish native GPU/windowing behavior. Run
  `cargo run --locked -p pert-ui-native-checks` on an unlocked hardware-GPU
  desktop and record the platform and result in
  [docs/verification.md](docs/verification.md#native-evidence).
- High-risk changes require an independent human or fresh-context review
  (prefer a different model family when using AI). Reviewers inspect the
  declared scope without authoring fixes or delegating the review. If a
  reviewer or platform is unavailable, record missing evidence explicitly and
  continue reversible work without claiming the gate passed. Recheck repaired
  risks without repeatedly rerunning unrelated expensive checks.

## Reporting deviations and wishes

Every agent working in this repository is also its reviewer. Never stay silent
on verified deviations or concrete improvements, and never silently widen scope
to fix unrelated issues.

- **In scope:** fix as part of the task and mention in your reply.
- **Out-of-scope deviation or improvement:** do not fix without instruction;
  report it in your reply and record a verified finding (never a hunch) in
  [TODO.md](TODO.md) (creating it if missing) following the format and section
  rules in its header. Mention any `TODO.md` entries touching files you change;
  resolving an existing entry is in scope only when the user includes it or the
  task needs it. Remove an entry when resolved, and never leave a `TODO`/
  `FIXME` comment in shipped code as the sole record.
- **Missing or improvable library capability:** when work (such as an example
  or the gallery) reveals a gap or workaround, verify in code that it is really
  missing, search `WISHLIST.md` first, and add/extend an entry (creating the
  file if missing; heading with capability, requester, date, status; what is
  missing with commit/API; purpose; why it matters; possible direction and
  verification check). Do not implement wishes without instruction, mention new
  entries in your reply, and **never link to `WISHLIST.md` from tracked files**
  (Git ignores it).
