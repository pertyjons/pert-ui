# Scene instructions (`pert-ui-scene`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/pert-ui-scene/`. Read
[rendering and platform contract](../../docs/rendering-platform.md) before
changing geometry, paint, transform, shadow or `DisplayList` contracts.

## Boundaries and presets

- `pert-ui-scene` stays free of window, GPU and OS-service dependencies and
  must remain headlessly testable.
- Shared elevation presets (`Shadow::POPUP`, `Shadow::DIALOG`) live in
  `src/shapes/shadow.rs`; keep components using shared presets rather than
  ad-hoc `Shadow::new(...)` literals.

## Verification

- Run `scripts/gate.sh consistency` after changing `Shadow` presets or other
  guarded drawing primitives (verified across scene, runtime and widgets).
