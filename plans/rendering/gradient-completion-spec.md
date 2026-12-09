# Phase 2 completion proposal: sweep gradients, masks/vectors, and picker alpha strip

Status: **implemented on branch `rendering-gradient-completion` (2026-12-09).**
All three slices are implemented and verified on Linux (`Intel(R) UHD Graphics
770 (ADL-S GT1)` Vulkan, CPU/GPU parity largest channel difference ≤ 1 across
all linear, radial, and sweep shape/border/mask/vector/arc/triangle fixtures).
`ThemePaint` remains linear and radial until a theme need arises; native
evidence on Windows and macOS remains platform verification outside this Linux
machine. Specifies the remaining code items of phase 2 (candidate A) listed as
open in [rendering-capabilities.md](../rendering-capabilities.md) and
[gradient-spec.md](gradient-spec.md), reconciled against `main` at `0c8fc92`
(0.3.155).

*Coordination with phase 4:* both this spec and
[clips-opacity-spec.md](clips-opacity-spec.md) modify the `@group(1)` gradient
bind group layout. Recommended order: land slices 1–2 of this spec before phase
4 so all gradient pipelines (`shapes`, `masks`, `text_masks`, `stroke_composite`)
are in place before phase 4 adds `@group(1) @binding(2)` (`layer_offset`); if
phase 4 lands first, this spec's new gradient pipelines adopt its 3-binding
`@group(1)` layout.

## Why a completion spec is needed

Linear and concentric radial gradients, shared theme paints, and inspection
support landed on `main` in 0.3.124–0.3.128, but `main` evolved in several
ways since the original [gradient-spec.md](gradient-spec.md):

1. `DrawCommand::FillRect` kept `color: Color` and `Painter::fill_rect` lowers
   gradient rectangles to `DrawCommand::DrawShape` (`drawing.rs:2123-2144`).
2. `Gradient` encodes linear vs radial via `inner: Option<f32>`
   (`gradient.rs:186-192`), which cannot distinguish a third (sweep) geometry.
3. `DrawCommand::DrawMask` gained `blend: MaskBlend` (`Linear` | `Text`) in
   `260b202` (`drawing.rs:1232-1246`), which interacts with gradient tinting.
4. `DrawCommand::DrawVector` strokes now composite from a half-float GPU
   coverage atlas via `stroke_composite.wgsl` (`strokes.rs:381-425`), while
   vector fills lower to `DrawMask` via `VectorRasterizer::prepare_fills`
   (`vector_scene.rs:342-531`). Both still carry `color: Color`.
5. `Painter::stroke_arc` and `Painter::fill_triangle` (`shapes.rs:60-120`)
   already emit `DrawCommand::DrawShape`, whose renderers already support
   gradients, yet their signatures still restrict callers to `Color`.
6. `PaintInspection` (`inspection_paint.rs:44-70`) enumerates `Solid`, `Linear`,
   and `Radial` under `InspectionSnapshot::SCHEMA_VERSION = 24`
   (`diagnostics.rs:1262`).
7. `ColorPicker`'s alpha strip (`color_picker.rs:1007-1015`, `:1159`, `:1335-1344`)
   still rasterizes and uploads a 256×1 `RasterImage` on every HSV change.

## Scope and non-goals

In scope:

1. **Conic (sweep) gradient geometry:** `Gradient::sweep`, `GradientGeometry`
   public geometry accessor, updated `GradientMapping` public contract,
   `Gradient::prepare` / `sample` and `gradients.wgsl` support (fitting inside
   the existing 48-byte `GradientRecord`), pre-`atan2` start-ray tie-breaking,
   slice-0-calibrated interior ray seam/hard-stop tie-breaking (or shared
   deterministic polynomial trig), and `PaintInspection::Sweep` (bumping
   `InspectionSnapshot::SCHEMA_VERSION` from `24` to `25`).
2. **Gradient paints on masks, vector strokes/fills, arcs, and triangles:**
   replacing `color: Color` with `paint: RecordedPaint` on
   `DrawCommand::DrawMask` and `DrawCommand::DrawVector`, updating `Painter`
   methods (`draw_mask*`, `fill_path`, `stroke_path`, `stroke_polyline`,
   `fill_ellipse`, `stroke_ellipse`, `stroke_arc`, `fill_triangle`) to accept
   `impl Into<Paint>`, sharing `gradients.wgsl` across shape, mask, text-mask,
   and stroke-composite pipelines via `@interpolate(flat) u32` gradient indices
   without regressing solid fast paths.
3. **Color picker alpha strip migration:** replacing `alpha_image`
   (`RasterImage`) with a `GradientSpace::Linear` horizontal gradient using
   the `LastStop` fallback policy (plus a `< 1` physical-pixel solid mid-alpha
   guard) over the existing checkerboard, verified for endpoints, midpoint
   alpha, fractional scales (`1`, `1.25`, `2`), narrow widths, and
   pointer-to-value mapping.

Gated on an explicit maintainer decision:

- **`ThemePaint::sweep`:** whether `ThemePaint` and `ThemePaintGeometry`
  (`theme_paint.rs`) also expose sweep recipes now or keep `ThemePaint` linear
  and radial until a theme need arises.

Out of scope:

- **Color picker hue strip and 2D SV area:** stay `RasterImage`s per
  `gradient-spec.md:204-205` (the hue strip is an HSV/Oklch sweep and the SV
  area is 2D).
