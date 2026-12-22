# Facade and platform instructions (`pert-ui`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/pert-ui/`.

## Public facade and platform boundaries

- The facade exposes pert-ui-owned types only. Keep `winit`, `wgpu`, `parley`,
  `softbuffer` and OS handles behind internal platform and renderer modules;
  never leak them through public signatures, bounds, errors or callbacks.
- Platform adapters (`src/platform/`) translate OS events into runtime events,
  never application actions. Keep physical pressed-key state separate from
  committed text and IME composition, classify OS repeats, and follow
  [input and focus](../../docs/contracts/input-focus.md) and
  [rendering and platform contract](../../docs/rendering-platform.md).
- Native software rendering through `softbuffer` is strictly opt-in
  (`App::software_rendering` or the `desktop-cpu` feature); never add an
  automatic GPU-to-CPU fallback.

## Tests and examples

- Group new facade integration tests into the matching area binary
  (`crates/pert-ui/tests/<area>/main.rs`, sharing `tests/support`) rather than
  adding top-level test binaries per test file. Name test files after the
  behavior they cover, not after the review that found it. Feature-gated tests belong in
  `tests/features/`.
- `crates/pert-ui/examples/` holds short API examples and test patterns that
  ship with the library; standalone example applications belong in `examples/`.
- Any feature or public export change must update `scripts/gate.sh feature-matrix`
  (when adding features) and regenerate `api/` via `scripts/gate.sh api-update`.
