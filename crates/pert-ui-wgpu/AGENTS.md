# GPU renderer instructions (`pert-ui-wgpu`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/pert-ui-wgpu/`. Read
[rendering and platform contract](../../docs/rendering-platform.md) before
changing rendering or capture behavior.

## Boundaries and capture

- `pert-ui-wgpu` consumes the public `DisplayList`. Its explicit backend
  interop API may accept `wgpu` surface targets, but no `wgpu` type may leak
  into `pert-ui-runtime` or the `pert-ui` facade.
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