- **Text, icon, and image convenience APIs (`TextLayout::paint`,
  `Painter::icon*`, `Painter::draw_image*`):** keep taking `Color` for uniform
  tinting (`gradient-spec.md:48-49`).
- **Two-point conical gradients:** concentric radial stays the model.
- **Native Windows and macOS evidence:** platform verification tracked
  separately from this Linux-machine design spec.

## Part 1: Conic (sweep) gradients

### Public API (`pert-ui-runtime`, re-exported by `pert-ui`)

1. **Geometry enum on `Gradient` (`gradient.rs`):**
   ```rust
   // Proposal — not yet an available API.
   #[non_exhaustive]
   #[derive(Clone, Copy, Debug, PartialEq)]
   pub enum GradientGeometry {
       /// Linear ramp from `start` along `axis` (`end - start`) in logical pixels.
       Linear { start: [f64; 2], axis: [f64; 2] },
       /// Concentric elliptical ramp centered at `center` with positive outer
       /// `radii` and inner radius fraction `inner` in `0.0..1.0`.
       Radial { center: [f64; 2], radii: [f64; 2], inner: f32 },
       /// Angular sweep around `center` in logical pixels, measured clockwise
       /// from `+x` in y-down coordinates.
       Sweep { center: [f64; 2], start_degrees: f32, sweep_degrees: f32 },
   }
   ```
   - Constructor on `Gradient`:
     ```rust
     // Proposal — not yet an available API.
     /// Angular ramp centered at `center`, sweeping clockwise from `+x` in
     /// y-down screen coordinates starting at `start_degrees` through
     /// `sweep_degrees` (`0.0 < sweep_degrees <= 360.0`).
     ///
     /// # Errors
     /// Returns [`GradientError::Geometry`] for non-finite angles or
     /// `sweep_degrees` outside `(0.0, 360.0]`, and [`GradientError::Stops`]
     /// for invalid stops.
     pub fn sweep(
         center: Point,
         start_degrees: f32,
         sweep_degrees: f32,
         stops: impl AsRef<[(f32, Color)]>,
     ) -> Result<Self, GradientError>
     ```
     *Design note on `sweep_degrees` vs `end_degrees`:* `Painter::stroke_arc`
     (`shapes.rs:60-68`) already takes `(start_degrees, sweep_degrees)` in
     degrees clockwise from `+x` in y-down coordinates. Using `sweep_degrees`
     matches `stroke_arc` and avoids floating-point cancellation when
     `start_degrees` is large, whereas [gradient-spec.md](gradient-spec.md)
     wrote `(start, end)` to mirror `peniko`. This is listed as an explicit
     maintainer choice below.
   - **Start-angle normalization:** compute `start_f64 = f64::from(start_degrees).rem_euclid(360.0)`,
     narrow `let mut start = start_f64 as f32;`, and clamp boundary rounding:
     `if start >= 360.0 || start == 0.0 { start = 0.0; }`. This guarantees
     `start` is strictly in `[0.0, 360.0)` as `f32` with no `-0.0` and no
     `360.0` (e.g. from `-1e-6`), so equivalent angles share identical
     `content_key()` and `PartialEq`.
   - **Replacing `geometry()` and `inner()` (breaking while unpublished):**
     replace `Gradient::geometry(&self) -> [f64; 4]` and
     `Gradient::inner(&self) -> Option<f32>` with a single
     `Gradient::geometry(&self) -> GradientGeometry`, preventing callers from
     misclassifying a sweep gradient as linear. (Listed as decision 3 below.)
   - Under `Gradient::placed(origin, view)`: `center` maps to
     `[origin.0 + cx * view, origin.1 + cy * view]`; `start_degrees` and
     `sweep_degrees` are invariant under uniform positive view scaling.

2. **Public `GradientMapping` update (`gradient.rs:156-172`):**
   `GradientMapping` currently exposes `coefficients: [f32; 4]` and
   `axis: [f32; 2]` (6 floats), which is insufficient for a sweep gradient
   needing `[ox, oy, inv_sx, inv_sy]` plus `[cos_start, sin_start, span_rad]`
   (7 floats). Update `GradientMapping` to carry the full 8-float payload that
   maps 1-to-1 onto the 48-byte `GradientRecord`:
   ```rust
   // Proposal — not yet an available API.
   #[derive(Clone, Copy, Debug, PartialEq)]
   pub struct GradientMapping {
       coefficients: [f32; 4],
       parameters: [f32; 4],
   }
   impl GradientMapping {
       /// Physical origin followed by the two scale/projection coefficients.
       #[must_use]
       pub const fn coefficients(self) -> [f32; 4];
       /// Geometry-specific physical parameters:
       /// - Linear: `[axis_x, axis_y, 0.0, 0.0]`
       /// - Radial: `[radius_x, radius_y, inner, 0.0]`
       /// - Sweep: `[cos_start, sin_start, span_rad, 0.0]`
       #[must_use]
       pub const fn parameters(self) -> [f32; 4];
   }
   ```
   Replacing `GradientMapping::axis(self) -> [f32; 2]` with `parameters(self) -> [f32; 4]`
   avoids a misleading name for sweep gradients (where the first two slots hold
   `[cos_start, sin_start]` rather than an axis displacement).
   `Gradient::sample(&self, mapping: GradientMapping, x: u32, y: u32) -> [f32; 4]`
   remains the complete reference evaluator for external backends.

