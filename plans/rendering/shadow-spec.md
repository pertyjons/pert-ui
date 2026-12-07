# Phase 3 proposal: analytic box shadows

Status: **implemented (2026-12-07): revision 2 reviewed by Claude and approved
by the maintainer (slices 1–3 included, `Painter::shadow_shape` selected),
implementation reviewed by Claude with zero blockers.** Created for phase 3
(candidate D) of [rendering-capabilities.md](../rendering-capabilities.md).
Line references below are to `main` at `57b6e92` (0.3.140) when the spec was
written.

## Goal

Custom components and elevated surfaces can draw smooth, soft drop shadows
behind any rectangular [`Shape`] without blur passes, offscreen render targets
or CPU-cached shadow masks. Both `pert-ui-wgpu` and `pert-ui-cpu` evaluate the
same formula per pixel from a compact prepared record, keeping CPU/GPU parity
within the existing tolerance/edge tiers and leaving `shapes.wgsl` untouched so
phase 1 performance cannot regress.

## Scope and non-goals

In scope for phase 3 (slices 1–2, primitive and `Container` support):
- Outer drop shadows for any axis-aligned rectangle with any [`Shape`] (all
  four corners independently `Square`, `Round`, or `Cut`), with offset,
  nonnegative blur radius, signed spread and straight linear RGBA color.
- Public `BoxShadow`, `Painter::shadow_shape`, `Container::shadow`,
  `DrawCommand::DrawShadow`, `PreparedShadow`, `ShadowParameters`, and
  `LimitError::ShadowRecords`.
- Inherited-clip propagation so an outer shadow extends outside its recording
  component's own `bounds` while staying clipped to ancestor/surface clips and
  any explicit `Painter::with_clip`.
- Full CPU/GPU parity tests and before/after CPU and GPU measurements in slice 2.

