# Rendering capabilities and performance

Status: **closed (2026-12-09).** All decided phases (0, J1, 1, F, 2, 3, and 4)
are implemented and merged to `main` (verified on Linux; Windows DX12 and macOS
Metal native parity evidence for phases 2 and 4 is tracked in
[TODO.md](../TODO.md)). Remaining candidates J2 and I were deferred alongside K,
E, and G2 on 2026-12-09; phase 4's optional release-timing measurements were
waived by the maintainer. Created 2026-10-26 at the maintainer's request as an
open exploratory plan; kept as a record of decisions and links to the phase
specifications.

## Roadmap

| Step | Content | State |
|---|---|---|
| Phase 0 | Investigation: needs, gradients, other libraries, baseline, peniko and a vello spike | Done 2026-11-05. [Report](rendering/phase0-report.md), Codex-reviewed; decisions 2026-11-06 |
| J1 | UI work on resize and scale change, found by the baseline | Done in 0.3.103: 18–94 ms per frame became 0.8–3 ms ([j1-resize.md](rendering/j1-resize.md)) |
| Phase 1 | B + C: analytic shapes as one `DrawShape` command, with a paint slot | Done 2026-11-12 (0.3.104–0.3.111). The specification's rules are in rustdoc and [docs/rendering-platform.md](../docs/rendering-platform.md); the [plan](rendering/phase1-plan.md) records the slices, measurements and reviews; most of its offscreen slowdown was removed in 0.3.120, and its CPU and present slowdown in 0.3.128; a remaining GPU difference of 0.08 ms in the cards workload (RENDER-05) was measured with GPU timestamps and accepted on 2026-12-08 ([record](rendering/render05-probe/README.md)) |
| Phase 2 | A: `Paint` with gradients, Oklab by default | Done on Linux (2026-12-09, merged to `main` in `298eb3d`): linear, concentric radial, and angular sweep paints across shapes, borders, masks, vector strokes/fills, arcs, and triangles in both renderers ([specification](rendering/gradient-spec.md), [completion specification](rendering/gradient-completion-spec.md), [slice 0 results](rendering/gradient-probe/README.md), [production measurements](rendering/gradient-probe/integration.md)), shared [theme paints](rendering/theme-paint-implementation.md), `PaintInspection::Sweep` (schema 25), and gradient-painted `ColorPicker` alpha strip. Windows/macOS native parity tracked in [TODO.md](../TODO.md) |
| Phase 3 | D: analytic box shadows | Done 2026-12-07 ([specification](rendering/shadow-spec.md), Claude-reviewed). Public `BoxShadow`, `Painter::shadow_shape`, `Container::{shadow,shadow_role}`, `DrawCommand::DrawShadow`, `PreparedShadow`, `ShadowParameters`, `LimitError::ShadowRecords`, `ColorRole::Shadow`, inherited-clip shadow composition, dedicated wgpu `shadows.wgsl` pipeline, 1D-separable CPU fast path, and default elevation shadows on built-in elevated surfaces |
| Phase 4 | G1: rounded clips and group opacity | Done on Linux (2026-12-09, merged to `main` in `d9153d4`) across slices 1–3 ([specification](rendering/clips-opacity-spec.md)): `Opacity`, `OpacityError`, `LayerClip`, `DrawCommand::{PushLayer, PopLayer}`, `DisplayList::MAX_LAYER_DEPTH`, `Painter::{with_shape_clip, with_opacity, clip_children_shape}`, `Component::opacity`, `Container::{clip_shape, opacity, opacity_signal}`, default rounded child clipping on bordered `Container`, decorated `FloatingWindow`, and floating `ToolWindows`, `DragPreview::DEFAULT_OPACITY` (`0.85`) and `DragPreview::opacity`, `BoxModelInspection::opacity` (schema 26), sound physical-pixel corner elision, band-striped CPU layers, and depth-stratified non-PoT wgpu layer atlas with CPU/GPU parity on Intel UHD Graphics 770 (Vulkan). Optional release-timing measurements waived by maintainer (2026-12-09); Windows/macOS native parity tracked in [TODO.md](../TODO.md) |
| D2 | Coverage shadows: shadow, glow and outline cast by text, masks and vector paths, sharing `Shadow`'s parameters | [Specification](rendering/coverage-shadows-spec.md) revision 2, agy-reviewed and approved 2026-12-11; derivation (0.3.161), lowering, text and `Label` (0.3.162) and the gallery demonstration (0.3.163) on branch `coverage-shadows` |
| F | Strokes covered by the renderers (GPU polyline) | Chosen 2026-11-12 to run before phase 2. [Spec](rendering/stroke-spec.md) with its decisions approved; slice 0 measured 2026-11-12 and 2026-11-13. The tile lists are too slow on the GPU; the spec's alternative (per-segment quads into a coverage atlas) is below today's path in every changing workload and meets the gate the maintainer revised on 2026-11-13: go. All five slices are done (0.3.118): the preparation and its reference are public and both renderers draw every stroke from them, curves flattened, the wgpu renderer on the GPU. Measured after: a frame with a changing polyline takes about a third of the mask path's time in the wgpu renderer, and the CPU renderer draws strokes 3 to 37 times faster. The fallback's masks sample the same reference since 0.3.121 ([spec](rendering/fallback-strokes.md)), and its own stroke code is removed. The mask path's span sort was repaired first (0.3.112) |
| Deferred | J2 (CPU renderer speed), I (latency) | Ranked 5–6 in the report, each with a measured cost; deferred by maintainer decision on 2026-12-09 when closing this plan |
| Deferred | K (fills covered by the renderers) | Proposed 2026-11-16 so that all geometry is drawn by the GPU; the maintainer deferred it the same day. Estimated at F's size or up to twice it, with the same shape: a spec, a slice 0 comparing methods, both renderers, parity and an after-measurement. RENDER-04, the placement error of the fill masks, was repaired in the masks themselves in 0.3.122 |
| Deferred | E (glyph atlas), G2 (affine transforms) | No measured need, or not prioritized |
| Dropped | H (layers and partial redraw), vello as a backend | No measured gain; vello breaks the linear-light blend contract |