3. **Workspace-wide `inner`-discriminator audit (all sites to update from
   `Option<f32>` to `GradientGeometry`):**
   - `crates/pert-ui-runtime/src/gradient.rs`: lines `189`, `278`, `290`,
     `346`, `380`, `386`, `403`, `426`, `444`, `554` (`Gradient::themed` takes
     `GradientGeometry` instead of `([f64; 4], Option<f32>)`).
   - `crates/pert-ui-runtime/src/inspection_paint.rs`: line `90`.
   - `crates/pert-ui-runtime/src/theme_paint.rs`: line `510`.
   - `crates/pert-ui-cpu/src/gradients.rs`: lines `61`, `71` (axis-aligned
     `Rows`/`Columns` caches apply only to `GradientGeometry::Linear`; sweep
     gradients use `Samples::Direct`).
   - `crates/pert-ui-wgpu/src/gradients.rs`: line `105`.
   - `crates/pert-ui-wgpu/src/gradients.wgsl`: lines `40`, `64`, `100-101`.

4. **Inspection (`inspection_paint.rs`):**
   - Add `PaintInspection::Sweep { center: [f64; 2], start_degrees: f32, sweep_degrees: f32, ramp: InspectedRamp }`.
   - Update serde text (`kind: "sweep"`) and binary serialization, validation
     (`finite_pair(center)`, finite `start_degrees`, `0.0 < sweep_degrees <= 360.0`),
     and bump `InspectionSnapshot::SCHEMA_VERSION` from `24` to `25`.

### Mathematical contract, preparation, and seam tie-breaking

1. **Preparation (`Gradient::prepare` for `Sweep`, all in `f64` before
   narrowing to `f32`):**
   - `ox = center[0] * sx`, `oy = center[1] * sy`.
   - `inv_sx = 1.0 / sx`, `inv_sy = 1.0 / sy` (normalizes displacement back to
     isotropic logical space so non-uniform viewport rounding `sx != sy` does
     not skew angles).
   - `start_rad = f64::from(start_degrees).to_radians()`,
     `span_rad = f64::from(sweep_degrees).to_radians()`.
   - `cos_start = start_rad.cos()`, `sin_start = start_rad.sin()`.
   - **Numeric domain check (`GradientError::OutOfRange`):**
     - `ox`, `oy` finite and `|ox|, |oy| <= 4_194_304.0` (`2^22` px, matching
       linear/radial at `gradient.rs:355-356`).
     - `inv_sx`, `inv_sy`, `1.0 / span_rad` finite, nonzero when narrowed to
       `f32`, and `<= 65536.0`.
     - Because `|∇t| = 1 / (r * span_rad)` diverges as `r -> 0` at the center
       of *every* sweep gradient, preparation does not reject based on `1 / r`
       at the center; center pixels (`dx == 0 && dy == 0`) evaluate
       deterministically to `t = 0`.
     - **Precision bound (`Gradient::prepare`):** `angle_uncertainty = 8 * f32::EPSILON * TAU`
       (`~6e-6` rad); preparation rejects `angle_uncertainty / span_rad > gap / 1024`
       with `GradientError::OutOfRange` (same `gap / 1024` criterion as linear and
       radial, admitting spans down to ~`0.35°` for a full `[0, 1]` ramp and `1°`
       for multi-stop ramps while rejecting sub-`0.35°` spans where `f32` angular
       ulps would exceed the 1/255 channel tolerance).
   - **48-byte `GradientRecord` layout (zero struct growth in `gradients.wgsl`):**
     - `coefficients: vec4f` = `[ox as f32, oy as f32, inv_sx as f32, inv_sy as f32]`
     - `axis: vec4f` = `[cos_start as f32, sin_start as f32, span_rad as f32, 0.0]`
     - `settings: vec4u` = `[count, space | (kind << 2), extend, first]`
       where `space = settings.y & 3u` (`0 = Oklab`, `1 = Linear`, `2 = Srgb`)
       and `kind = settings.y >> 2u` (`0 = Linear`, `1 = Radial`, `2 = Sweep`).
     - All `gradients.wgsl` branches (`boundary_side`, `t` evaluation, and
       interpolation space decode at `:40`, `:64`, `:100-101`) switch on `kind`
       and `space` explicitly instead of testing `axis.z >= 0` or raw
       `settings.y`.

