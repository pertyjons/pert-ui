# Coverage shadows: text, masks and vector paths

Status: **revision 2 (2026-12-11), approved for implementation.** Revision 1
was reviewed by agy (five blockers, ten further findings, all taken in below;
see "Review record"). The maintainer asked for shadows, glow and outlines on
text, as close to `BoxShadow` as possible, sharing its parameters and
functions, and extended to lines and other vector geometry; gradient text was
left out. The maintainer's decisions of 2026-12-11 are in "Decisions". Line
references are to `main` at `0215860` (0.3.160).

## Goal

One shadow description casts from any coverage the library draws: a box
(today's analytic `DrawShadow`), a text layout, a coverage mask and a vector
path or polyline. The same three parameters as the box shadow (offset, blur
radius, signed spread) and the same color give:

| Effect | Offset | Blur | Spread |
|---|---|---|---|
| Hard drop shadow (embossed or engraved label) | yes | 0 | 0 |
| Soft drop shadow | yes | > 0 | any |
| Glow | 0 | > 0 | ≥ 0 |
| Outline / halo, painted under the text | 0 | 0 | > 0 |

The box path stays analytic and untouched. Every other caster becomes an
ordinary `DrawMask`, derived on the CPU from the caster's coverage inside the
`VectorRasterizer` both renderers already run on every frame. No shader,
render pass or offscreen target is added, and CPU/GPU parity follows from both
renderers sampling the same derived bytes. The renderers change only where
they read `DrawShadow` (see "Renderers").

## Scope and non-goals

In scope: shadows cast by a `TextLayout` (plain or rich, upright or turned),
by a `MaskImage` and by a vector `Path` filled or stroked (polylines through
`Path::polyline`); `Label::shadow` and `Label::shadow_role`; a gallery
demonstration.

Not in scope:
- Gradient-painted text and gradient-painted shadows (maintainer, 2026-12-11).
- Inset shadows, bevels, emboss lighting, textured text.
- A group drop shadow of arbitrary content (a layer filter). Each call casts
  its own shadow and two casters' shadows blend where they overlap. A rich
  text layout casts one shadow for all its spans (see "Text").
- Shadows of color images and of `DrawShape` arcs and triangles; an arc or a
  triangle casts through `shadow_path` with the same geometry.
- Standalone icons drawn with `Painter::icon` (decision 4). Icons inside rich
  text and a label's adornments cast with their text.
- Several shadows in one call: two calls give two shadows, painted in order.

## Shared description: `BoxShadow` becomes `Shadow`

`BoxShadow` (`crates/pert-ui-runtime/src/shapes/shadow.rs:68`) already holds
the needed parameters: a `Length` blur radius, a `Point` offset and a finite
signed spread, all logical pixels, separate from the color. It is renamed
`Shadow` (decision 1), unchanged otherwise; `Shadow::POPUP` and
`Shadow::DIALOG` stay and their rustdoc says they are elevation presets for
surfaces. `Container::shadow`, `Container::shadow_role` and
`Painter::shadow_shape` keep their names and take `Shadow`. No other public
item is named `Shadow` (`ColorRole::Shadow` is a variant; the CPU renderer's
private alias is renamed). CHANGELOG: "Breaking: `BoxShadow` is now `Shadow`."

Shared code, not copied formulas:

- **Standard deviation.** `Shadow::sigma(scale)` (crate-private) returns
  `hypot(blur_radius · scale · 0.5, SIGMA_AA)` frame pixels for a positive
  blur and `0` for a zero blur. `PreparedShadow::new` and the coverage
  derivation both use it, so a text shadow and a box shadow with the same
  `blur_radius` are equally soft.
- **Reach.** `Shadow::reach(scale)` (crate-private) is
  `|spread| · scale + 4σ + 1` frame pixels: how far from a region coverage
  still shapes the shadow inside it. A shrinking spread moves edges in from
  `|spread|` away, so a raster cut nearer than that would erode from the
  cut. The vector raster region uses it. A mask shadow's culling and layer
  bounds use the exact rectangle its lowering draws (`Shadow::mask_rect`);
  a vector shadow's use the positive spread, `4σ` and four coverage pixels,
  which covers the derived mask's padding of whole pixels. The box path
  keeps its own bounds, which also shrink the box by a negative spread.

Two documented differences from the box shadow, inherent to casting from
coverage:

- **Spread is Euclidean.** Coverage grows by a disc, so convex corners become
  round; the box shadow keeps square corners square (the CSS rule). Round
  joins are what an outline around glyphs needs.
- **A hard mask shadow snaps.** With a zero blur, a mask caster's offset is
  rounded to whole frame pixels so a hard text shadow or outline stays as
  crisp as the text, as the box shadow snaps its edges when unblurred. With a
  positive blur the offset is exact (decision 3).

## Scene contract

`DrawCommand::DrawShadow` (`crates/pert-ui-runtime/src/drawing.rs:1314`, a
`#[non_exhaustive]` variant) generalizes its caster:

```rust
DrawShadow { caster: ShadowCaster, shadow: Shadow, color: Color, clip: Option<Rect> }

#[non_exhaustive]
pub enum ShadowCaster {
    /// The analytic box, evaluated per pixel through `PreparedShadow`.
    Shape { rect: Rect, shape: Shape },
    /// A coverage mask placed as `DrawMask` places it.
    Mask { rect: Rect, mask: MaskId, turn: QuarterTurn },
    /// Vector geometry placed as `DrawVector` places it.
    Vector { vector: VectorId, origin: Point, scale: f32 },
}
```

**Composition** (`crates/pert-ui-runtime/src/runtime/compose.rs:515`) places
each caster as it places the matching drawing command (a `Mask` like
`DrawMask`, a `Vector` like `DrawVector`, scaled by a view) and applies the
inherited clip, so a coverage shadow escapes its component's allocation up to
the ancestor clip, as a container's shadow does. A shadow its clip cannot
reach is culled, and a resource referenced only by a culled shadow does not
enter the scene. `command_logical_bounds` (`compose.rs:666`) returns the
drawn bounds of every caster (see "Reach"), so layer bounds and rounded-clip elision
(`can_elide_shape_clip`, `compose.rs:837`) account for coverage shadows; a
vector's bounds come from the helper `DrawVector` already uses, including the
stroke's width and miter reach.

**Lowering.** `VectorRasterizer::prepare` and `prepare_fills`
(`crates/pert-ui-runtime/src/vector_scene.rs:324`, `:342`) replace each `Mask`
and `Vector` caster, in command order, by drawing commands; a `Shape` caster
stays. Before skipping anything they check that the referenced mask or vector
is in the scene and that a vector's scale is finite and positive, with the
existing errors. Then:

- A transparent color, an empty rectangle, a frame without pixels, or a
  shadow whose reach misses `clip ∩ viewport` records nothing.
- **Mask, zero blur and zero spread:** one `DrawMask` of the caster's own mask
  at the snapped offset.
- **Vector, zero blur and zero spread:** a `DrawVector` at `origin + offset`
  with the solid color, lowered as any `DrawVector` (so in `prepare_fills` a
  stroke stays a stroke for the renderer to cover).
- **Otherwise** the caster's coverage is derived (see "Derivation") into one
  `DrawMask` with `MaskBlend::Linear`, the solid color and the command's clip.
  A derivation that leaves no coverage (an erosion that removes everything)
  records nothing.
- A mask caster's drawn rectangle is checked against `clip ∩ viewport`
  before its shadow is derived or its mask enters the scene.
- A vector caster is rasterized at `origin + offset` over `clip ∩ viewport`
  grown by the reach, so geometry just outside the clip or the window still
  casts into it, and a shrinking spread does not erode from the raster's
  cut. A fill is rasterized as `DrawVector` fills are, on the
  frame's pixels. A stroke is prepared against a frame mapping padded by the
  reach on every side (same position factors and scale, origin moved by the
  padding), so its span is not cut at the window's edges.

**Renderers.** `pert-ui-cpu` validates its scene before lowering it
(`crates/pert-ui-cpu/src/lib.rs:236`, lowering at `:298`); its `check` treats
a `Mask` or `Vector` caster as already lowered later (it checks the reference
and prepares nothing), and its drawing loop refuses a coverage caster that is
still present as `CpuRenderError::Unsupported`. `pert-ui-wgpu` lowers first
(`lib.rs:1062`) and encodes only `Shape` casters; a coverage caster reaching
its encoder is refused. A renderer never drops a shadow.

## Derivation

One crate-private module, `crates/pert-ui-runtime/src/shapes/shadow/coverage.rs`,
defines the derived coverage; both renderers draw its bytes.

**Input and units.** A source mask `a` (8-bit, `w × h`) drawn over a
destination rectangle, and the frame's position factors `sx`, `sy`. The step
between source pixels in frame pixels is `w_x = rect extent along the source
x axis · s / w` and likewise `w_y`: for a mask turned a quarter
(`QuarterTurn::swaps_axes`), source x runs along the destination's height
(`w_x = rect.height · sy / w`) and source y along its width. Text and vector
coverage have `w_x = w_y = 1`. Blur and spread act in the source orientation;
the turn is kept. All distances are in frame pixels.

1. **Pad** each source axis by `ceil(reach / w_axis)` pixels of zero coverage,
   where `reach` excludes a negative spread. A result above
   `MaskImage::MAX_PIXELS` (computed in `u64`) is refused with the existing
   `DrawError::CoverageTooLarge`.
2. **Spread** `s` (frame pixels, `s ≠ 0`). Let `r = min(w_x, w_y)`, the width
   of one source pixel's antialiasing ramp. A two-pass 5×5 chamfer transform
   with the exact Euclidean steps `hypot(i·w_x, j·w_y)` for the offsets
   `(1,0) (0,1) (1,1) (2,1) (1,2)` computes
   `φ(p) = min_q (d(p, q) + (0.5 − a(q)) · r)` over covered pixels `q`
   (`a(q) > 0`), the distance from `p`'s center to the coverage edge, with a
   partly covered pixel placing the edge inside itself. A positive spread
   gives `a'(p) = clamp(0.5 + (s − φ(p)) / r, 0, 1)`; for `s → 0` this
   returns `a` on edge pixels. A negative spread applies the same to `1 − a`
   with `|s|` and inverts the result, treating the area beyond the source as
   uncovered, so a mask covered to its edges erodes from them. The chamfer
   distance is exact along its stencil's directions and longer between them:
   at most 2.75% on square source pixels, growing with their aspect ratio
   (8.2% at 2:1, 13% at 3:1, 29% at 10:1), so a mask stretched unevenly
   spreads less far off its axes. Edge positions from coverage carry an
   error of up to about 0.12 pixel at diagonal corners.
   Any covered pixel grows as an edge, so a faint speck becomes a disc of
   radius `s`, which is the Minkowski sum the spread defines. O(n) whatever
   the spread.
3. **Blur** with `σ` (frame pixels), separably: columns with
   `σ_y = σ / w_y`, then rows with `σ_x = σ / w_x`. Each pass is one 1-D routine: for
   `σ_1D ≤ 4` a sampled Gaussian kernel truncated at `ceil(4σ_1D)` taps per
   side and normalized; above, the row is averaged down by `f = ceil(σ_1D / 4)`,
   blurred with `σ_low = sqrt(σ_1D² − (2f² + 1) / 12) / f` (the box average
   and the linear interpolation back supply the rest of the variance) and
   interpolated back. The direct kernel has at most 33 taps and the reduced
   one runs on `1/f` of the samples, so a pass costs O(n) whatever the blur.
   A prototype measured at most 1.22/255 from the error-function profile of
   an area-sampled edge at `σ = 2` and at most 0.56/255 from `σ = 3` up,
   across the switch. Below `σ = 2` the
   source's pixel grid itself limits accuracy (4/255 at `σ = 1`); there the
   blur is a softening of already antialiased coverage.
4. **Quantize** to 8 bits by rounding.

Working buffers are `f32`, at most two values a pixel at once. The spread's
distances carry a border of two pixels, which a skinny mask would multiply,
so a derivation whose padded mask or distances exceed `MaskImage::MAX_PIXELS`
is refused, keeping the working memory near 130 MiB. A step or spread
beyond 10⁶ frame pixels, or a step below its inverse, is refused before the
`f32` distances could lose it. The same
input gives the same bytes on one platform and build; that is what caching
and CPU/GPU parity need, since both renderers read the bytes one CPU made.

**Placement.** The derived mask covers the destination rectangle grown in
proportion to the padding on each side and moved by the offset; it keeps the
caster's turn.

## Caching

Derived masks live in a second map of the `VectorRasterizer` with the
existing policy: an entry survives while consecutive successful preparations
use it, and a failed preparation keeps the last successful cache
(`vector_scene.rs:109`, `:353`). The key holds the source itself (the
`MaskImage`, whose equality compares shared storage first and then bytes, or
the vector's geometry with every input of its rasterization: origin, scale,
raster region, frame factors and padding) and the derived parameters (`σ`,
spread, `w_x`, `w_y`); the bucket is the source's content key, and a hit is
confirmed by equality.

A static label derives its shadow once. Animating a shadow's color costs
nothing extra; animating its blur, spread or a vector's sub-pixel offset
derives a new mask every frame, and a color whose alpha reaches zero for a
frame drops the entry. Derived masks count toward a renderer's mask budget
and, on wgpu, the adapter's largest texture dimension, like any mask; a very
wide heading with a large blur can exceed a texture dimension that the CPU
renderer accepts. The rustdoc of the casting methods says all of this.

## Public API

Each casting call mirrors the call it accompanies and is made before it, as
`shadow_shape` is made before `fill_shape`. Recording never fails unless the
mirrored call can; preparation errors surface when a renderer lowers the
scene.

| Drawn with | Shadow with |
|---|---|
| `Painter::fill_shape` and friends | `Painter::shadow_shape(rect, shape, Shadow, Color)` (unchanged) |
| `TextLayout::paint(p, origin, color)` | `TextLayout::paint_shadow(p, origin, Shadow, Color)` |
| `TextLayout::paint_turned(p, origin, turn, color)` | `TextLayout::paint_shadow_turned(p, origin, turn, Shadow, Color)` |
| `Painter::draw_mask(image, rect, paint)` | `Painter::shadow_mask(image, rect, Shadow, Color)` |
| `Painter::draw_mask_turned(image, rect, paint, turn)` | `Painter::shadow_mask_turned(image, rect, Shadow, Color, turn)` |
| `Painter::fill_path`, `stroke_path`, `stroke_polyline` | `Painter::shadow_path(path, VectorStyle, Shadow, Color)` |
| `Container::shadow`, `shadow_role` | unchanged |
| `Label` | `Label::shadow(Shadow, Color)`, `Label::shadow_role(Shadow, ColorRole)` |

- Colors are straight-alpha linear `Color`; a zero alpha records nothing.
  `shadow_role` takes any role: a glow or an outline usually follows
  `Primary`, `Surface` or `Background`, a drop shadow `ColorRole::Shadow`. A
  role change repaints without layout.
- `shadow_path` takes the public `VectorStyle`, so one method covers fills,
  strokes and polylines; a zero-width stroke records nothing, as
  `stroke_path` does. It returns `Result` for symmetry with `stroke_path` and
  cannot fail at recording.
- `shadow_mask` derives at the source mask's own resolution and suits masks
  drawn near their pixel size, as text and vector coverage are; a mask drawn
  much smaller than its pixels can exceed `MaskImage::MAX_PIXELS` once
  padded, and one stretched far beyond them gets a correspondingly coarse
  shadow.
- **Text.** `paint_shadow_turned` places its coverage exactly where
  `paint_turned` (`crates/pert-ui-runtime/src/text.rs:455`) places the glyphs,
  sharing the phase choice, baseline snapping and turned placement with it. A
  layout with one coverage part casts from that part. A rich layout with
  several parts (one per run of one color) casts from one combined mask of all
  of them, blended when the shadow is recorded, so differently colored spans
  do not cast overlapping shadows. A layout without ink records nothing.
- **Label.** `Label::paint` clips its text to its allocation when it truncates
  or keeps a refused text (`crates/pert-ui-runtime/src/controls.rs:382`). The
  shadow is painted outside that clip while the laid-out text fits the
  allocation, so an ellipsized label keeps its glow; text larger than the
  allocation (rich content or icons cut at its edge, or a refused text kept
  from earlier) keeps its shadow inside the clip with it, so hidden glyphs
  cast none.
- Every new item has rustdoc with a runnable example; `Shadow`'s
  documentation shows the four effects of the table in "Goal".

## Cost

A derivation is O(n) in the padded mask's pixels whatever the blur and the
spread, and runs once per change of text, scale or shadow parameters, not per
frame. Each frame then costs one extra mask draw per shadow, of the padded
mask's area. Measured in slice 1 against a gate (below).

## Slices

Each slice bumps the patch version, keeps the gate of its row in AGENTS.md
green and is committed on the branch `coverage-shadows`.

1. **Derivation (0.3.161).** The crate-private module with its tests;
   `Shadow::sigma` and `Shadow::reach` used by the box path; a release timing
   probe (`#[ignore]`). **Gate:** a 1 000 × 120 physical-pixel mask with
   `blur_radius = 24` and `spread = 2` at scale 2 derives in under 5 ms in
   release on the development machine; otherwise stop for the maintainer.
2. **Public casters (0.3.162).** `BoxShadow` → `Shadow` with every repository
   use migrated; `ShadowCaster` and the new `DrawShadow`; composition, culling,
   layer bounds and lowering; the renderers' reading of `DrawShadow`;
   `TextLayout::paint_shadow(_turned)`, `Painter::shadow_mask(_turned)`,
   `Painter::shadow_path`; `Label::shadow`/`shadow_role`; rustdoc,
   `docs/rendering-platform.md`, `docs/manual.md`, `docs/contracts.md` where
   they name `BoxShadow`, the diagnostics snapshots if a message changes,
   CHANGELOG and the `api/` listings.
3. **Gallery (0.3.163).** A demonstration on the gallery page that teaches
   drawing: hard and soft shadow, glow and outline on text, and a shadowed
   polyline; CPU and GPU captures reviewed in light and dark themes.

## Tests

- **Derivation:** zero spread and blur return the input; a half-plane edge
  blurred with `σ` in {2, 3, 3.9, 4.1, 5, 6.2, 8, 24, 40} stays within 1.5/255
  of the error-function profile, across the switch at 4, and with `σ = 1`
  within 5/255; a spread disc's radius is
  within 0.15 px of the requested growth for spreads 1, 2.5 and 4; a straight
  edge grows by exactly `s`; a negative spread erodes; a faint hairline
  grows; `w_x ≠ w_y` scales each axis; padding, output size and the
  `MAX_PIXELS` refusal; two runs give equal bytes.
- **Consistency with the box shadow:** a rounded rectangle cast as a mask
  and as a `Shape` caster with zero spread render on the CPU renderer at
  scales 1, 1.25 and 2 within 2/255 of each other in encoded bytes for a
  dark shadow over white, and within 2/255 in linear light beyond one step
  of the frame's sRGB encoding for a white glow over black. Coverage is held
  in 8-bit linear steps, so over black the faintest tail of a light shadow
  shows them: up to 13/255 in sRGB where the analytic box fades smoothly.
  A square mask agrees beside its edges with a spread, whose Euclidean
  corners differ by design.
- **Composition and lowering:** the shadow escapes the component's
  allocation up to the ancestor clip; culling and layer bounds use the reach;
  recording order; turned text; one shadow mask for a multi-color layout;
  zoom-view scaling; `prepare` and `prepare_fills` lower coverage casters and
  keep `Shape` casters; validation before skipping; a hard vector shadow
  stays a stroke under `prepare_fills`; a vector just outside the clip or the
  window casts into it; an unchanged second frame reuses the derived mask; an
  ellipsized label's shadow is not clipped to its allocation, while a label
  whose text is cut at its edge casts nothing from the hidden glyphs.
- **Renderers:** the CPU renderer draws coverage shadows and refuses an
  unlowered one; the CPU/GPU parity check gains text-shadow, outline and
  stroked-polyline fixtures, judged with the existing mask tier.
- **Facade:** the new cases join `crates/pert-ui/tests/presentation/shadows.rs`.

## Decisions

Made by the maintainer on 2026-12-11 after agy's input:

1. `BoxShadow` is renamed `Shadow`.
2. `Label::shadow` and `Label::shadow_role` are included; the role is any
   `ColorRole`.
3. A mask caster's offset snaps to whole frame pixels only with a zero blur
   (agy's alternative, matching the box shadow).
4. Standalone icon shadows (`Painter::shadow_icon`) wait for a demonstrated
   need.

## Review record

**agy, revision 1 (2026-12-11).** Blockers: the CPU renderer validates before
lowering; three-box blur and a 3σ kernel cut miss the 2/255 accuracy and the
box-shadow parity; chamfer spread mixed units and optimized weights broke
straight edges; vector casters were rasterized only inside the clip; layer
bounds and clip elision ignored the new casters. Further: turned-mask axes,
the two text coverage caches, the label's overflow clip, cache keys and
validation order, extreme mask densities, API signatures, blurred offsets,
texture and memory limits, determinism scope, documents to update. All are
addressed in revision 2: the blur uses a 4σ kernel and a reduced-resolution
Gaussian, the spread unscaled Euclidean steps in frame pixels, text combines
its parts when the shadow is recorded instead of adding a cache.

**Codex, implementation (2026-12-11).** Blockers: a clipped vector raster
eroded from its cut under a negative spread (the reach now holds the
spread's full size); composition bounded a stretched mask's derived shadow
by a frame-pixel margin, dropping or cutting it under clips and layers (the
bounds are now the rectangle the lowering draws). Further: lowering checked
a mask shadow's visibility only after deriving it; the stated chamfer bound
was wrong and silent on anisotropic pixels; a skinny mask could multiply the
spread's working memory; the box-consistency bound lacked a color space;
the cache test passed without a cache; the GPU fixture left out text over
its glow; the `Shadow` documentation described only a box. All are
addressed with regression tests.

**agy, implementation (2026-12-11).** Blockers: a label whose rich or icon
text is cut at its edge cast an unclipped shadow of the hidden glyphs (the
shadow is now clipped whenever the laid-out text exceeds the allocation); a
fill a magnifying view holds below its displayed size eroded from its raster
cut, because the reach ignored its larger coverage pixels (two of them are
now added). Further: vector-shadow culling added the spread in logical
units; steps and spreads beyond `f32` could turn the distances into NaN (now
refused); hairline strokes were bounded by their nominal width instead of
the pixel they are drawn with; rustdoc gaps on `VectorRasterizer`, text
shadow errors and mask limits; a weak turned-label test; missing tests for
repainting without layout, validation before skipping, stroke shadows kept
as vectors, cache reuse, snapping, culling with resources, wgpu refusal,
module membership and an outline parity fixture; the gallery lacked a hard
text shadow. All are addressed, the bugs with regression tests that fail
without their fix.

**agy, follow-up (2026-12-11).** No blockers. Composition still bounded a
stroke by its nominal miter, without the antialiasing ramp that grows along
the tip, and converted it to logical units without the frame's stretch (it
now shares `PreparedStroke`'s reach); the vector lowering sized its reach
from the window scale while the derivation stepped by the frame's axes, and
covered the geometry before refusing an oversized derivation (the step and
derivation now come first, and an oversized spread is `CoverageTooLarge` as
for a mask). Tests: debug output and a one-sided ellipsis check in the label
test, no test of the spread's frame-pixel bound, a role change not checked
by color, and a visibility test that held without its check. The docs of
`prepare_fills` and the parity record are completed. All are addressed;
each bug and test gap has a test that fails without its fix, except the
step agreement, which differs only on viewports of a pixel or less.