Gated on an explicit maintainer decision (slice 3):
- `ColorRole::Shadow`, `Container::shadow_role`, and default shadows on
  built-in elevated surfaces (popovers, menus, selects, dialogs, toasts,
  floating windows, floating tool-window frames). On 2026-12-07,
  [layout-consistency.md](../layout-consistency.md#settled-2026-12-07) deferred
  an elevation role; slice 3 reopens that question explicitly rather than
  reversing it silently.

Out of scope for phase 3 (deferred to later phases or follow-ups):
- **Inset shadows:** require clipping to the inner rounded silhouette; revisit
  with or after phase 4 (rounded clips).
- **Cutout of the casting box interior:** the shadow is the pure convolved
  silhouette painted behind the box, not clipped out of the interior. Painting
  an opaque panel's fill directly over it avoids alpha-conflation edge halos at
  antialiased corners and matches GPUI/Skia drop-shadow primitives. Caveat:
  under a translucent fill (including a translucent custom
  `PaintRole::PopupBackground`), the shadow remains visible through the panel.
- **Gradient-painted shadows:** shadows take a uniform straight-alpha `Color`
  blended source-over in linear light.
- **Dithering:** translucent shadows blend via hardware `SrcOver` without
  reading the destination pixel; phase 3 omits shadow dithering to keep simple
  CPU/GPU parity, and slice 2 inspects dark-theme captures to check whether
  banding warrants frame-anchored coverage dithering in a follow-up.
- **Arbitrary path shadows or backdrop blur:** outside phase 3.
- **Tooltip shadows:** `Tooltip` (`help_panel`) keeps its strict
  `surface ∩ window` clip (`runtime/tree.rs:2197`) so oversized help never
  paints over its anchor; tooltips receive no shadow in phase 3.

## Public API

### `BoxShadow` (`pert-ui-runtime`, re-exported by `pert-ui`)

`BoxShadow` describes shadow geometry in logical pixels, separate from color,
matching `Painter::stroke_shape(rect, shape, width, color)` and
`Container::background` / `Container::background_role`:

```rust
// Proposal — not yet an available API.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    blur_radius: Length,
    offset: Point,
    spread: f32,
}
```

- `BoxShadow::new(blur_radius: Length) -> Self` (`const`, `#[must_use]`):
  zero offset, zero spread. `blur_radius == 0` produces a crisp unblurred
  shadow matching `DrawShape` edge rules.
- `BoxShadow::with_offset(self, offset: Point) -> Self` (`const`, `#[must_use]`):
  replaces the shadow offset in logical pixels (`+x` right, `+y` down; `Point`
  guarantees finite coordinates).
- `BoxShadow::with_spread(self, spread: f32) -> Result<Self, GeometryError>`
  (no extra `#[must_use]`, which would trip `clippy::double_must_use`):
  replaces the signed spread in logical pixels. Rejects non-finite values
  (`NaN`, `±inf`) with `GeometryError::NonFinite`; negative values contract the
  shadow box.
- Accessors (`const`, `#[must_use]`): `blur_radius(self) -> Length`,
  `offset(self) -> Point`, `spread(self) -> f32`.
- All fields stay private so future additions (such as an inset flag) remain
  possible without breaking field access.

### `Painter::shadow_shape`

Named in the `fill_shape` / `stroke_shape` / `draw_shape` family, infallible
like `fill_rect` and `draw_mask` (all arguments are already validated `Copy`
values and no resource allocation or interning occurs):

```rust
// Proposal — not yet an available API.
pub fn shadow_shape(
    &mut self,
    rect: Rect,
    shape: Shape,
    shadow: BoxShadow,
    color: Color,
)
```

- Records one `DrawCommand::DrawShadow` in component-local logical coordinates
  with the current explicit `Painter::with_clip` (`self.clip`).
- **No-op conditions:** if `color.alpha() == 0.0`, or if `rect` has zero area
  (`w == 0 || h == 0`), or if the spread-adjusted shadow box collapses to
  non-positive width or height (`w + 2 * spread <= 0 || h + 2 * spread <= 0`),
  records nothing.
- Records before the casting shape's fill in `Component::paint` so the shadow
  lies behind the component and its children.
- **Documented behavior on `Painter::shadow_shape`:**
  - An outer shadow extends outside the component's own `bounds` up to its
    ancestor clip (`inherited_clip`) intersected with any `Painter::with_clip`.
  - A parent `Container` clips children by default (`clips_children() == true`),
    so a child card's shadow is clipped at an enclosing `Container` or
    `ScrollArea` edge unless placed in a non-clipping layout (`Row`, `Column`,
    `Wrap`) with room around it.
  - Shadows draw in ordinary paint order, so a later sibling's shadow paints
    over an earlier sibling (a stack of cards that must not shadow each other's
    faces draws all shadows before all faces, as `ToastStack` does).
  - Presentation culling follows the existing contract: a component whose own
    `bounds` leaves its clipping ancestor suspends presentation and casts no
    shadow back across the clip boundary.
  - Component captures crop to the component's `border_box`
    (`capture.rs:265-268`), so an outer shadow outside `border_box` appears in
    window/region captures, not in a single-component capture.
  - Very large physical parameters or spans exceeding `PreparedShadow`'s
    65 536-pixel evaluation domain are refused by the renderer with
    `ShapePrepareError::OutOfRange`, matching `PreparedShape`.

### `Container` builders

```rust
// Proposal — not yet an available API.
pub fn shadow(mut self, shadow: BoxShadow, color: Color) -> Self
// Slice 3 (if ColorRole::Shadow is approved):
pub fn shadow_role(mut self, shadow: BoxShadow, role: ColorRole) -> Self
```

- Each call replaces any earlier shadow (or shadow role) on the container.
- `shadow` paints with the literal `color`; `shadow_role` (slice 3) resolves
  `role` via `painter.color(role)` during paint, subscribing to palette/mode
  changes without layout or redescription.
- Silhouette rule: matches `Container`'s existing background rule — rounded
  with `MetricRole::CornerRadius` when `border_role` is set, square
  (`Shape::RECTANGLE`) otherwise.
- `Container::reconcile` requests `Invalidation::Paint` when shadow geometry,
  literal color or shadow role changes.
- Inspection: `BoxModelInspection` stays unchanged (no inspection schema bump).

### `DrawCommand::DrawShadow`

```rust
// Proposal — not yet an available API.
#[non_exhaustive]
DrawShadow {
    /// Casting rectangle in window logical coordinates (before offset/spread).
    rect: Rect,
    /// Corner silhouette of the casting rectangle.
    shape: Shape,
    /// Shadow offset, blur radius and spread in window logical coordinates.
    shadow: BoxShadow,
    /// Straight-alpha linear RGBA shadow color.
    color: Color,
    /// Additional window-coordinate clipping rectangle.
    clip: Option<Rect>,
}
```

- `VectorRasterizer::prepare` / `DisplayList::rasterized` passes `DrawShadow`
  through unchanged (`other => other`, `vector_scene.rs:568`), exactly as it
  passes `DrawShape` through. Backends prepare it with `PreparedShadow::new`
  and evaluate `PreparedShadow::coverage`.
- Any backend that does not handle `DrawShadow` reports an unsupported-command
  error; it never silently drops it.

### `LimitError::ShadowRecords`

Added to `LimitError` (`crates/pert-ui-runtime/src/render_limits.rs`):

```rust
// Proposal — not yet an available API.
ShadowRecords {
    /// Record bytes the scene's shadows need.
    bytes: u64,
    /// The device's maximum storage buffer binding size in bytes.
    max: u64,
}
```

Note: `LimitError` derives `Serialize`/`Deserialize` under `serde`, so the
`api/` `serde.txt` listings update alongside the default listings. `DisplayList`
and `Palette` have no serde schema.

### `ColorRole::Shadow` (slice 3, pending maintainer approval)

- Added to `ColorRole` (`crates/pert-ui-runtime/src/runtime/theme.rs`),
  occupying bit 58 of the 64-bit dependency mask (currently 58 roles used).
- Seed class in `runtime/theme/seed.rs`: `Class::Fixed` (like `ColorRole::Scrim`,
  `seed.rs:39`), so seeded accent palettes keep neutral shadows.
- Initial built-in linear-RGBA values (visual tuning confirmed on light and
  dark gallery captures):
  - `ThemeMode::Dark`: `Color::new(0.0, 0.0, 0.0, 0.55)`
  - `ThemeMode::Light`: `Color::new(0.0, 0.0, 0.0, 0.25)`
- Setting `ColorRole::Shadow` to `Color::TRANSPARENT` disables built-in surface
  shadows with zero recorded draw commands.

## Clipping and scene composition

### The clipping problem in today's runtime

In `crates/pert-ui-runtime/src/runtime/tree.rs:2000-2006`:

```rust
let inherited_clip = clip;
let clip = clip.intersection(bounds);
let children_clip = if entry.component.clips_children() {
    clip
} else {
    inherited_clip
};
```

Today, `runtime/compose.rs:203` clips every command recorded by a component
against `entry.node.clip` (`inherited_clip ∩ bounds`). For an outer shadow
recorded by the casting component itself, clipping to `bounds` would remove the
entire outer shadow.

### Resolution: `inherited_clip` for `DrawShadow`

1. **`Node` and `Staged`** (`runtime/tree.rs`) additionally store
   `inherited_clip: Cell<Option<Rect>>` alongside `clip` and `children_clip`,
   including in the leaf shortcut (`tree.rs:2028`) and `commit`
   (`tree.rs:2328-2391`).
2. **`arrange_node` early-out** (`runtime/tree.rs:2013-2019`) also checks
   `entry.node.inherited_clip.get() == Some(inherited_clip)`. Whenever a layout
   pass runs (`layout_pending` is set alongside `scene_dirty` by the trigger),
   `commit` updates `entry.node.inherited_clip` without marking `paint_dirty`
   (matching `clip` and `children_clip`), so retained local drawing commands
   are reused and re-composed against the updated clip. Because this adds an
   early-out condition on clipping containers during resize, slice 1/2 re-runs
   the J1 resize measurement to verify no regression.
3. **Composition** (`runtime/compose.rs:221-403`):
   - All existing commands (`FillRect`, `DrawMask`, `DrawImage`, `DrawVector`,
     `DrawShape`) keep clipping against `entry.node.clip` — zero behavior
     change.
   - `DrawCommand::DrawShadow` clips against `entry.node.inherited_clip`
     intersected with any explicit `local_clip` from `Painter::with_clip`.
   - Under a view transform (`entry.node.scale`), composition maps `rect` via
     `transform::map_rect(rect, origin, view)`, scales `shape` via
     `shape.scaled(view)?` (`Shape::scaled` at `shapes/prepare.rs:197` becomes
     `pub(crate)`), and scales `shadow`'s `offset`, `blur_radius` and `spread`
     by `view` (rejecting non-finite overflow with `GeometryError::NonFinite`).
   - **Clip culling:** composition omits the command if the effective clip is
     empty or if the shadow's conservative logical reach does not intersect the
     clip. For `blur_radius == 0.0`, the margin is `1.0` physical pixel; for
     `blur_radius > 0.0`, the margin uses the **effective** standard deviation
     `sigma = (blur_radius * viewport.scale() * 0.5).hypot(SIGMA_AA)` with
     `margin_px = (4.0 * sigma).ceil() + 1.0`, converted to logical pixels per
     axis with the viewport stretch factors (matching `ShapeGeometry::misses`
     at `shapes/prepare.rs:226-260`) so tiny positive blurs are never culled
     while still covering visible pixels.
4. **Presentation culling:** `ordered_tree` (`runtime/tree.rs:1503`, `drawn`
   check at `:1533`) continues to skip hidden or fully-clipped components
   (`entry.node.is_presented()`). If a shadowed component inside a `ScrollArea`
   scrolls completely outside the viewport, its shadow disappears in the frame
   the component stops being presented. This is an accepted tradeoff that
   preserves the visibility-suspension contract in `docs/contracts.md`.

### Surface clipping audit (for slice 3)

Verified against `runtime/tree.rs:2125-2218`, `windows.rs:754`,
`dialog.rs:521`, `quick_pick.rs:1164-1186, 1363-1367`,
`tool_windows/mod.rs:1448`:

| Surface | Current `inherited_clip` of frame | Shadow behavior |
|---|---|---|
| `Popover`, `Select`, `InlineSelect`, `MultiSelect`, `Menu`, `ContextMenu`, `Submenu` | `window` (`tree.rs:2163, 2215`) | Paints outside panel, clipped at window edge |
| `Dialog`, `AlertDialog`, `FileDialog`, modal `QuickPick` | `window` (`tree.rs:2132`, `dialog.rs:521`, `quick_pick.rs:1363`) | Paints over scrim, clipped at window edge |
| Non-modal `QuickPick` | `PickPanel` keeps default `clips_children() == true` (`runtime.rs:1734`) and places its sole child `transient_panel` at full size (`quick_pick.rs:1365-1366`), so `inherited_clip` would equal `bounds`! | Override `PickPanel::clips_children(&self) -> bool { false }`; `transient_panel` (`Container`) still clips its own content to `frame`, while inheriting `window` for its shadow |
| `ViewDialog` | `owner_bounds ∩ children_clip` (`tree.rs:2129-2134`) | Paints over view scrim, clipped to owner view |
| `ToastStack` (`Notification`) | `window` (`tree.rs:2146`) | Draw **all** visible toast shadows before drawing **all** toast cards so lower cards' shadows do not paint over upper cards |
| `FloatingWindow` (`WindowLayer`) | `WindowLayer` clip (`windows.rs:754` uses `cx.place`) | Paints over lower floating windows and workspace (when `self.decorated`) |
| `Toolbar` overflow | `window` (promoted `Popover`) | Paints outside overflow panel |
| Floating `ToolWindows` frame | Currently `cx.place_clipped(index, rect, rect)` (`tool_windows/mod.rs:1448`) | Change `:1448` to `cx.place(index, rect)` (the panel's own `bounds` and internal `place_clipped` already clip content); docked/overlay panels record no shadow |
| `Tooltip` (`help_panel`) | `surface.intersection(window)` (`tree.rs:2197`) | **No shadow in phase 3** — preserves never-paint-over-anchor clip |

## Mathematical contract and `PreparedShadow`

### Public types (`pert-ui-runtime`, re-exported by `pert-ui`)

Parallel to `PreparedShape` and `ShapeParameters` (`shapes/prepare.rs`),
reusing the existing public `Boundary` type:

```rust
// Proposal — not yet an available API.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowParameters {
    boundary: Boundary,
    sigma: f32,
}

impl ShadowParameters {
    /// Prepared shadow-box edges and corners, in physical pixels relative to
    /// the span's origin.
    #[must_use]
    pub const fn boundary(&self) -> Boundary;
    /// Effective Gaussian standard deviation in physical pixels; `0.0` for an
    /// unblurred shadow (`blur_radius == 0`).
    #[must_use]
    pub const fn sigma(&self) -> f32;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreparedShadow {
    span: [u32; 4],
    parameters: ShadowParameters,
    solid_box: Option<[u32; 4]>,
}

impl PreparedShadow {
    pub fn new(
        rect: Rect,
        shape: Shape,
        shadow: BoxShadow,
        clip: Option<Rect>,
        mapping: &FrameMapping,
    ) -> Result<Option<Self>, ShapePrepareError>;
    #[must_use]
    pub const fn span(&self) -> [u32; 4];
    #[must_use]
    pub const fn parameters(&self) -> ShadowParameters;
    #[must_use]
    pub const fn solid_box(&self) -> Option<[u32; 4]>;
    #[must_use]
    pub fn coverage(&self, x: u32, y: u32) -> f32;
}
```

### Preparation (`PreparedShadow::new`)

All preparation arithmetic runs in `f64`:

1. **Logical shadow box:**
   - `lx0 = rect.x + offset.x - spread`
   - `ly0 = rect.y + offset.y - spread`
   - `lx1 = rect.x + rect.w + offset.x + spread`
   - `ly1 = rect.y + rect.h + offset.y + spread`
   - If `!(lx1 > lx0 && ly1 > ly0)`, return `Ok(None)`.
2. **Physical mapping and snapping:**
   - `sigma_raw = blur_radius * mapping.scale * 0.5`.
   - **Unblurred mode (`blur_radius == 0.0`):**
     - Snap edges with `mapping.snap_x` / `mapping.snap_y`, matching
       `PreparedShape::rect` (`shapes/prepare.rs:1053-1058`), so a zero-blur
       shadow aligns pixel-for-pixel with `DrawShape`.
     - `sigma = 0.0`, span margin `m = 1.0` physical pixel.
   - **Blurred mode (`blur_radius > 0.0`):**
     - Map edges unsnapped (`lx0 * mapping.sx`, `ly0 * mapping.sy`, etc.) so
       moving a shadowed surface at fractional coordinates or scale does not
       jitter by whole pixels.
     - Effective standard deviation: `sigma = sigma_raw.hypot(SIGMA_AA)` with
       `SIGMA_AA = 0.35` physical pixels. Prevents aliasing at tiny positive
       blur radii while changing `blur_radius = 8` (`sigma = 4`) by `< 0.4%`.
     - Span margin: `m = (4.0 * sigma).ceil()` physical pixels.
     - **Why `4σ` instead of `3σ`:** pert-ui blends in linear light into an
       sRGB target (`12.92 * c` slope near zero). At `3σ`, a 1D Gaussian tail
       is `0.00135`, which for opaque white over black encodes to `4.5 / 255`
       (a visible hard box edge). At `4σ`, the tail is `0.0000317`, encoding to
       `0.10 / 255` even for an opaque white glow on pure black.
3. **Physical dimensions and corner adjustment under `spread`:**
   - `width = edges[2] - edges[0]`, `height = edges[3] - edges[1]`; if
     `!(width > 0.0 && height > 0.0)`, return `Ok(None)`.
   - `spread_px = spread * mapping.scale`.
   - For each corner `i` in `[TopLeft, TopRight, BottomRight, BottomLeft]`:
     - `Square` or `size == 0`: `0.0` (square corners stay square under
       positive spread; note that unlike CSS Backgrounds Level 3's cubic easing
       for small `r < |spread|`, this linear rule is monotone and simple, with a
       discontinuity only between `r = 0` and `r = ε` under positive spread).
     - `Round(r)` (`r > 0`): `(r * mapping.scale + spread_px).max(0.0)`.
     - `Cut(c)` (`c > 0`): `(c * mapping.scale + (2.0 - SQRT_2) * spread_px).max(0.0)`
       (exact parallel offset of a 45° chamfer, matching `PreparedShape::rect`
       at `shapes/prepare.rs:1095`).
   - Apply CSS proportional overlap scaling across all four sides, identical to
     `PreparedShape::rect` (`shapes/prepare.rs:1069-1079`). Corners that shrink
     to `0.0` become `CornerKind::Square`.
4. **Span and far-edge clamping:**
   - `Span::new([floor(edges[0] - m), floor(edges[1] - m), ceil(edges[2] + m), ceil(edges[3] + m)], clip, mapping)?`.
   - Return `Ok(None)` if empty; `Err(ShapePrepareError::OutOfRange)` if the
     span exceeds `DOMAIN` (`65536.0`).
   - Relative to `(span.x0, span.y0)`: clamp any far edge beyond
     `clamp_margin = max_corner_size + m + 2.0` outside the span. Verify all
     narrowed `f32` edges, corner sizes, `sigma`, and `span.reach(...)` stay
     within `DOMAIN`; otherwise return `Err(ShapePrepareError::OutOfRange)`.
5. **`solid_box` (both `sigma == 0` and `sigma > 0`):**
   - Let `r_top = max(size_tl, size_tr)` and `r_bot = max(size_bl, size_br)`
     (adding `+ 1.0` to any cut corner's reach when `sigma == 0`, matching
     `PreparedShape::solid_box` at `shapes/prepare.rs:1364-1371`).
   - Define the conservative interior box in span-local coordinates:
     - When `sigma == 0.0`:
       - `left = ceil(edges[0])`, `right = floor(edges[2])` (edges are snapped
         whole pixels, so every pixel center inside `[edges[0], edges[2]]` has
         distance `≤ -0.5` from straight vertical edges),
       - `top = ceil(edges[1] + r_top)`, `bottom = floor(edges[3] - r_bot)`
         (strictly clear of all four corners, round or cut).
     - When `sigma > 0.0`:
       - `left = ceil(edges[0] + m)`, `right = floor(edges[2] - m)`,
       - `top = ceil(edges[1] + r_top + m)`, `bottom = floor(edges[3] - r_bot - m)`.
     - Clamp `[left, top, right, bottom]` to the span; return `Some(...)` when
       `right > left && bottom > top`, else `None`.
   - **Correctness proof for every corner kind (`Square`, `Round`, `Cut`):**
     For any pixel center `p` inside this box when `sigma > 0`:
     - `p.y - m ≥ edges[1] + r_top` and `p.y + m ≤ edges[3] - r_bot`, so both
       the top and bottom corner bands lie completely outside `[p.y - 4σ, p.y + 4σ]`
       regardless of whether corners are `Round` or `Cut`!
     - `p.x - m ≥ edges[0]` and `p.x + m ≤ edges[2]`, so all four straight
       edges are at least `4σ` away (`erf_interval ≥ 1 - 6.3e-5` per axis,
       product `≥ 0.99987`, which rounds to `255/255`).
   - **Reference agreement:** `PreparedShadow::coverage(x, y)` checks whether
     `(x, y)` lies inside `self.solid_box` and returns exactly `1.0` there, so
     the reference and the fill-quad fast path agree bit-for-bit.

### Per-pixel coverage formula (`PreparedShadow::coverage`, mirrored in `shadows.wgsl`)

Evaluated in `f32` at pixel center `p = (x as f32 + 0.5 - span.x0, y as f32 + 0.5 - span.y0)`:

- **Interior fast path:** if `(x, y)` lies inside `solid_box`, return `1.0`.
- **Case 1: `sigma == 0.0` (unblurred):**
  Exact `ramp(boundary(p, edges, sizes, kinds))` — identical to
  `PreparedShape::coverage` for a filled rectangle with no border.
- **Case 2: `sigma > 0.0` (blurred):**
  2D Gaussian convolution decomposed into vertical bands over
  `[y0, y1] ∩ [p.y - 4σ, p.y + 4σ]`. Let `r_top = max(r_tl, r_tr)`,
  `r_bot = max(r_bl, r_br)`, `mid_lo = y0 + r_top`, `mid_hi = y1 - r_bot`, and
  `m = 4.0 * sigma`:
  - **When `mid_lo < mid_hi` (normal case):**
    1. Top corner band `[y0, mid_lo]` (only if `r_top > 0.0`).
    2. Flat middle band `[mid_lo, mid_hi]`: exact closed-form product
       `gauss_interval(p.y, mid_lo, mid_hi, σ) * gauss_interval(p.x, x0, x1, σ)`.
    3. Bottom corner band `[mid_hi, y1]` (only if `r_bot > 0.0`).
  - **When `mid_lo >= mid_hi` (opposite-diagonal large corners overlap in `y`):**
    One combined band `[y0, y1]` with both top and bottom corners active.
  - **Band evaluation with x-gating** on a corner band `[lo, hi]`:
    - Clip vertically: `a = max(lo, p.y - m)`, `b = min(hi, p.y + m)`. If
      `b <= a`, contribute `0.0`.
    - Let `left_r` be the max corner size on the left of active end(s) in this
      band, and `right_r` on the right.
    - **x-gating fast path:** if `!(left_r > 0.0 && p.x < x0 + left_r + m)`
      AND `!(right_r > 0.0 && p.x > x1 - right_r - m)`, every horizontal corner
      inset in this band is more than `4σ` away from `p.x`, so the band
      collapses to the exact closed-form product
      `gauss_interval(p.y, a, b, σ) * gauss_interval(p.x, x0, x1, σ)` with
      **zero** quadrature iterations.
    - Otherwise (only pixels within `4σ` of an actual curved/cut corner),
      evaluate **8-point Gauss-Legendre quadrature (`GL8`)** over `[a, b]`:
      ```text
      mid = 0.5 * (a + b),  half = 0.5 * (b - a)
      For i in 0..8:
          y = mid + half * GL8_X[i]
          xl = x0 + inset_left(y)
          xr = x1 - inset_right(y)
          if xr > xl:
              ex = 0.5 * (erf_f32((p.x - xl) * inv_sqrt2_sigma)
                        - erf_f32((p.x - xr) * inv_sqrt2_sigma))
              gy = exp(-0.5 * ((p.y - y) * inv_sigma)^2) * inv_sqrt2pi_sigma
              acc += GL8_W[i] * gy * ex
      band_coverage = acc * half
      ```
    - **Horizontal corner inset** for corner of size `r` and distance `d` from
      its top or bottom edge (`0 ≤ d < r`):
      - `Round`: `r - sqrt(max(0.0, d * (2.0 * r - d)))` (factored to prevent
        catastrophic cancellation and FMA divergence for large `r` / small `d`).
      - `Cut`: `r - d`.
      - `Square` or `d >= r`: `0.0`.
  - **Shared `erf_f32`:** Abramowitz & Stegun 7.1.26 (5-term rational
    polynomial × `exp(-x²)`, max error `1.5e-7`), identical in Rust and WGSL.
  - Final coverage clamped to `[0.0, 1.0]`.

### Verified accuracy (Python reference grid against 1500-sample integration)

Across `σ ∈ {0.35, 1.0, 4.0, 16.0}` and 64 `(px, py)` positions per case,
including x-gating and the factored round inset:

| Case (`100×100` box) | Max linear error | Max sRGB error: white glow on black | Max sRGB error: black shadow (`α = 0.55`) on white |
|---|---:|---:|---:|
| Symmetric round `r = 12` | `0.00107` | `0.29 / 255` | `0.11 / 255` |
| Symmetric cut `c = 20` | `0.00107` | `0.12 / 255` | `0.11 / 255` |
| Asymmetric mixed `[40R, 0, 24C, 10R]` | `0.01329` | `2.93 / 255` | `1.09 / 255` |
| Overlapping diagonal `[70R, 0, 70R, 0]` | `0.01121` | `1.41 / 255` | `0.98 / 255` |

The `0.013` peak occurs only at extreme `r / σ > 100` (`r = 40, σ = 0.35`,
i.e., a sub-pixel blur on a huge corner) due to the `√d` tangent at `y = y0`;
for ordinary radii (`r ≤ 12`) or `σ ≥ 1`, error is `≤ 0.29 / 255` in sRGB even
for the worst-case glow. Both CPU and GPU evaluate the same `GL8` formula, so
CPU/GPU parity does not depend on quadrature error.

### CPU/GPU parity tiers (against `docs/rendering-platform.md:184-240`)

- **`sigma == 0.0` (unblurred):** follows `DrawShape`'s exact / edge tiers
  (reusing `PreparedShape::PARITY_MARGIN` on edges).
- **`sigma > 0.0` (blurred):** every pixel inside the span is in the
  **tolerance tier** (at most ±1 per 8-bit channel between CPU and GPU; exact
  unchanged destination outside the span). `PreparedShadow` therefore defines
  no `PARITY_MARGIN` constant of its own.

## Renderer integration

### `pert-ui-cpu`
- Validates and prepares every `DrawCommand::DrawShadow` up front alongside
  `DrawShape` in `render_frame` (`crates/pert-ui-cpu/src/lib.rs:219-224`), so
  any `ShapePrepareError` refuses the frame before pixels are written.
- **Fast paths on CPU:**
  1. `solid_box` interior rows use the uniform-run blender (`coverage == 1.0`).
  2. For `sigma > 0.0`, precompute 1D `gx[x] = gauss_interval(px, x0, x1, σ)`
     across the span width once per shadow and `gy = gauss_interval(py, lo, hi, σ)`
     once per row: every pixel in the flat vertical region and every x-gated
     pixel in a corner band evaluates in a single `f32` multiply `gx[x] * gy`,
     bit-identical to `PreparedShadow::coverage`. Only pixels inside the four
     small corner boxes invoke `GL8`.
- **Slice 2 measurement:** measure CPU shadow render time on a 2×-scale dialog
  and gallery page in slice 2 before moving to slice 3.

### `pert-ui-wgpu`
- **Dedicated pipeline and shader (`shadows.wgsl`, `shadows.rs`):** leaves
  `shapes.wgsl` and `gradients.wgsl` completely unchanged (zero risk of
  regressing phase 1 shape performance / RENDER-05).
- **WGSL compatibility:** verify the pinned `naga` version accepts the `GL8`
  node table (unrolled helper call or function-scope array if naga rejects
  loop-indexed `const` arrays).
- **Compact record (`96` bytes = 6 × `vec4`, little-endian):**
  - `group 0`: `ndc: vec4<f32>` (drawn part of span in NDC)
  - `group 1`: `origin_sigma: vec4<f32>` (`span.x0`, `span.y0`, `sigma`, `0.0`)
  - `group 2`: `color: vec4<f32>` (premultiplied linear shadow RGBA)
  - `group 3`: `edges: vec4<f32>` (`x0`, `y0`, `x1`, `y1` relative to span origin)
  - `group 4`: `corners: vec4<f32>` (corner sizes clockwise from top-left)
  - `group 5`: `flags: vec4<u32>` (`corner_kinds` packed 2 bits/corner, `0`, `0`, `0`)
- **Storage buffer and limit:** dedicated storage buffer bounded by the
  device's `max_storage_buffer_binding_size`, reporting
  `LimitError::ShadowRecords { bytes, max }` before allocation/upload.
- **Retention & batching (`retained.rs`, `lib.rs`):**
  - `Source::Shadow` (counts shadow records, batched across consecutive
    shadows).
  - Unchanged `DrawShadow` slots retain their encoded shadow records and
    optional `SolidBox` fill quad across frames, exactly like `DrawShape`.
  - `SolidBox` interior (`area >= MIN_SOLID_BOX_PIXELS`) draws through the
    existing `Fill` pipeline with up to four perimeter strips in
    `Source::Shadow`.

## Built-in elevated surfaces (slice 3, pending maintainer approval)

If the maintainer approves reopening `ColorRole::Shadow` and adding default
shadows on elevated surfaces:

| Surface | Builder / site | Offset | Blur | Spread |
|---|---|---:|---:|---:|
| Popovers, menus, selects, multi-select, non-modal quick pick, toolbar overflow | `transient_panel` (`popover.rs:125`), `toolbar.rs:1182`, `PickPanel::clips_children` = `false` | `(0, 4)` | `12` | `0` |
| Toast cards | `ToastStack::paint` (`notifications.rs`, all shadows drawn before all cards) | `(0, 4)` | `12` | `0` |
| Dialogs, alert dialogs, file dialog, modal quick pick | `dialog.rs:391`, `quick_pick.rs:1170` | `(0, 8)` | `24` | `0` |
| Decorated `FloatingWindow` | `windows.rs:1215` | `(0, 8)` | `24` | `0` |
| Floating `ToolWindows` frame | `tool_windows/panel.rs` (only when floating, never docked/overlay) + `tool_windows/mod.rs:1448` `cx.place` | `(0, 8)` | `24` | `0` |
| `Tooltip` (`help_panel`) | Unchanged (no shadow; keeps `surface ∩ window` clip) | — | — | — |

## Delivery slices and verification

1. **Slice 1 — Core types, `PreparedShadow` and composition:**
   - `BoxShadow`, `DrawCommand::DrawShadow`, `Painter::shadow_shape`,
     `Container::shadow`, `PreparedShadow`, `ShadowParameters`,
     `LimitError::ShadowRecords`.
   - `Node::inherited_clip` propagation (including leaf shortcut and `commit`),
     `arrange_node` early-out check, `compose.rs` view-scale placement and
     effective-`σ` culling.
   - Unit tests: validation, spread corner scaling (round & cut), `4σ` seam
     check (white glow on black < 1/255 sRGB), exact square equality, zero-blur
     equality with `PreparedShape`, asymmetric/overlapping-diagonal corners,
     `solid_box` exact agreement for round and cut corners across `σ`,
     x-gating equivalence, `OutOfRange` rejection, `inherited_clip` vs
     `Painter::with_clip` vs hidden/fully-clipped culling.
   - Re-run J1 resize measurement to confirm `inherited_clip` early-out check
     adds no regression.
2. **Slice 2 — `pert-ui-cpu` and `pert-ui-wgpu` renderers, parity and measurements:**
   - CPU rendering with `solid_box` runs and 1D separable flat/x-gated tables;
     frame refusal before allocation on `ShapePrepareError`.
   - wgpu `shadows.wgsl` (verified against pinned `naga`), `shadows.rs`,
     `Source::Shadow`, retention, `LimitError::ShadowRecords`.
   - Headless CPU pixel tests (dark/light, opaque/translucent, fractional
     scales, view transforms, clipped spans, glow seam, dark-theme banding
     inspection) and native CPU/GPU parity corpus in
     `pert-ui-wgpu/src/cpu_parity.rs` run on hardware GPU.
   - Before/after timing measurements on both CPU (including 2× dialog) and GPU
     (confirming zero regression on non-shadow workloads and measuring shadow
     frame cost).
3. **Slice 3 (gated on maintainer decision) — `ColorRole::Shadow`, `Container::shadow_role`, built-in surfaces & gallery:**
   - `ColorRole::Shadow`, `Container::shadow_role`, `PickPanel::clips_children`,
     `ToolWindows` floating `cx.place`, default shadows on built-in elevated
     surfaces, gallery demonstration, visual acceptance in light/dark themes,
     rustdoc + doctests, `docs/rendering-platform.md`, `docs/contracts.md`,
     `CHANGELOG.md`, `api/` listings (default and `serde`), full workspace gate,
     API listing gate, native checks on Linux (recording Windows/macOS as
     missing), and independent implementation review.

## Decisions asked of the maintainer

1. **Approve Slices 1–2 as specified** (`BoxShadow` geometry separate from
   `Color`, `Painter::shadow_shape`, `Container::shadow`, `DrawCommand::DrawShadow`,
   `PreparedShadow` with `GL8` + x-gating, dedicated `shadows.wgsl`, no
   interior cutout).
2. **Slice 3 (`ColorRole::Shadow` + default shadows on built-in elevated
   surfaces):** reopen the 2026-12-07 elevation-role deferral in
   [layout-consistency.md](../layout-consistency.md#settled-2026-12-07) and
   include slice 3 in phase 3, or land slices 1–2 first and evaluate shadows in
   the gallery before enabling defaults everywhere?
3. **Method name:** `Painter::shadow_shape` (matching `fill_shape` /
   `stroke_shape` / `draw_shape`) or `Painter::box_shadow`?

## Review record

- **2026-12-07, revision 1:** independent read-only review by Claude CLI
  (`--tools Read,Grep,Glob --permission-mode plan`). Found 1 blocker, 7 major
  issues, and 13 minor/nit items; every finding was verified against the cited
  code and numerics and addressed in revision 2:
  - *Blocker (`solid_box` for blurred round/cut corners):* fixed by excluding
    `r_top + m` and `r_bot + m` vertically (and `m` horizontally) for every
    `σ > 0`, and having `PreparedShadow::coverage` return `1.0` inside
    `solid_box` so reference and fill quad agree bit-for-bit.
  - *Major 1 (non-modal `QuickPick` clipped by `PickPanel`):* added
    `PickPanel::clips_children() -> false` to the surface audit and slice 3.
  - *Major 2 (`ColorRole::Shadow` vs `layout-consistency.md:543`):* made slice 3
    an explicit maintainer decision instead of treating it as already decided.
  - *Major 3 (popping when caster scrolls out):* kept existing visibility
    suspension and documented explicitly.
  - *Major 4 (quadrature cost):* added x-gating on corner bands, 1D separable
    CPU table fast path, and moved CPU/GPU measurements to slice 2.
  - *Major 5 (`ShadowParameters` & `PARITY_MARGIN`):* fully defined
    `ShadowParameters` reusing `Boundary`, dropped `PARITY_MARGIN` on blurred
    shadows, and mapped tiers explicitly to `docs/rendering-platform.md:184-240`.
  - *Major 6 (cancellation in round inset):* factored to `d * (2r - d)`.
  - *Major 7 (culling with tiny positive blur):* culling now uses effective
    `σ = hypot(σ_raw, 0.35)` plus 1 physical pixel.
  - *Minors:* corrected `tree.rs:1503` citation, clarified `commit`/`scene_dirty`
    and leaf shortcut, added J1 resize recheck, ran extended error grid in sRGB
    steps, made `Painter::shadow_shape` infallible, removed `#[must_use]` on
    `Result`-returning `with_spread`, noted `pub(crate)` on `Shape::scaled`,
    noted `LimitError` serde API listing impact, added toast shadow ordering
    and docked tool-window exclusion, added `naga` check note, and documented
    container clipping, sibling paint order, and component capture crop behavior.
- *Unchecked by reviewer:* `retained.rs` and `shapes.rs` were not opened by
  Claude during the static review; those integrations will be verified in the
  slice 2 implementation review.