2. **Per-pixel evaluation (`Gradient::sample` and `gradients.wgsl`) with
   complete start-ray and interior seam tie-breaking:**
   - At physical pixel center `p = (x as f32 + 0.5, y as f32 + 0.5)`:
     - Logical-isotropic displacement:
       `dx = (p.x - ox) * inv_sx`, `dy = (p.y - oy) * inv_sy`.
     - If `dx == 0.0 && dy == 0.0`: `raw = 0.0`.
     - Otherwise rotate into the start-ray frame (clockwise from `start_rad`):
       ```rust
       let rx = dx * cos_start + dy * sin_start;
       let mut ry = -dx * sin_start + dy * cos_start;
       let ry_mag = (dx * sin_start).abs() + (dy * cos_start).abs();
       // Tie the start-ray seam BEFORE `atan2`: on the start ray, `-dx*sin`
       // and `dy*cos` cancel, so an FMA GPU can leave a tiny negative residue
       // that `atan2` wraps to `2π` (a full-color flip under Pad, Repeat, or
       // odd-ratio Reflect). Snapping `ry` within `SIDE_TIE` to `0.0` forces
       // both CPU and GPU onto `angle = 0.0` (`raw = 0.0`, cycle `0`, `t = 0`).
       if rx >= 0.0 && ry.abs() <= SIDE_TIE * f32::EPSILON * ry_mag {
           ry = 0.0;
       }
       ```
     - `var angle = atan2(ry, rx);` (in `[-π, π]`).
     - If `angle < 0.0 { angle += TAU; }`.
     - Clamp `angle = angle.min(MAX_WRAP_ANGLE);` where
       `MAX_WRAP_ANGLE = TAU.next_down()` (largest `f32` strictly `< TAU`,
       `f32::from_bits(TAU.to_bits() - 1)`): any pixel strictly
       counter-clockwise before the start ray whose `atan2(ry, rx) + TAU`
       rounds up to `TAU` stays strictly `< TAU` on the incoming side of the
       start ray rather than flipping to `0.0`, consistent with the `2π` wrap
       guard below.
     - `raw = angle / span_rad`.
   - **Algebraic ray side test (`boundary_side` for `Sweep`, slice-0-calibrated):**
     - Invoked for any repeat/reflect seam `nearest` or interior hard stop
       `cycle + offset` when `|raw - phase| < window` (window calibrated in
       slice 0 for narrow sweeps where driver `atan2` error scales by
       `1 / span_rad`):
       - **Full-circle wrap guard:** if `phase * span_rad >= TAU - 1e-5` (the
         `2π` wrap returning onto the start ray, >6× the `f32` rounding margin on
         `k * span ≈ 2π` without swallowing stops near `0.99995`), return `-1.0`! Every pixel
         actually on the start ray was already tied to `ry = 0.0` (`raw = 0.0`,
         cycle `0`) above; any pixel that reached `angle` near `TAU` lies
         strictly counter-clockwise before the start ray (`ry < -SIDE_TIE * ε * ry_mag`)
         and must remain on the incoming side of the `2π` boundary (preventing
         an odd-ratio `Reflect` or hard-stop-at-1.0 flip across the start ray).
       - **Interior ray (`0 < rel < TAU`, where `rel = phase * span_rad`):**
         - Compute `(cr, sr) = (cos(rel), sin(rel))` in the rotated `(rx, ry)`
           frame, signed cross product `cross = cr * ry - sr * rx` (positive =
           clockwise past the ray, negative = counter-clockwise before the ray,
           `0.0` = on the ray), and `mag = abs(cr * ry) + abs(sr * rx)`.
         - **Driver-trig caveat & slice 0 exit criteria:** GPU `cos`/`sin` and
           `atan2` are driver approximations whose ULP error can exceed linear/radial's
           `SIDE_TIE = 4 ε` (calibrated only for FMA residues), so an interior
           hard-stop or seam ray computed with driver trig is **not** exact
           across GPUs without calibration. Slice 0 must therefore:
           1. Measure driver `cos`/`sin`/`atan2` discrepancy against Rust `f32`
              across full, partial, narrow (`1°`, `5°`), and hard-stop sweeps
              on cardinal and diagonal interior rays; and
           2. Either establish a **sweep-specific tie tolerance**
              (`SWEEP_SIDE_TIE`) and phase-window width whose ambiguity stays
              below half a physical pixel outside the center, **or** replace
              driver `sin`/`cos`/`atan2` in the sweep path with a **shared
              deterministic `f32` minimax polynomial** (identical arithmetic in
              Rust and WGSL, eliminating cross-driver trig variance entirely —
              note that precomputed per-stop ray directions in `GradientStop`
              would break `ramps` buffer deduplication across different
              `span_rad` placements). Slice 3 implements the method selected by
              slice 0.
   - **Extend modes on `Sweep`:**
     - `Pad`: clamps `t = raw.clamp(0.0, 1.0)`. For a partial sweep
       (`sweep_degrees < 360.0`), angles between the ending ray (`span_rad`)
       and `2π` have `raw > 1.0` and clamp to `1.0` (holding the final stop
       color from the ending ray back to the starting ray, matching
       `gradient-spec.md:64-65`).
     - `Repeat`: tiles `raw` modulo 1 around the circle (when `360 / sweep_degrees`
       is non-integer, the seam at the starting ray is tied cleanly onto
       `raw = 0.0` by the pre-`atan2` tie).
     - `Reflect`: alternates forward and backward ramps on even/odd cycles of
       `raw` (for odd integer ratios such as `120°`, the start ray is tied onto
       cycle `0`, `t = 0.0`, and pixels strictly before `2π` stay in the last
       cycle via the `2π` guard).

## Part 2: Gradient paints on masks, vector strokes/fills, arcs, and triangles

### Public API changes (`pert-ui-runtime`, re-exported by `pert-ui`)

1. **`DrawCommand::DrawMask` (`drawing.rs:1232-1246`, breaking):**
   - Replace `color: Color` with `paint: RecordedPaint`.
   - Migration: match `paint` instead of `color` (use `Paint::Solid(color)`
     when handling solid masks only).
2. **`DrawCommand::DrawVector` (`drawing.rs:1204-1218`, breaking):**
   - Replace `color: Color` with `paint: RecordedPaint`.
   - Migration: match `paint` instead of `color`.
3. **Migration scope:** roughly 113 `DrawMask {` and `DrawVector {` pattern/struct
   sites across ~47 repository files (including facade tests and
   `examples/diagram_editor/session.rs`) are updated in slice 2.
