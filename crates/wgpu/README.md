# pert-ui-wgpu

Hardware graphics adapter for the owned `pert-ui-runtime::DisplayList` contract.
The normal application entry point is `pert-ui::App`; it selects and drives this
adapter automatically. UI components and drawing commands do not depend on wgpu.

This advanced backend crate exposes wgpu interop explicitly in two forms:
- `Renderer` (enabled by the default `surface` feature, on `wgpu` 31) owns a
  `wgpu::Instance`, `wgpu::Surface`, `wgpu::Adapter`, `wgpu::Device`,
  `wgpu::Queue`, and presentation lifecycle for standalone native or WebGPU
  windows (no event loop, component state, or application data).
- `SceneShared` and `SceneRenderer` render `DisplayList`s into host-owned
  `wgpu::Device`, `wgpu::Queue`, `wgpu::CommandEncoder`, and `wgpu::TextureView`
  resources without owning a window or surface or installing device callbacks,
  and are `Send + Sync` on native targets. `TargetSpec` supports full-attachment
  and signed sub-viewport placement, `TargetLoad` selects preservation (`Load`)
  or scissored opaque/premultiplied clearing, `SceneRenderer::prepare_arc`
  offers O(1) `Arc::ptr_eq` reuse, and `EncodedFrame` / `mark_submitted` guard
  stroke-coverage reuse across generations.

## Cargo features

- `default = ["wgpu31", "surface"]`: full `wgpu` 31 support (embedded
  `SceneShared`/`SceneRenderer` plus surface-owning `Renderer`/`Frame`/`Notice`).
- `wgpu31`: embedded `SceneShared` and `SceneRenderer` on `wgpu` 31 at the crate
  root without `surface`.
- `surface`: implies `wgpu31` and adds `Renderer`, `Frame`, and `Notice`.
- `wgpu30`: additive `v30` module providing embedded `v30::SceneShared` and
  `v30::SceneRenderer` on `wgpu` 30 (and re-exporting the crate-root
  `TargetSpec`, `TargetLoad`, `EncodedFrame`, `RenderError`, `LimitError`, and
  `ResourceKind` types). Using `default-features = false, features = ["wgpu30"]`
  avoids pulling `wgpu` 31 into the dependency graph, and enabling `wgpu30`
  alongside `default` unifies cleanly in workspaces. At least one of `wgpu31` or
  `wgpu30` must be enabled.

Linux uses Vulkan, Windows DX12, macOS Metal, and WebAssembly WebGPU. Hardware
integrated/discrete adapters and 8-bit sRGB targets are required; there is no
software, GLES or X11 fallback. This is not a callback-safe API.

Solid rectangles, retained 8-bit coverage masks for CPU-shaped text and shapes, and
premultiplied sRGB color images are drawn with straight-alpha linear colors and
tints, clipped UV coordinates and retained geometry. Mask and image textures live
in device-wide caches shared by every surface made from one renderer, whatever
their surface formats; they are found by the resources' content keys, confirmed by
equality, so equal content from different allocations or windows on one device is
uploaded once. A scene's unique coverage is limited to 64 MiB, its unique image
data to 256 MiB (`ResourceKind::scene_budget_bytes`), and each resource and
surface to the hardware adapter's own texture dimension. Exceeding a budget or
device limit is a typed `RenderError::Limit`, distinct from capability and GPU
failures, and leaves the renderer usable. Images sample linearly or by nearest pixel,
clamped at their edges, from an sRGB texture that decodes to linear light before
filtering. Failed preparation invalidates
the scene cache so a previous scene can be retried safely. A renderer without a
nonzero extent reports `Frame::Occluded` instead of touching its surface. Native
window management and bounded recovery scheduling belong to the host; the
`Renderer` rustdoc shows the `Frame`/`Notice` recovery loop of a direct host.
Shader source and MIT/Apache-2.0 licenses are included in the package. See
`Renderer` rustdoc for owned-target lifetime, zero-size and error callback
requirements.

Vector commands preserve curves and stroke styles until backend preparation. A
stroke is covered on the GPU from its segments, curves flattened to chords,
without a CPU mask: `Renderer` rustdoc describes the coverage pages. Fills
use the shared `VectorRasterizer` coverage fallback, retaining
only geometry used by the last successful scene. Limits and failures of both
are explicit. `docs/verification.md` records what the stroke path was measured
to cost on the one adapter it ran on; no speedup is claimed elsewhere.

Unchanged command slots reuse encoded quads. Only changed byte ranges are uploaded
into a retained vertex buffer; insertions and reordering may invalidate later slots,
and viewport changes invalidate all geometry. Capacity grows geometrically and is
retained for smaller/empty scenes. Comparison, composition and byte assembly remain
linear in the scene size; this is not a retained GPU subtree/layer compositor.
