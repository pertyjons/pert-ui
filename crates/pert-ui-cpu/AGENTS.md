# CPU renderer instructions (`pert-ui-cpu`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/pert-ui-cpu/`. Read
[rendering and platform contract](../../docs/rendering-platform.md) before
changing rasterization, blending or capture behavior.

## Boundaries and parity

- `pert-ui-cpu` renders `DisplayList` scenes and serves captures without a GPU.
  Native windows present its frames through `softbuffer` only when opted in
  (`App::software_rendering` or the `desktop-cpu` feature); there is no
  automatic fallback.
- Capture uses the actual rendered frame and stable target identity, preserving
  scale, crop/clipping and frame/state correlation.
- Keep visual behavior aligned with `pert-ui-wgpu`; rendering primitive changes
  require CPU/GPU parity checks and native evidence updates in
  [verification.md](../../docs/verification.md#native-evidence).