4. **`Painter` recording methods (source-compatible for existing `Color` callers):**
   - `Painter::draw_mask`, `draw_mask_turned`, `draw_mask_blended`
     (`drawing.rs:1814-1861`): `color: Color` → `paint: impl Into<Paint>`.
   - `Painter::fill_path`, `stroke_path`, `stroke_polyline`, `fill_ellipse`,
     `stroke_ellipse` (`geometry.rs:677-806`): `color: Color` → `paint: impl Into<Paint>`.
   - `Painter::stroke_arc`, `fill_triangle` (`shapes.rs:60-120`):
     `color: Color` → `paint: impl Into<Paint>`. (Already record `DrawShape`, so
     both renderers already support them!)
   - Private helper `fn intern_paint(&mut self, paint: Paint) -> RecordedPaint`
     interns any `Paint::Gradient(g)` into `self.list.gradients`.

### Composition and `VectorRasterizer`

1. **`runtime/compose.rs`:**
   - Extract the `place_paint` closure currently inside the `DrawShape` arm
     (`compose.rs:368-385`) and reuse it for `DrawMask` and `DrawVector`.
   - When `DrawMask` or `DrawVector` carries `Paint::Gradient(id)`:
     - Look up `entry.gradients[id]`, map it into window coordinates via
       `g.placed(origin, view)`, and intern into `scene.gradients` **only
       after** clipping/culling proves the command survives.
     - **Turned masks (`QuarterTurn`):** the mask's source UVs turn as today;
       the gradient is placed in destination coordinates and stays anchored in
       destination coordinates (`gradient-spec.md:120-121`).
2. **`VectorRasterizer::lower` (`vector_scene.rs:346-577`):**
   - Carry `paint: RecordedPaint` through both kept `DrawVector` strokes and
     lowered `DrawMask` vector fills (and fallback stroke masks in `prepare` /
     `DisplayList::rasterized`).
   - Keep `gradients: scene.gradients.clone()` intact without renumbering
     (`vector_scene.rs:348`), so `GradientId`s on pass-through `DrawShape`
     (`vector_scene.rs:571`), `DrawMask`, and `DrawVector` commands stay valid
     with zero remapping. (Gradients are already culled to surviving commands
     during `compose.rs`.)
3. **Transparent early-out audit (all sites currently testing `color.alpha() == 0.0`):**
   - `crates/pert-ui-runtime/src/vector_scene.rs:380`
   - `crates/pert-ui-cpu/src/lib.rs:246` (strokes) and `:596` (masks/fills/images)
   - `crates/pert-ui-wgpu/src/lib.rs:1379` (masks/fills/images)
   - `crates/pert-ui-wgpu/src/strokes.rs:72` (strokes)
   At every site:
   - For `Paint::Solid(c)`: keep the existing `c.alpha() == 0.0` early skip.
   - For `Paint::Gradient(id)`: **always** validate `scene.gradient(id)` first
     (returning `DrawError::MissingGradient(id)` / `InvalidReference` /
     `RenderError::Graphics` on missing IDs), and skip drawing only if
     `prepare_paint(mapping)` yields `PreparedPaint::Solid(c)` with
     `c.alpha() == 0.0`.

### `MaskBlend::Text` with `Paint::Gradient`

Because `DrawCommand::DrawMask` carries both `paint: RecordedPaint` and
`blend: MaskBlend`, the combination `(Paint::Gradient, MaskBlend::Text)` is
representable in `DisplayList`. Define it cleanly and totally in both renderers:

- Evaluate the gradient sample at `(x, y)`: premultiplied `[pr, pg, pb, a]`.
- If `a <= 0.0`: source is `[0, 0, 0, 0]`.
- For `MaskBlend::Linear`: `source = [pr, pg, pb, a] * mask_coverage`.
- For `MaskBlend::Text`: recover straight RGB `[pr / a, pg / a, pb / a]`
  (clamped to `[0, 1]`), compute `k = MaskBlend::contrast_factor` from its
  luminance (the formula already in `text_masks.wgsl:17-19` and
  `MaskBlend::contrast_factor`), compute
  `adjusted = MaskBlend::apply_contrast(mask_coverage, k)`, and output
  `source = [pr, pg, pb, a] * adjusted`.
- `TextLayout::paint` and `Painter::icon*` keep taking `Color`, so ordinary
  text never hits the gradient mask path.

### Renderer integration

#### `pert-ui-cpu`

- **Up-front validation (`check` at `pert-ui-cpu/src/lib.rs:372-435`):**
  - Validate and prepare `paint` on `DrawMask` and `DrawVector` via
    `ShapePaint::new(scene, Some(paint), mapping)` (reusing the exact same
    `PreparedPaint` handling as `DrawShape`, including
    `GradientRangePolicy::LastStop` falling back to `ShapePaint::Solid`).
- **Rendering:**
  - `DrawMask` with `ShapePaint::Solid(c)`: unchanged existing path (zero
    overhead for text and solid masks).
  - `DrawMask` with `ShapePaint::Gradient(id, params)`: reuse `Samples::new`
    (`pert-ui-cpu/src/gradients.rs:51-108` — including its `Rows` and `Columns`
    caches for axis-aligned linear gradients) over the clipped mask span,
    multiply by raw or contrast-adjusted mask coverage, and call `self.blend`.
  - `DrawVector` (stroke) with `ShapePaint::Solid(c)`: unchanged `draw_stroke`.
  - `DrawVector` (stroke) with `ShapePaint::Gradient(id, params)`: iterate
    `stroke.for_each_covered(|x, y, cov| ...)` sampling `Samples::at(x, y) * cov`
    and calling `self.blend`.