Decisions that bind every later phase (the report's Decisions section):

- **Path 1:** pert-ui's own renderers, blending in linear light. vello is a
  reference and a measuring stick, and peniko a model for `Paint`, not a
  dependency of the runtime or the facade.
- **Parity:** interiors stay exact or within ±1 per channel; analytic edges
  get their own documented tier, set by measurement in phase 1.
- **Each phase** gets a spec, a Codex review and the maintainer's approval
  before implementation, and its own before and after measurement.

What the phases chosen so far are for: phases 1–4 add capability (corners,
gradients, shadows, clips) and remove code. They are not expected to make
frames faster; phase 0 and phase 1's slice 0 show that shapes cost little
today. The measured costs that remain are the candidates F, J2 and I; the
maintainer chose F to come before phase 2.

## Why

The rendering path was deliberately small when this plan was created, and
that had costs worth re-examining (the [roadmap](#roadmap) says what has
changed since):

- **Four primitives.** Widgets draw through `Painter`, which records a
  `DisplayList` of `FillRect`, `DrawMask` (a coverage mask times a color),
  `DrawImage` and `DrawVector`. There is no gradient, shadow, blur, opacity
  group, transform or shaped clip.
- **Coverage on the CPU.** Rounded corners, ellipses, arcs, triangles and
  vector paths are rasterized on the UI thread into antialiased masks
  (`crates/pert-ui-runtime/src/shapes.rs`, `vector_scene.rs`), cached per
  runtime and uploaded as textures. A new size, radius or scale means new
  rasterization and upload, so animated geometry and live vector data
  (traces, waveforms) cost CPU time every frame.
- **Three minimal shaders** in `pert-ui-wgpu` (solid quads, masks, images)
  draw everything as alpha-blended quads, six vertices each. The renderer
  re-encodes only changed commands and uploads changed byte ranges
  (`retained.rs`).
- **Measured so far:** a damage-rectangle path against full redraw showed
  no established gain on the measured device; surface acquisition (about
  8 ms, waiting for vsync) dominated, not drawing
  (`docs/verification.md`, the damage probe).

The maintainer's direction: the `DisplayList` may gain new parts; the
library may change its rendering structure where that makes it simpler,
faster or more capable (AGENTS.md's compatibility policy for the
unpublished library).

## Principles

- **Open first, measured always.** Phase 0 looks at several possibilities
  before any is chosen; every implementation phase states the gain it
  expects and measures it.
- **The boundaries stay.** No wgpu or other backend type reaches the
  runtime or the facade; widgets keep drawing through `Painter`; the CPU
  renderer stays in scope and renders every primitive, with a stated
  parity tolerance against the GPU path; captures keep using real
  backends; nothing enters a time-critical producer callback.
- **Simpler is a goal, not only faster.** A direction that removes code
  (for example the coverage-mask cache) counts in its favor.
- **Each implementation phase** gets a design checkpoint (Codex review,
  maintainer approval), CPU-parity and capture tests, the API listing
  gate, and native evidence on the platforms available, recording what
  could not be run.

## Phase 0: investigation (done)

The first step. Its output is the [report](rendering/phase0-report.md) in
`plans/rendering/`, with a ranked list of candidates, each with its
expected gain, cost, risk and the `DisplayList` change it needs. The items
below are what it was asked to cover, kept as the record of its scope. The
report marks item 4 incomplete; phase 1's probe has since measured the
mixer and the diagram editor, and latency waits for candidate I.

1. **Needs.** What the repository's applications and probes draw today
   and what they work around or cannot draw: the gallery (knobs and
   traces), the mixer (meters and sliders), the diagram editor (edges, selection,
   zoom), the log explorer and inventory (dense text and tables),
   floating windows, menus and popovers (separation from the content
   behind them), focus indication and themes. Include what a theme
   author would want to express (gradients on meters and buttons,
   elevation, glows) and what the real-time use cases need (waveforms,
   spectra, scrolling traces).
2. **Gradients in particular** (the maintainer's question: could they be
   added simply?).
   - Linear, radial and conic gradients; color stops; extend modes
     (pad, repeat, reflect).
   - The interpolation color space (sRGB, linear, Oklab) and how it
     interacts with the theme's color system and palettes.
   - Banding and dithering.
   - The representation: a `Paint` (solid, gradient, later image or
     pattern) shared by every fill and stroke, rather than a gradient
     variant per primitive.
   - The cost on the GPU (a few uniforms per instance) and on the CPU
     renderer, and the parity tolerance between them.
   - The `Painter` API, theme roles for gradients and what inspection
     and semantics report.
3. **Techniques in other libraries,** for their primitive set,
   antialiasing method, paint model, text path and CPU fallback: egui
   (tessellated meshes with feathered edges), iced and Slint (instanced
   SDF quads), vello (compute-based 2D), Skia and its Graphite backend,
   femtovg and NanoVG (stencil-and-cover paths with paints), Flutter's
   Impeller, and Zed's GPUI (instanced primitives and a glyph atlas).
   The aim is to learn which choices fit a retained, backend-independent
   display list with a CPU renderer, not to adopt a dependency by
   default.
4. **A frame-cost baseline** on real workloads (the gallery, the mixer
   with live data, the diagram editor while zooming): scene composition,
   renderer preparation, upload, GPU time, presentation wait, memory for
   masks and textures, and input-to-photon latency. Without it, no
   candidate's gain can be judged.
5. **Constraints.** What wgpu's portable feature set allows on the
   supported platforms (Vulkan, DX12, Metal) and on software
   presentation; MSRV and dependency policy; how each candidate affects
   capture, inspection, the CPU renderer and the `api/` listings.
6. **peniko as the paint model** (the maintainer's request, 2026-10-27).
   [peniko](https://docs.rs/peniko) is Linebender's renderer-independent
   crate of paint and composition types: `Brush` (solid, gradient,
   image), `Gradient` with linear, radial and sweep positions,
   `ColorStops` and an interpolation alpha space, `Extend`, `ImageBrush`,
   `BlendMode` (`Mix` and `Compose`), `Fill` and `Style`. It depends on
   `kurbo` (geometry) and `color`, not on any renderer; vello builds on
   it, and so does the Linebender stack the text path already uses
   (parley, swash). Study:
   - Whether its model fits candidate A and G as the shape of a
     pert-ui-owned `Paint`, blend mode and layer, item by item, and what
     pert-ui must define itself: sweep direction and angle unit (peniko
     reversed the sweep direction's description in 0.5), the
     interpolation color space against the theme's color system, alpha
     interpolation, dithering and the CPU/GPU parity tolerance.
   - Its stability. As of 2026-10-27 it is pre-1.0 (0.6.1, 2026-05-15)
     with no stated 1.0 plan, and broke its API in 0.3 (the move to
     `color`), 0.5 (gradient positions as structs, `Image` to
     `ImageBrush`, `Font` to `FontData`) and 0.6 (kurbo 0.13); each kurbo
     release has meant a peniko release. Its types therefore cannot
     appear in the runtime or facade API (AGENTS.md); the question is
     whether to mirror its concepts in pert-ui's own types, depend on it
     inside a renderer only, or both.
   - What depending on it inside `pert-ui-cpu` and `pert-ui-wgpu` would
     cost: dependency weight, MSRV (1.85 in 0.6), licence (Apache-2.0 or
     MIT), and the translation from pert-ui's types.
   - With it, the renderers of the same family as a backend option
     (question 3): `vello_cpu` and `vello_gpu` (formerly `vello_hybrid`),
     both 0.3.0 and both on the sparse-strips pipeline, `vello_gpu` on
     wgpu 30 as pert-ui is. A spike that renders the `DisplayList`
     through both would measure frame cost and CPU/GPU parity against
     today's renderers. Their documentation states that mask layers,
     complex filter graphs and some blend modes panic, which the
     translation would have to exclude, and that glyph caching is
     experimental.
   - `anyrender`'s `PaintScene` trait (fill, stroke, layers, clip
     layers, glyph runs, box shadow, image) only as a checklist of the
     primitives a display list needs, not as a dependency: the
     `DisplayList` already is pert-ui's backend abstraction, and that
     trait's signatures use kurbo and peniko types.

## Candidate directions

As listed before phase 0. The [roadmap](#roadmap) says which are chosen;
the report ranks them and gives each one's measured case.

- **A. A paint model with gradients.** `Paint` for fills and strokes:
  solid, linear, radial and conic gradients, with defined interpolation
  and dithering. peniko's types (phase 0, item 6) are the reference
  model to compare against.
- **B. Analytic shapes.** Rounded rectangles with per-corner radii and
  borders, ellipses and arcs computed in the fragment shader from
  distance fields, and by the same formula in the CPU renderer. It
  removes CPU coverage masks for ordinary shapes, their cache and their
  uploads, and makes animated sizes and radii free. Phase 1 covers
  rounded and cut rectangles, arcs and triangles; ellipses stay paths.
- **C. Instanced rendering.** One instance per primitive instead of six
  vertices: less data, smaller uploads, simpler batching. Phase 1 does
  this for shapes only; rectangles, masks and images keep their quads.
- **D. Shadows and blur.** Analytic box shadows (an error-function
  falloff, no blur pass) for elevation; a true backdrop blur only if the
  needs survey shows a use worth its render passes.
- **E. A glyph atlas.** Glyphs rasterized once into a shared atlas and
  drawn as instanced quads, for dense text.
- **F. Lines and live vector data on the GPU.** A polyline or
  line-strip primitive with antialiased segments read from a buffer, so a
  new waveform costs only its points; full GPU path rendering
  (tessellation or compute) studied as a larger later step.
- **G. Shaped clips, opacity groups and transforms.** Rounded clips,
  group opacity (fade a whole panel), and affine transforms for knobs,
  rotation and zoom, each with its effect on hit testing and capture
  stated.
- **H. Layers and partial redraw.** Cached textures for expensive static
  subtrees, with a stable layer identity and revision in the
  `DisplayList`; only if the baseline shows a workload that needs it,
  since the damage probe found no gain for a cheap scene.
- **I. Latency.** Present mode, frame queue depth and frame start
  relative to vsync, for input-to-photon time, which matters more than
  drawing cost for playing and recording music.
- **J. Anything phase 0 finds** with comparable value.
- **K. Fills covered by the renderers.** Filled paths (nonzero and
  even-odd, curves, holes, self-intersection) covered by the wgpu renderer
  on the GPU, as F did for strokes, so no fill becomes a CPU mask, with
  the CPU renderer's scanline coverage as the reference. Unlike a stroke,
  whose coverage depends only on the nearest segment, a fill's coverage
  depends on every edge to one side of a pixel, so F's per-segment quads do
  not carry over. Methods for slice 0 to compare: stencil-and-cover with
  multisampling (simple, but coarser edges than the reference and outside
  the parity tiers), CPU tessellation into triangles with an antialiased
  fringe, and signed-area coverage accumulated per row with a compute
  prefix sum (exact edges; overlapping subpaths under nonzero need care).
  A full compute rasterizer such as vello's is out of scope. It lets
  gradients reach vector fills without masks (the masks' placement error,
  RENDER-04, was repaired in 0.3.122); SVG icons drawn as paths instead of resvg images
  would be a natural follow-up. Text stays a glyph raster (E) and images
  stay decoded on the CPU.

## The original open questions, answered

The maintainer answered them on 2026-11-06 (the report's Decisions):

1. **Capabilities:** rounded shapes, then gradients, shadows, and rounded
   clips with group opacity; arbitrary rotation is not prioritized.
2. **Parity:** a stated tolerance per tier, not exact parity at edges.
3. **A rendering dependency:** considered and declined (path 1).
4. **Scheduling:** the plan runs now, as the next work.

## Review record

Phase 0's report was reviewed by Codex on 2026-11-05: fifteen findings, all
confirmed and corrected. The report's review record lists them.
