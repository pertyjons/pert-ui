# GPU renderer instructions (`pert-ui-wgpu`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/wgpu/`. Read
[rendering and platform contract](../../docs/rendering-platform.md) before
changing rendering or capture behavior.

## Boundaries and capture

- `pert-ui-wgpu` consumes the public `DisplayList`. Its explicit backend
  interop API accepts `wgpu` surface targets (`Renderer` under the `surface`
  feature) and host-owned `wgpu::Device`, `wgpu::Queue`, `wgpu::CommandEncoder`,
  and `wgpu::TextureView` handles (`SceneShared` / `SceneRenderer` on `wgpu` 31
  at the crate root, and `v30::SceneShared` / `v30::SceneRenderer` on `wgpu` 30
  under the additive `wgpu30` feature), but no `wgpu` type may leak into
  `pert-ui-runtime` or the `pert-ui` facade.
- `SceneShared` and `SceneRenderer` never own a window or `wgpu::Surface` and
  never install `on_uncaptured_error` or `set_device_lost_callback` on a
  host-supplied device; on native targets they stay `Send + Sync`.
- Keep `wgpu` 30 vs 31 API differences isolated in `src/wgpu_compat/` so the
  shared backend core (`src/backend/`) compiles cleanly under `wgpu31`-only,
  `wgpu30`-only (without pulling `wgpu` 31 into the graph), and unified
  `default + wgpu30`. All WGSL shaders must validate under `naga` 30 as well as
  `wgpu` 31.
- Capture uses the actual rendered frame and stable target identity, preserves
  scale, crop/clipping and frame/state correlation, and is implemented with
  real backends (no placeholder image methods).
- Keep GPU readback and encoding outside time-critical callbacks and image
  bytes outside event history; whole-display capture is a distinct OS service.

## Verification

- Headless CI alone does not establish GPU execution or CPU/GPU parity across
  backends. Record native GPU checks and CPU/GPU parity evidence with platform
  and adapter details in [verification.md](../../docs/verification.md#native-evidence)
  and log missing platform evidence in [TODO.md](../../TODO.md).