#### `pert-ui-wgpu`

- **Shared WGSL gradient evaluator:**
  - Extract the gradient evaluation logic (`GradientStop`, `GradientRecord`,
    `@group(1) @binding(0..=1)`, `gradient_color(index, pixel)`) into a shared
    snippet included by:
    1. `shapes.wgsl` (`Source::GradientShape`, existing)
    2. `gradient_masks.wgsl` (`Source::GradientMask(mask_index)` and
       `Source::GradientTextMask(mask_index)`, new — where `mask_index` is the
       mask texture table index, matching `Source::Mask(index)` at
       `pert-ui-wgpu/src/lib.rs:41`, while the gradient index travels per-vertex)
    3. `gradient_stroke_composite.wgsl` (`Source::GradientStroke(page)`, new)
  - All gradient pipelines bind the **same** `@group(1)` gradient bind group
    (`self.gradients.binding()?`) and use
    `BlendState::PREMULTIPLIED_ALPHA_BLENDING` (since `gradient_color` returns
    premultiplied linear RGBA).
- **Sound `@interpolate(flat) u32` vertex encoding (never through interpolated
  float `color`):**
  - The shared vertex buffer keeps its 32-byte stride (`[8 bytes pos, 16 bytes
    payload, 8 bytes uv/offset]`).
  - Solid pipelines (`Fill`, `Mask`, `TextMask`, `Stroke`, `Image`) keep their
    existing vertex layout (`[Float32x2, Float32x4, Float32x2]`) untouched.
  - The new gradient mask, gradient text-mask, and gradient stroke-composite
    pipelines declare their own vertex layout reading attribute 1 as
    `VertexFormat::Uint32` at byte offset 8 (`gradient_index: u32`, written as
    `index.to_le_bytes()` followed by 12 zero padding bytes) and forward
    `@location(0) @interpolate(flat) gradient_index: u32` to the fragment
    shader. Zero floating-point conversion, zero subnormals, zero interpolation
    corruption, exact for all `u32`.
- **Zero solid-path regression:** `Source::Mask`, `Source::TextMask`,
  `Source::Stroke`, `Source::Fill`, `Source::Shape`, and `Source::Shadow`
  pipelines and shaders remain untouched.
- **`validate_command_gradients` (`pert-ui-wgpu/src/lib.rs:1139-1158`):**
  extend to validate `Paint::Gradient(id)` on `DrawMask` and `DrawVector` as
  well as `DrawShape`.
- **Stroke coverage pass (`strokes.wgsl` / `strokes::Atlas`) and retention
  (`retained.rs`):**
  - Coverage pages hold only `R16Float` coverage, independent of paint.
  - Update `strokes::Encoded` (`strokes.rs:45-58`) to replace
    `color: [f32; 4]` with `paint: RecordedPaint` (storing only solid RGBA or
    the scene-local `GradientId`, never stop/placement data).
  - Because encoded vertices carry only the `GradientId` index,
    `RetainedGeometry` command-equality reuse stays valid while
    `gradients::Table::prepare` independently uploads changed stop or placement
    bytes (and `strokes::Atlas` does not re-rasterize unchanged stroke
    geometry when only its gradient stops or placement change).

## Part 3: Color picker alpha strip migration

### Current implementation (`crates/pert-ui-runtime/src/color_picker.rs`)

- `alpha_image(rgb: [u8; 3])` (`:1007-1015`) allocates a `256 × 1`
  `RasterImage::from_srgba8` on every HSV change (`refresh_image` at `:1147-1163`).
- `ColorPart::paint` (`:1335-1344`) paints `paint_checkerboard(painter, bounds)?`
  and then `painter.draw_image(image, bounds, ImageSampling::Linear)`.
- `ColorPart::at` (`:1063`, `:1075`) maps pointer position to
  `alpha = (local.x() / size.width().max(1.0)).clamp(0.0, 1.0)`.

### Proposed replacement

1. Remove `alpha_image` (`:1007-1015`) and skip `refresh_image` for `Part::Alpha`
   (matching `Part::Hue`, `:1151`), so dragging hue or saturation/value allocates
   zero `RasterImage`s and uploads zero GPU textures for the alpha strip.
2. In `ColorPart::paint` for `Part::Alpha`:
   - Paint `paint_checkerboard(painter, bounds)?` as today.
   - Construct the endpoints from `self.hsva.srgb8()`:
     - `[r, g, b] = self.hsva.srgb8()`
     - `left = Color::from_srgb8(r, g, b, 0)`
     - `right = Color::from_srgb8(r, g, b, 255)`
   - Guard degenerate/sub-pixel widths AND use `GradientRangePolicy::LastStop`
     so the alpha strip can never fail a frame with `GradientError::OutOfRange`
     (even at far window origins > 2000 px where `Strict` origin rounding
     exceeds `gap / 1024` for narrow strips):
     - If `width <= 0.0 || height <= 0.0`: draw nothing.
     - If `f64::from(width) * painter.pixel_scale() < 1.0`: fill with solid
       mid-alpha `Color::from_srgb8(r, g, b, 128)`.
     - Otherwise construct the linear gradient with `GradientSpace::Linear` and
       crate-internal `GradientRangePolicy::LastStop` (reusing `Gradient::themed`
       or a crate-internal `with_range_policy(GradientRangePolicy::LastStop)`
       helper in `gradient.rs`, and updating `GradientRangePolicy::LastStop`'s
       rustdoc at `gradient.rs:141` so it covers internal widget gradients as
       well as theme gradients) from `(0.0, 0.0)` to `(width, 0.0)` and draw
       with `painter.fill_rect(bounds, gradient)`.
3. **Why `GradientSpace::Linear` (not `Oklab`)?**
   - Both stops have identical RGB and differ only in straight alpha (`0.0 -> 1.0`).
   - In premultiplied linear space, `(rgb * f) / f == rgb` with zero Oklab
     cube-root/cube round-trip drift, and straight alpha interpolates linearly
     with horizontal position `t = x / width`, matching `ColorPart::at`
     (`local.x() / size.width()` for all `width >= 1.0` logical px; below 1
     logical px `ColorPart::at` clamps its divisor to `1.0`).
4. **Verification checks (per `gradient-spec.md:202-203`):**
   - Compare rendered alpha strip over checkerboard at scales `1.0`, `1.25`,
     and `2.0` on both CPU and wgpu:
     - Leftmost physical pixel center has `alpha ≈ 0.5 / width_px` (near
       checkerboard color); rightmost has `alpha ≈ 1 - 0.5 / width_px` (near
       opaque `[r, g, b]`); center matches linear `alpha = 0.5` over light and
       dark checkerboard squares within ±1 sRGB step.
     - Pointer click at fractional `x` selects `alpha = x / width` (for
       `width >= 1.0`), matching the rendered gradient at that exact x
       coordinate (removing the old `0.5/256` half-texel bilinear clamp offset
       of the 256×1 `RasterImage`).
     - Assert `scene.images()` contains **zero** image for `Part::Alpha` (only
       `Part::Area` and `Part::Hue` keep images).
     - Test narrow widths (`0.2` px, `1e-5` px) and large window origins
       (`x = 4000.0`) to verify zero `GradientError::OutOfRange` failures.

## Delivery slices and verification

1. **Slice 0 (for Part 1 — Sweep `atan2` parity & precision probe):**
   - Small hardware test comparing `Gradient::sample` against WGSL `atan2`,
     pre-`atan2` start-ray tie, and algebraic ray `boundary_side` across full
     `360°`, partial (`90°`, `135°`), narrow (`1°`, `5°`), `Repeat` (integer
     and non-integer ratios), `Reflect` (even and odd ratios such as `120°`),
     45°-diagonal start-ray seams, far origins, and hard stops at scales `1`,
     `1.25`, `2` on Vulkan.
   - Establish the exact `Gradient::prepare` sweep precision domain, decide
     between calibrated `SWEEP_SIDE_TIE` + phase window vs shared deterministic
     polynomial `sin`/`cos`/`atan2` for interior rays, and confirm ±1
     byte/channel interior parity and consistent seam/hard-stop side selection
     before slice 3.
2. **Slice 1 — Color picker alpha strip (independent, zero breaking API change):**
   - Migrate `Part::Alpha` in `color_picker.rs`, remove `alpha_image`, add
     CPU + GPU pixel, fractional-scale, pointer-mapping, narrow-width,
     far-origin, and zero-image tests.
3. **Slice 2 — Gradient masks, vector strokes/fills, arcs, and triangles:**
   - Replace `color: Color` with `paint: RecordedPaint` on `DrawMask` and
     `DrawVector`; migrate all ~113 repository sites; update `Painter` methods,
     `compose.rs`, `vector_scene.rs`, all transparent early-out sites,
     `pert-ui-cpu`, and `pert-ui-wgpu` (shared gradient WGSL, `@interpolate(flat) u32`
     vertex layout for `GradientMask`, `GradientTextMask`, `GradientStroke`,
     `strokes::Encoded`).
   - Add headless CPU tests and native CPU/GPU parity tests: gradient masks
     (including `QuarterTurn` and `MaskBlend::Text`), gradient vector fills
     (curves, holes, fractional bounds), gradient vector strokes (joins, caps,
     polylines, view zoom, `DisplayList::rasterized` fallback), gradient arcs
     and triangles, and `LastStop` fallback.
   - Run paired before/after upload & timing checks on `mixer` and `diagram`
     confirming unchanged solid uploads and median render time within 5%.
4. **Slice 3 — Sweep gradients & inspection schema 25:**
   - Add `Gradient::sweep`, `GradientGeometry`, updated `GradientMapping`,
     update every `inner`-based discriminator across runtime/CPU/wgpu, add
     sweep support in `Gradient::prepare`/`sample` and `gradients.wgsl`, add
     `PaintInspection::Sweep` (`SCHEMA_VERSION = 25`, serde round-trip and
     rejection tests), optional `ThemePaint::sweep` if approved, gallery
     Gradients page update, rustdoc + doctests, `docs/rendering-platform.md`
     (including removing *"Conic paint remains experimental"* at line 481),
     `docs/contracts.md`, `CHANGELOG.md`, `api/` listings, full workspace gate,
     API listing gate, native checks on Linux, and independent implementation
     review.

## Decisions asked of the maintainer

1. **Approve Slices 1–3 as specified** (picker alpha strip, `RecordedPaint` on
   `DrawMask` + `DrawVector` + `stroke_arc`/`fill_triangle`, and sweep
   gradients).
2. **`Gradient::sweep` angle arguments:** `(center, start_degrees, sweep_degrees, stops)`
   (matching `Painter::stroke_arc`, avoiding cancellation for large start angles)
   or `(center, start_degrees, end_degrees, stops)` (matching `gradient-spec.md`
   and `peniko`)?
3. **`Gradient` geometry accessors:** replace `Gradient::geometry() -> [f64; 4]`
   and `Gradient::inner() -> Option<f32>` with a single
   `Gradient::geometry(&self) -> GradientGeometry` (breaking while unpublished,
   preventing sweep-as-linear misclassification), or keep the old accessors
   alongside a new `kind()` method?
4. **`ThemePaint::sweep`:** include sweep geometry in `ThemePaint` /
   `ThemePaintGeometry` in slice 3, or keep `ThemePaint` linear and radial for
   now?

## Review record

- **2026-12-09, revision 1:** independent read-only review by Claude CLI
  (`--tools Read,Grep,Glob --permission-mode plan`) against `main` at `0c8fc92`.
  Found 1 blocker (Part 1), 3 major issues, 7 minor items, and 4 nits; every
  finding was verified against the cited sources and addressed in revision 2:
  - *G-B1 (Blocker — start-ray seam outside tie-breaking):* added pre-`atan2`
    `SIDE_TIE` clamping of `ry` to `0.0` when `rx >= 0.0`, added the `2π`
    full-circle wrap guard (`phase * span_rad >= TAU - 1e-4 -> -1.0`) covering
    `Pad`, `Repeat`, and odd-ratio `Reflect`, and removed the incorrect
    `dot_val < 0` fallback rationale.
  - *G-M1 (Major — gradient index through interpolated vertex `color`):*
    replaced with a dedicated `VertexFormat::Uint32` attribute and
    `@location(0) @interpolate(flat) gradient_index: u32` in the new gradient
    mask and stroke-composite pipelines (keeping the 32-byte vertex stride).
  - *G-M2 (Major — missing `GradientMapping` API & `inner` discriminators):*
    specified the updated 8-float `GradientMapping`, switched all
    `gradients.wgsl` branches to unpack `kind` and `space` from `settings.y`,
    and enumerated every `inner`-based discriminator across `gradient.rs`,
    `inspection_paint.rs`, `theme_paint.rs`, `pert-ui-cpu/src/gradients.rs`,
    `pert-ui-wgpu/src/gradients.rs`, and `gradients.wgsl`.
  - *G-M3 (Major — picker guard still vulnerable to `Strict` `OutOfRange` at
    far origins):* raised the sub-pixel solid fallback to `< 1.0` physical px
    and applied `GradientRangePolicy::LastStop` on the alpha strip gradient.
  - *Minors & Nits:* fixed `start_degrees` `f32` `[0.0, 360.0)` boundary
    clamping and `-0.0` normalization; moved sweep precision bound selection to
    slice 0 measurement; kept `scene.gradients.clone()` intact in
    `VectorRasterizer::lower` (no renumbering); specified `strokes::Encoded`
    carrying `RecordedPaint` for retention; audited all 5 transparent early-out
    sites; noted the ~113-site / ~47-file migration scope; standardized
    `Gradient::geometry()`; included `docs/rendering-platform.md:481` in slice
    3 docs; fixed line citations (`check` 372–435, `lower` 346–577), `ColorPart::at`
    sub-1px note, private `intern_paint`, and removed drafting text.
- *Unchecked by reviewer in revision 1:* `api/` listings, `shapes/shadow.rs`,
  `pert-ui-wgpu/src/{shadows.rs, textures.rs, cpu_parity.rs, strokes.wgsl}`,
  `pert-ui-cpu/src/{runs.rs, srgb.rs}`, `diagnostics.rs`, floating-window and
  tool-window sources, and `tests/foundation/app_error_conversions.rs`.
- **2026-12-09, revision 2 re-review:** focused read-only re-review by Claude
  CLI confirmed G-B1, G-M1, G-M2, and G-M3 resolved (zero blockers; slices 0–2
  ready) and identified 1 remaining major issue in Part 1 plus 1 minor and 4
  nits, all addressed in revision 3:
  - *Major (driver `cos`/`sin` in interior ray side test):* dropped the "exact"
    claim for driver-trig interior rays and made calibrated `SWEEP_SIDE_TIE` +
    phase window vs shared deterministic `f32` minimax polynomial trig an
    explicit slice 0 exit criterion (explaining why per-stop ray directions in
    `GradientStop` would break ramp deduplication across different spans).
  - *Minor (`angle >= TAU` wrap contradiction):* changed to clamping
    `angle.min(TAU.next_down())` so pixels strictly before the start ray stay
    on the incoming side, consistent with the `2π` wrap guard.
  - *Nits:* clarified `Source::GradientMask(mask_index)` naming, replaced
    `GradientMapping::axis()` with `parameters()` to avoid a misleading sweep
    name, noted updating `GradientRangePolicy::LastStop`'s rustdoc at
    `gradient.rs:141`, and documented `@group(1)` landing-order coordination
    with `clips-opacity-spec.md`.
- *Process note:* `plans/rendering-capabilities.md:32-33` originally wrote
  "Codex review"; as in phase 3, this specification uses independent Claude CLI
  review under AGENTS.md's cross-model review policy.
