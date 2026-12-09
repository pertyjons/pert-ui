# Phase 4 proposal: rounded clips and group opacity

Status: **done on Linux (2026-12-09, merged to `main` in `d9153d4`).** All
slices (1–3) are implemented and verified against Intel UHD Graphics 770 on
Vulkan; optional slice 2 release-timing measurements were waived by the
maintainer on 2026-12-09, and Windows/macOS native parity evidence is tracked in
[TODO.md](../../TODO.md). Created for phase 4
(candidate G1) of [rendering-capabilities.md](../rendering-capabilities.md),
which the maintainer decided on 2026-11-06 to follow phase 3 (analytic box
shadows, done 2026-12-07). Line references below are to `main` at `0c8fc92`
(0.3.155) when this specification was written.

*Coordination with phase 2 completion:* both this spec and
[gradient-completion-spec.md](gradient-completion-spec.md) modify the
`@group(1)` gradient bind group layout (`gradient-completion-spec.md` shares
`@group(1)` across shapes, masks, text masks, and stroke composites; this spec
adds `@group(1) @binding(2)` for `layer_offset`). Landing phase 2 slices 1–2
first lets this spec add `layer_offset` once across all gradient pipelines; if
this spec lands first, phase 2's new gradient pipelines adopt the 3-binding
`@group(1)` layout.

## Goal

Custom components and built-in panels can clip their content and descendants to
any rectangular [`Shape`] (round, cut, or per-corner mixed silhouettes, with
optional inward border inset) and composite any subtree or drawing group with
isolated group opacity — eliminating alpha-conflation edge halos across
multi-command groups inside one clip layer, leaving the non-layer fast paths
(`rectangles.wgsl`, `shapes.wgsl` solid pipeline, `shadows.wgsl`, `masks.wgsl`,
`text_masks.wgsl`, `images.wgsl`, `strokes.wgsl`, `stroke_composite.wgsl`)
untouched, and preserving deterministic CPU/GPU parity in linear light.

## Scope and non-goals

In scope for phase 4 (slices 1–2, primitives, composition, and renderers):

- Validated `Opacity` newtype (`0.0..=1.0`, finite, normalized `-0.0 -> 0.0`)
  with leaf error `OpacityError` converted into `RuntimeError`, `DrawError`,
  `WindowError`, `WorkspaceError`, and `AppError`.
- `LayerClip` describing a shaped clip silhouette (`rect`, `shape`, optional
  `inset`) prepared through the existing `PreparedShape`
  (`ShapeGeometry::Rect` / `ShapeGeometry::InsetRect`) contract so shaped clips
  match `DrawShape` outer and inner borders pixel for pixel at every scale and
  zoom.
- Public `DrawCommand::PushLayer` and `DrawCommand::PopLayer`,
  `Painter::with_shape_clip`, `Painter::with_opacity`,
  `Painter::clip_children_shape`, `Component::opacity`,
  `Container::{clip_shape,opacity,opacity_signal}`, `DrawError::InvalidLayer`,
  and typed limits `LimitError::{LayerDepth,LayerBudget,LayerRecords}`.
- Sound physical-pixel corner-intersection elision in scene composition so a
  rounded clip whose descendants stay strictly clear of all four corner
  exclusion regions emits no layer.
- Unified isolated-layer execution in both `pert-ui-cpu` (band-striped layer
  buffers so CPU peak memory never approaches `FrameImage::MAX_BYTES` and stays
  cache-resident) and `pert-ui-wgpu` (depth-stratified, content-tight,
  non-PoT sRGB layer atlases rendered in post-order so the root surface pass
  is never split or reloaded).
- Full CPU/GPU parity corpus and before/after CPU and GPU measurements on both
  non-layer baselines (verifying zero regression), scrolling elision toggles,
  and layer-heavy scenes (measuring J2 CPU impact).

Gated on explicit maintainer decisions (slice 3):

- Automatic rounded child clipping on built-in bordered `Container`s (including
  `Container::transient_panel`), decorated `FloatingWindow`s (including their
  hovered title overlay), and floating `ToolWindows` frames.
- Default translucent group opacity on drag previews (`PreviewRoot`,
  `runtime/drag.rs:47`), e.g. `0.85`.
- Whether `BoxModelInspection` adds an optional `opacity` field (bumping
  `InspectionSnapshot::SCHEMA_VERSION`) or remains unchanged.

Out of scope for phase 4 (deferred to later work):

- **Arbitrary path clips** (non-rectangular vector clips): require a coverage
  mask or stencil path; outside G1.
- **Backdrop blur / non-isolated blend modes** (`Mix` / Porter-Duff beyond
  `SrcOver`): require reading parent pixels and splitting the parent pass;
  outside G1.
- **Inset box shadows:** deferred from phase 3
  ([shadow-spec.md](shadow-spec.md)) to revisit after rounded clips; can be
  specified separately on top of `LayerClip` once phase 4 lands.
- **Affine transforms / rotation (G2):** remains deferred.
- **Hit-test reshaping:** rounded clips affect painting only, matching `Shape`'s
  existing contract (`shapes/prepare.rs:126`); see
  [Hit testing and capture](#hit-testing-and-capture).

## Architecture comparison (Phase 0 alternatives)

[phase0-report.md](phase0-report.md) (line 635) sketched G1's display-list
change as *"A clip shape on commands; layer push/pop"*, with only group opacity
requiring an offscreen layer. This specification instead unifies shaped clips
and group opacity into `DrawCommand::PushLayer` / `PopLayer` in the display
list, after evaluating three implementation options:

| Option | Memory & CPU cost (J2) | Shaders & pipelines | Edge conflation & nesting |
|---|---|---|---|
| **A. Per-command analytic clip in shaders + offscreen layers for opacity only** | Zero offscreen memory and zero CPU layer buffers for `opacity == 1.0` clips. | Requires threading a clip-stack storage buffer into every primitive shader (`rectangles`, `shapes`, `gradients`, `shadows`, `masks`, `text_masks`, `images`, `stroke_composite`) or duplicating every pipeline into clipped variants (~20+ pipelines). | Overlapping opaque commands at a rounded corner conflate (25% backdrop bleed at half coverage), contradicting the single-silhouette model in `docs/rendering-platform.md:53-54`. |
| **B. Unified isolated offscreen layers (`PushLayer`/`PopLayer`) with content-tight non-PoT sizing, CPU band striping, and corner elision (chosen)** | Zero cost when elided or unused. Non-elided clips allocate only `bounds ∩ content_bounds` (capped at `frame_extent`, rounded to 64 px — never power-of-two). CPU band striping caps stack memory to ≤ 1 MiB/depth even at 4K and keeps rows in L2/L3 cache. | Adds one `layer_composite.wgsl` pipeline and one `layer_offset` dynamic uniform in `gradients.wgsl`; leaves all non-layer shaders untouched. | Zero conflation across multi-command groups inside a layer (`with_shape_clip`, sibling children, nested clips). Arbitrary nesting up to `MAX_LAYER_DEPTH` works identically on CPU and GPU. |
| **C. Corner-only offscreen tiles for `opacity == 1.0` rounded clips** | Minimal VRAM/fill-rate for huge panels (only 4 `r×r` corner tiles). | Splits every inner draw into interior scissor strips + 4 corner tile draws; multiplies draw calls and complicates nested clips. | Same public `PushLayer`/`PopLayer` `DisplayList` contract as B; can be added later as a purely internal renderer optimization if slice 2 measurements show full-layer fill-rate or J2 CPU cost is too high. |

**Why B is chosen for the public contract:** `PushLayer`/`PopLayer` is a small,
orthogonal `DisplayList` addition that preserves exact single-silhouette
compositing inside groups and leaves room for renderer-internal optimizations
(such as corner-only tiling for `opacity == 1.0`) without changing the public
API. Slice 2 explicitly measures both GPU and CPU (J2 exposure) costs on
rounded-card and nested-layer workloads before slice 3 enables automatic clips
on built-in surfaces.

## Public API

### `Opacity` and `OpacityError` (`pert-ui-runtime`, re-exported by `pert-ui`)

Validated group opacity in `0.0..=1.0`, following the same invariant pattern as
`Length` (`containers.rs:12-13`) and `NormalizedValue`
(`pert-ui-core/src/normalized.rs:47-74`):

```rust
// Proposal — not yet an available API.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Opacity(f32); // stored with -0.0 normalized to +0.0; finite in 0.0..=1.0

// Manual impls matching `NormalizedValue` (f32 does not derive Eq/Ord/Hash):
// - impl Eq for Opacity {}
// - impl PartialOrd for Opacity { ... self.cmp(other) ... }
// - impl Ord for Opacity { ... self.0.total_cmp(&other.0) ... }
// - impl Hash for Opacity { ... self.0.to_bits().hash(state) ... }

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum OpacityError {
    /// The opacity was NaN or infinite.
    #[error("opacity must be finite")]
    NonFinite,
    /// The opacity was finite but outside 0.0..=1.0.
    #[error("opacity must be within 0.0..=1.0")]
    OutOfRange,
}
```

- Constants: `Opacity::OPAQUE` (`1.0`), `Opacity::TRANSPARENT` (`0.0`).
- `Opacity::new(value: f32) -> Result<Self, OpacityError>`: checks finiteness
  first, then `(0.0..=1.0).contains(&value)`, normalizing `-0.0` to `0.0`.
  No extra `#[must_use]` on `new` (avoiding `clippy::double_must_use`).
- `TryFrom<f32> for Opacity` (delegates to `Opacity::new`) and
  `From<Opacity> for f32`.
- `Opacity::get(self) -> f32` (`const`, `#[must_use]`),
  `Opacity::is_opaque(self) -> bool` (`self.0 == 1.0`),
  `Opacity::is_transparent(self) -> bool` (`self.0 == 0.0`).
- `Default` for `Opacity` returns `Opacity::OPAQUE`.
- `OpacityError` is wrapped as `RuntimeError::Opacity(OpacityError)` and added
  to `leaf_conversions!` (`crates/pert-ui-runtime/src/error.rs:136-145`) and
  `crates/pert-ui/tests/foundation/app_error_conversions.rs`, so `?` converts
  `OpacityError` into `RuntimeError`, `DrawError`, `WindowError`,
  `WorkspaceError`, and `AppError`.

### `LayerClip` (`pert-ui-runtime`, re-exported by `pert-ui`)

Describes a shaped clip silhouette in logical coordinates (component-local when
recorded on `Painter`, window-space when composed into `DisplayList`):

```rust
// Proposal — not yet an available API.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct LayerClip {
    rect: Rect,
    shape: Shape,
    inset: Length,
}
```

- `LayerClip::new(rect: Rect, shape: Shape) -> Self` (`const`): zero inset.
- `LayerClip::with_inset(self, inset: Length) -> Self` (`const`): replaces the
  inward border inset. Clips to the inner boundary of a border `inset` wide on
  `(rect, shape)`, snapped by `ShapeGeometry::InsetRect`'s rule
  (`shapes/prepare.rs:911-915`) so it meets the inner edge of
  `stroke_shape(rect, shape, inset, ...)` pixel for pixel at every scale and
  zoom.
- Accessors (`const`, `#[must_use]`): `rect(self) -> Rect`,
  `shape(self) -> Shape`, `inset(self) -> Length`.
- `LayerClip::as_geometry(self) -> ShapeGeometry`: returns
  `ShapeGeometry::InsetRect { rect: self.rect, shape: self.shape, inset: self.inset }`
  when `inset.get() > 0.0`, or
  `ShapeGeometry::Rect { rect: self.rect, shape: self.shape }` otherwise.
  External backends prepare a `LayerClip` directly with
  `PreparedShape::new(&clip.as_geometry(), None, Some(bounds), mapping)`.

### `DrawCommand::PushLayer` and `DrawCommand::PopLayer`

Added to `#[non_exhaustive] pub enum DrawCommand` (`drawing.rs:1200`):

```rust
// Proposal — not yet an available API.
#[non_exhaustive]
PushLayer {
    /// Clipped window logical bounds of the isolated layer buffer.
    /// Already intersected with ancestor rectangular clips and tight around
    /// the layer's visible content. Commands before the matching `PopLayer`
    /// are clipped to this rectangle.
    bounds: Rect,
    /// Optional shaped clip silhouette applied once when compositing the
    /// layer onto its parent. Its unclipped `rect` may extend past `bounds`
    /// when an ancestor rectangular clip or content tightening cropped the
    /// layer.
    clip: Option<LayerClip>,
    /// Uniform group opacity applied when compositing the layer onto its
    /// parent.
    opacity: Opacity,
},
#[non_exhaustive]
PopLayer,
```

- **Display-list invariants (validated up front by every renderer):**
  - Every `PushLayer` has a matching `PopLayer`, and no `PopLayer` appears
    without an open `PushLayer`. Malformed nesting is refused before drawing
    with `DrawError::InvalidLayer`.
  - Nesting depth must not exceed `DisplayList::MAX_LAYER_DEPTH` (`16`).
    Scene composition emits nested `PushLayer`/`PopLayer` commands without
    failing `Runtime::paint`, and both renderers refuse scenes exceeding
    `MAX_LAYER_DEPTH` up front with `LimitError::LayerDepth { depth, max }`
    (matching `ShapeRecords`, `ShadowRecords`, and `StrokeRecords`, which are
    all renderer limits rather than `DrawError`s).
  - `bounds` is finite and nonnegative (enforced by `Rect`); an empty `bounds`
    or `opacity.is_transparent()` inside a well-formed pair draws nothing and
    skips its enclosed commands cleanly (still validating command references
    and balanced nesting).
  - `VectorRasterizer::prepare` and `VectorRasterizer::prepare_fills`
    (`vector_scene.rs:346-577`) pass `PushLayer` and `PopLayer` through
    unchanged (`vector_scene.rs:571`).
  - Backends that do not support layers report an unsupported-command error;
    they never silently drop `PushLayer`/`PopLayer`.

### `Painter` methods (`drawing.rs`)

```rust
// Proposal — not yet an available API.
impl Painter {
    /// Records a drawing group clipped to a rectangular silhouette (`Round`,
    /// `Cut`, or mixed corners) in component-local logical coordinates.
    ///
    /// Restores the prior clip even if `draw` returns an error or panics.
    /// When `shape == Shape::RECTANGLE`, behaves identically to `with_clip`
    /// without opening a layer.
    pub fn with_shape_clip<T>(
        &mut self,
        rect: Rect,
        shape: Shape,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T;

    /// Records an isolated drawing group composited once with `opacity`.
    ///
    /// Restores layer state even if `draw` returns an error or panics. When
    /// `opacity.is_opaque()`, runs `draw` directly without opening a layer.
    /// When `opacity.is_transparent()`, runs `draw` (preserving validation
    /// errors and theme reads) and discards the group's recorded commands.
    pub fn with_opacity<T>(
        &mut self,
        opacity: Opacity,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T;

    /// Sets a shaped clip applied exclusively to this component's non-surface
    /// children during scene composition, in component-local logical
    /// coordinates.
    ///
    /// Call from `Component::paint`; calling from `Component::paint_foreground`
    /// has no effect because children have already been composed. Later calls
    /// in the same `paint` replace the earlier clip. All commands recorded by
    /// `Component::paint` draw before the child clip opens, and all commands
    /// recorded by `Component::paint_foreground` draw after the child clip
    /// closes. Has no effect when `Component::clips_children` returns `false`,
    /// or when `clip.shape() == Shape::RECTANGLE` and `clip.inset().get() == 0.0`.
    pub fn clip_children_shape(&mut self, clip: LayerClip);
}
```

- **New-way rationale (per AGENTS.md):**
  - `Painter::with_shape_clip` extends `Painter::with_clip` to shaped
    silhouettes (`Round`/`Cut`); `with_clip` stays the zero-layer rectangular
    default and cannot be retired because rectangular clips are the common,
    layer-free path.
  - `Painter::with_opacity` covers intra-component drawing groups;
    `Component::opacity` covers whole component subtrees (including children);
    `Container::opacity` and `Container::opacity_signal` expose literal and
    reactive opacity on `Container` without privileged paths, mirroring the
    established `Container::background_role` / `background_role_signal` pair
    (`containers.rs:254-295`).
- **Details of `Painter::with_shape_clip` and `Painter::with_opacity`:**
  - Inside `Painter::with_shape_clip(rect, shape, draw)`, `Painter` records a
    local layer marker with `LayerClip::new(rect, shape)` and intersects
    `self.clip` with `rect` for inner commands. During composition
    (`compose.rs`), `(rect, shape)` is mapped by `(origin, view)`,
    `clip_bounds = enclosing_clip ∩ placed_rect` is tightened to
    `clip_bounds ∩ content_bounds`, and the **same** sound physical-pixel
    corner-intersection elision check runs (omitting the layer when all inner
    commands stay strictly clear of the four corner exclusion boxes).
  - Inside `Painter::with_opacity`, the caller supplies no bounds: `Painter`
    records an internal placeholder `PushLayer` / `PopLayer`, and composition
    (`compose.rs`) sets `bounds` to the conservative bounding box of the
    composed inner commands intersected with the enclosing clip
    (`entry.node.clip`, or `entry.node.inherited_clip` if the group contains a
    `DrawShadow`).
  - If `draw` records no visible commands, composition omits the empty
    `PushLayer`/`PopLayer` pair.
  - If `draw` panics inside `with_shape_clip` or `with_opacity`, `catch_unwind`
    restores `self.clip` and rolls back the partial layer before resuming the
    unwind (matching `Painter::with_clip`, `drawing.rs:1958-1967`).

### `Component` trait and `Container` builders

- On `Component` (`runtime.rs`):
  ```rust
  // Proposal — not yet an available API.
  /// Isolated group opacity applied to this component, its foreground, and
  /// its non-surface descendants during scene composition. Defaults to
  /// `Opacity::OPAQUE` (no layer). Changing the value requires
  /// `Invalidation::Paint`; layout and hit testing are unaffected.
  fn opacity(&self) -> Opacity {
      Opacity::OPAQUE
  }
  ```
- On `Container` (`containers.rs`):
  - `pub fn clip_shape(mut self, shape: Shape) -> Self`: sets an explicit child
    clip silhouette in logical pixels, replacing any earlier `clip_shape`.
    `Shape::RECTANGLE` explicitly requests rectangular child clipping (also
    overriding the slice 3 automatic rounded clip on `border_role`).
  - `pub fn opacity(mut self, opacity: Opacity) -> Self`: sets literal group
    opacity for this container (shadow, background, child, and border together),
    replacing any earlier `opacity` or `opacity_signal`.
  - `pub fn opacity_signal(mut self, opacity: impl Into<ReadSignal<Opacity>>) -> Self`:
    follows a reactive `Opacity` signal, matching `Container::background_role_signal`
    (`containers.rs:286-295`). Signal writes invalidate paint/composition only
    (`read_paint`), never layout or child painting.
  - `Container::reconcile` requests `Invalidation::Paint` when `clip_shape`,
    literal `opacity`, or the `opacity_signal` identity changes (re-reading a
    replaced signal in `update`).

## Scene composition, elision, and bounds

### Component-tree visit order (`runtime/tree.rs` and `runtime/compose.rs`)

Today `ordered_tree` (`runtime/tree.rs:1533-1573`) omits `(serial, false)` and
`(serial, true)` whenever `!entry.node.is_presented()` while still descending
into children (e.g. a non-clipping wrapper with zero or clipped-out bounds),
and `compose.rs:196-205` returns early (`continue`) when `commands.is_empty()`
or `clip` is empty. That would skip layer markers for components that record no
drawing of their own — including `PreviewRoot` (`runtime/drag.rs:47-64`) and
non-clipping opacity wrappers.

**Resolution:**

1. In `ordered_tree` (`tree.rs:1521-1574`), keep the existing `(serial, false)`
   / `(serial, true)` pair whenever `drawn || !entry.component.opacity().is_opaque()`
   (a child clip applies only when `clips_children() == true`, in which case
   `!drawn` already means `children_clip` is empty and no child is presented).
2. In `compose.rs`:
   - Track a `transparent_depth: usize` counter and a `layer_stack` across the
     `composition_order()` loop, **before** the `commands.is_empty()` and
     `clip.is_empty()` early-outs!
   - When `entry.paint_dirty.get()` is true and `entry.node.is_presented()`,
     always run `Component::paint` and `paint_foreground` as today so
     `paint_dirty` clears and theme/metric subscriptions stay current, even
     inside an `Opacity::TRANSPARENT` ancestor.
   - Skip command placement **before** interning masks, images, vectors, or
     gradients into `scene` whenever `transparent_depth > 0` or an enclosing
     clip bounds is already empty (so skipped or dropped commands never bloat
     or fail the scene's resource tables).
3. **Component-level opacity (`opacity = entry.component.opacity()`):**
   - At `(serial, false)` (before emitting `entry.drawing[..entry.foreground]`):
     - If `opacity.is_transparent()`: increment `transparent_depth` and record
       a transparent marker.
     - Else if `!opacity.is_opaque()`: push a pending opacity marker
       `{ start_idx: scene.fills.len(), opacity, clip_limit }` on `layer_stack`
       (`clip_limit` starts from `entry.node.inherited_clip` when
       `!entry.component.clips_children()` or when a `DrawShadow` is emitted,
       otherwise `entry.node.clip`).
   - At `(serial, true)` (after emitting `entry.drawing[entry.foreground..]`):
     - If transparent marker: decrement `transparent_depth`.
     - Else if pending opacity marker: compute the tight conservative logical
       bounding box `content_bounds` of `scene.fills[start_idx..]`, intersected
       with `clip_limit` and the viewport. If `scene.fills[start_idx..]` is
       empty or `content_bounds.is_empty()`, emit nothing; otherwise splice
       `PushLayer { bounds: content_bounds, clip: None, opacity }` at
       `start_idx` and push `PopLayer`.
     - Because the opacity layer wraps `paint`, all non-surface children, and
       `paint_foreground`, the component's shadow, background, children, and
       border fade together as one unit. Promoted surfaces (`Popover`, `Menu`,
       `Dialog`, `Tooltip`) are already deferred in `ordered_tree`
       (`tree.rs:1565`) and stay naturally outside ancestor clip and opacity
       layers.
4. **Component-level shaped child clip (`entry.child_clip: Option<LayerClip>`):**
   - Stored on `Entry` alongside `entry.drawing` when `Component::paint` calls
     `painter.clip_children_shape(clip)`, retained across frames without
     re-running `paint` on pure translation or scroll.
   - Only active when `entry.component.clips_children()` is `true` and
     `clip.shape() != Shape::RECTANGLE || clip.inset().get() > 0.0`.
   - At `(serial, false)` **after** emitting `entry.drawing[..entry.foreground]`:
     - Map `entry.child_clip` by `(origin, view)` (`map_rect`, `shape.scaled`,
       `inset * view`).
     - Compute `clip_bounds = entry.node.children_clip ∩ placed_clip.rect`.
     - Push a pending child-clip marker
       `{ start_idx: scene.fills.len(), clip_bounds, placed_clip }`.
   - At `(serial, true)` **before** emitting `entry.drawing[entry.foreground..]`:
     - Pop the child-clip marker.
     - If `scene.fills[start_idx..]` is empty, emit nothing.
     - Compute the tight conservative logical bounding box `content_bounds` of
       `scene.fills[start_idx..]` and set
       `bounds = clip_bounds.intersection(content_bounds)` (so a clip layer
       never allocates pixels beyond the actual drawn child content!).
     - If `bounds.is_empty()`, drop `scene.fills[start_idx..]` and emit nothing.
     - Run the [sound physical-pixel corner elision check](#sound-corner-intersection-elision)
       below; if elided, emit no `PushLayer`/`PopLayer`.
     - Otherwise splice
       `PushLayer { bounds, clip: Some(placed_clip), opacity: Opacity::OPAQUE }`
       at `start_idx` and push `PopLayer`.
5. **Combining adjacent opacity + clip layers:**
   - If a component has both `opacity < 1.0` and a shaped child clip, and
     emitted no commands outside the child clip (no outer shadow, background,
     or foreground border), composition merges the two markers into **one**
     `PushLayer { bounds, clip: Some(placed_clip), opacity }`.

### Exact edge-conflation behavior of `Container`

With the single unambiguous rule above (all of `paint` outside child clip, all
of `paint_foreground` outside child clip, no privileged built-in paths):

- **Multi-command groups inside `Painter::with_shape_clip` and sibling children
  inside one child clip:** **zero** alpha conflation — all commands inside the
  layer composite at full coverage and the shaped clip applies once on
  `PopLayer`.
- **Bordered `Container` (`border_role.is_some()`):** `paint` draws shadow and
  `fill_shape(bounds, shape, bg)`, calls
  `painter.clip_children_shape(LayerClip::new(bounds, shape).with_inset(border_width))`,
  and `paint_foreground` draws `stroke_shape(bounds, shape, border_width, border)`.
  - Outer corner pixels (`c_o < 1, c_i = 0`): children have `c_i = 0` (zero
    child bleed past the border).
  - Straight sides: `InsetRect` snaps `inset` to whole physical pixels, so
    `c_i ∈ {0, 1}` (zero conflation along all four straight sides).
  - Curved inner-border corner pixels (`0 < c_i < 1`, ~4–8 pixels per corner):
    compositing `stroke_shape` (`1 - c_i`) over clipped child (`c_i`) over
    `fill_shape` (`bg`) blends `(1 - c_i) * c_i` (up to 25% at `c_i = 0.5`) of
    `bg` between border and child, matching the two-pass outer-edge tradeoff
    already documented in `docs/rendering-platform.md:61-65`.
- **Unbordered `Container` (`border_role.is_none()`, `clip_shape != RECTANGLE`):**
  - When `Container` has no background fill (the common full-bleed image/card
    wrapper), children draw inside the clip with **zero** edge conflation.
  - When an unbordered `Container` also sets a background fill and a full-bleed
    child touches the corners, `Container`'s `fill_shape` is outside the child
    clip (same two-pass corner tradeoff as above). A caller wanting single-pass
    zero-conflation over an explicit background + child either places the
    background on a child inside the clipping container or uses
    `Painter::with_shape_clip` directly.

### Sound corner-intersection elision

A shaped clip `placed_clip` is elided **only** when `PreparedShape::coverage(x, y).outer()`
is provably `1.0` for every physical pixel touched by every command in
`scene.fills[start_idx..]`:

1. Prepare `prepared = PreparedShape::new(&placed_clip.as_geometry(), None, Some(bounds), &mapping)?`
   in `compose.rs` (using `FrameMapping::new(extent.width(), extent.height(), viewport)`).
2. Let `span = prepared.span()` (`[span_x0, span_y0, span_x1, span_y1]`) and
   convert `prepared`'s span-relative outer `Boundary` edges into frame-space
   physical coordinates by adding `(span_x0, span_y0)`, giving
   `edges = [e_l, e_t, e_r, e_b]` and `sizes = [s_tl, s_tr, s_br, s_bl]`
   (already snapped and overlap-scaled, with `inset` already applied when
   `inset > 0`).
3. Define the four conservative physical corner exclusion boxes (matching
   `PreparedShape::solid_box` at `shapes/prepare.rs:1450-1465`, adding a `+ 1.0`
   physical-pixel margin for both `Round` and `Cut` to cover the half-pixel
   snapping shift on `Round` and the `1/√2 ≈ 0.707` px half-plane ramp on `Cut`):
   - Top-left: `[e_l, e_t, e_l + m_tl, e_t + m_tl]` where `m_i = ceil(s_i) + 1.0`
     if `s_i > 0.0`, else empty.
   - Top-right: `[e_r - m_tr, e_t, e_r, e_t + m_tr]`.
   - Bottom-right: `[e_r - m_br, e_b - m_br, e_r, e_b]`.
   - Bottom-left: `[e_l, e_b - m_bl, e_l + m_bl, e_b]`.
4. For each command in `scene.fills[start_idx..]`, compute its conservative
   physical bounding box `[px0, py0, px1, py1]` (rounding outward by `floor` /
   `ceil` in `f64`).
5. Elide the layer **if and only if** every command's physical box lies inside
   `[e_l, e_t, e_r, e_b]` AND is disjoint from all four corner exclusion boxes.
   (When `inset > 0`, any command reaching the inset border band outside
   `[e_l, e_t, e_r, e_b]` automatically fails the containment check and keeps
   the layer!)

### Conservative command bounding box helper (for content-tight bounds & elision)

- `FillRect`: `rect`
- `DrawMask` / `DrawImage`: `rect ∩ clip`
- `DrawShape`: `ShapeGeometry` conservative logical bounds
  (`shapes/prepare.rs:242-263`) `∩ clip`
- `DrawShadow`: conservative logical reach (`BoxShadow::misses` margin) `∩ clip`
- `DrawVector`: conservative local `Path` bounds (cached on `VectorGeometry` at
  construction, plus stroke half-width × miter limit for strokes) mapped by
  `(origin, scale)` and intersected with `clip`
- Nested `PushLayer`: `bounds`

### Hit testing and capture

- **Hit testing (`runtime/pointer.rs:5-38`):**
  - Rounded clips (`LayerClip`) and group opacity (`Opacity`) are **paint-only**
    contracts: they do not alter layout bounds, rectangular hit regions
    (`entry.node.clip.contains(point)`), focusability, or input admission.
  - This matches `Shape`'s existing contract (`shapes/prepare.rs:126`: *"The
    shape affects painting only; widgets retain their rectangular layout and
    hit bounds"*). Slice 3 updates `docs/rendering-platform.md:275` so its
    description of clipping reflects both rectangular and paint-only shaped
    clips.
  - A custom component that needs non-rectangular pointer hit testing
    implements `Component::hit_test(local)` as today.
  - An `Opacity::TRANSPARENT` component remains in the tree and retains its hit
    bounds unless hidden or disabled by the application.
- **Capture (`runtime/capture.rs`):**
  - Window, region, component, and path captures render the window's composed
    `DisplayList` through `pert-ui-cpu` or `pert-ui-wgpu::render_offscreen` and
    crop to the target's physical `border_box` (`capture.rs:265-268`).
  - Because `PushLayer`/`PopLayer` live in `DisplayList`, shaped clips and
    group opacity appear identically in all capture types.
  - Bayer gradient dithering inside layers uses exact frame pixel coordinates,
    so cropped captures remain identical to the corresponding window region.

## Mathematical contract and CPU/GPU parity

### Layer buffer format and compositing

1. **Physical span:**
   - Map `bounds` through `FrameMapping` and intersect with `[0, frame_w] × [0, frame_h]`:
     - When `clip` is `Some(layer_clip)`: prepare
       `prepared = PreparedShape::new(&layer_clip.as_geometry(), None, Some(bounds), mapping)?`.
       If `None`, the layer draws nothing. Its physical span is `prepared.span()`
       intersected with the outer snapped edges of `prepared` (coverage is
       `0.0` outside those snapped edges).
     - When `clip` is `None`: snap `bounds` using the half-open pixel-center
       rule matching `FillRect` (`pert-ui-cpu/src/lib.rs:602-606`):
       `x0 = ceil(left * sx - 0.5).clamp(0, frame_w)`,
       `x1 = ceil(right * sx - 0.5).clamp(0, frame_w)`, and similarly for
       `y0..y1`. If `x1 <= x0 || y1 <= y0`, the layer draws nothing.
   - A nested layer's physical span is further intersected with its enclosing
     layer's physical span.
2. **Buffer storage:**
   - Every layer renders into an **8-bit sRGB-encoded premultiplied RGBA**
     buffer of size `(x1 - x0) × (y1 - y0)` (matching the main frame target:
     `self.config.format` — `Rgba8UnormSrgb` or `Bgra8UnormSrgb` — on wgpu,
     and sRGB-encoded premultiplied RGBA8 on `pert-ui-cpu`).
   - Cleared to `[0, 0, 0, 0]` (transparent black) before drawing its enclosed
     commands.
   - Every existing primitive draws into the layer with its exact existing
     linear-light blending equation, storing quantized 8-bit sRGB premultiplied
     pixels after each command.
3. **Compositing onto the parent layer (on `PopLayer`):**
   - For each physical pixel `(x, y)` in `span`:
     - Read the layer's stored pixel as linear premultiplied RGBA
       `src = [r_lin, g_lin, b_lin, a]`.
     - Compute `clip_cov = prepared.coverage(x, y).outer()` if `clip.is_some()`,
       else `1.0`.
     - `factor = opacity.get() * clip_cov`.
     - Premultiplied composite source: `out_src = src * factor`.
     - Source-over blend `out_src` onto parent destination `dst` in linear light
       (`out = out_src + dst * (1.0 - out_src.a)`), storing sRGB-encoded
       premultiplied RGBA8.

### CPU/GPU parity tiers

- **Per-composite tier:** compositing one layer onto its parent adds at most
  **±1 step per channel** (standard tolerance tier) whenever:
  - `opacity < 1.0`,
  - the pixel is a shaped-clip edge pixel (within
    `PreparedShape::PARITY_MARGIN = 1/16` px), or
  - the layer pixel itself is translucent (`0 < src.a < 1`, such as antialiased
    text or a translucent fill inside the layer, which is quantized to 8-bit
    sRGB inside the layer and blended/stored a second time into the parent).
  An exact opaque layer pixel (`src.a == 1.0`) composited at `opacity == 1.0`
  with decided `clip_cov == 1.0` stays in the **exact (0-step)** tier.
- **Cumulative nesting bound:** matching `docs/rendering-platform.md:258-261`,
  each 8-bit layer composite can add its tier once, so a pixel inside `d`
  nested layers (`1 <= d <= MAX_LAYER_DEPTH`) has a cumulative parity bound of
  **`prior_tier + d` steps per channel** (verified in slice 2 across depths 1–4).
- **Outside the layer span:** zero change to parent pixels.
- **Snapped-edge and rebasing caveat on wgpu:** for `FillRect`, `DrawMask`,
  and `DrawImage` quads whose fractional edges fall within `1/256` px of a
  pixel center (`docs/rendering-platform.md:219-224`), re-encoding NDC for a
  different layer texture size can shift hardware rasterizer snapping across
  that center, and rebasing `DrawShape`/`DrawShadow` `ndc` against page size
  can differ in `f32` rounding from root `ndc`. Exact byte-for-byte elided vs
  non-elided equivalence holds strictly on `pert-ui-cpu`; on wgpu, elided vs
  non-elided comparison follows the documented tolerance/edge tiers (and
  keeps the existing snapped-edge exception for fractional-edge quads).

## Renderer integration

### `pert-ui-cpu` (band-striped layer buffers)

1. **Up-front validation (`render_frame`):**
   - Walk `scene.commands()` before allocating the root frame buffer:
     - Verify balanced `PushLayer`/`PopLayer` nesting (`DrawError::InvalidLayer`)
       and `depth <= DisplayList::MAX_LAYER_DEPTH` (`LimitError::LayerDepth`).
     - Prepare every `LayerClip` with `PreparedShape::new(...)` (reporting
       `ShapePrepareError::OutOfRange` before writing pixels).
     - Note: `FrameImage::MAX_BYTES` is **64 MiB** (`capture.rs:387-388`) and
       caps the root frame image. Layer scratch memory is accounted separately
       below and stays tiny via band striping.
2. **Band-striped execution (eliminates CPU memory blowup and improves L2 cache
   locality for J2):**
   - Define `CPU_LAYER_BAND_ROWS: usize = 64`.
   - For a layer whose height `h <= CPU_LAYER_BAND_ROWS`, allocate one buffer
     of `w × h × 4` bytes and execute its enclosed commands once (fast path for
     small cards, toasts, chips, drag previews).
   - For a layer with `h > CPU_LAYER_BAND_ROWS`, allocate one reusable band
     buffer of `w × CPU_LAYER_BAND_ROWS × 4` bytes (at most `4096 × 64 × 4 = 1 MiB`
     even for a full-screen 4K layer!) and iterate horizontal bands
     `band_y0 = y0, y0 + 64, ...`:
     - Clear the band buffer to `[0, 0, 0, 0]`.
     - Execute enclosed commands clipped vertically to `[band_y0, band_y1)` (each
       command's physical span is already known; commands outside the band are
       skipped in O(1); nested layers recursively run only their rows inside
       `[band_y0, band_y1)`).
     - Composite the band onto the parent `Frame` (with `solid_box` fast path:
       direct 4-byte copy when `opacity == 1.0 && stored[3] == 255`, skipping
       `[0, 0, 0, 0]` pixels).
   - **Peak CPU scratch memory:** even at maximum depth `16` on a full 4K frame
     (`3840×2160`), total stacked layer scratch buffers are at most
     `16 × 3840 × 64 × 4 ≈ 15 MiB` — well below `LimitError::LayerBudget`
     (64 MiB on CPU, excluding the root `FrameImage`), so ordinary UI scenes at
     any resolution cannot fail on CPU memory.
   - `Frame` holds `origin: [usize; 2]` (default `[0, 0]` for the root frame) so
     every command evaluates coverage, gradients, and Bayer dither at exact
     window physical coordinates `(x, y)` and writes to
     `((y - origin[1]) * self.width + (x - origin[0])) * 4`.

### `pert-ui-wgpu`

1. **Depth-stratified, content-tight, non-PoT layer atlas (`layers.rs`):**
   - **Zero cost when unused:** scenes with no `PushLayer` allocate zero atlas
     textures, zero layer records, and execute the exact existing single-pass
     `encode` path.
   - **Post-order DAG scheduling:** assign each layer its nesting depth
     `d ∈ 1..=MAX_LAYER_DEPTH` (depth 0 is the root surface). Because every
     layer is isolated, depth `d` only writes to depth-`d` page(s) and only
     reads from depth-`(d + 1)` page(s).
   - **Non-PoT, content-tight page sizing (fixes 1440p/4K memory blowup):**
     - Each layer is sized to its content-tight clipped span `(w, h)` (never
       larger than `frame_extent`).
     - Shelf-pack all layers at depth `d` into sRGB atlas page(s) of format
       `self.config.format` (`RENDER_ATTACHMENT | TEXTURE_BINDING`).
     - **Page dimensions are rounded up to a 64-pixel multiple, capped at
       `frame_extent` per axis** (never rounded up to power-of-two past
       `frame_extent`!). For a single full-window layer:
       - 1080p (`1920×1080`): `1920×1080×4 = 7.91 MiB`
       - 1440p (`2560×1440`): `2560×1440×4 = 14.06 MiB`
       - 4K (`3840×2160`): `3840×2160×4 = 31.64 MiB`
     - Retain allocated pages across frames when their size covers the needed
       depth extent (avoiding reallocation on small size changes, releasing
       excess pages on empty scenes or after shrink).
     - **Budget (`Renderer::LAYER_BUDGET`):** `256 MiB` (matching
       `ResourceKind::Image.scene_budget_bytes()`, `render_limits.rs:28`),
       checked before allocation and reporting
       `LimitError::LayerBudget { bytes, max }`. This admits **18 nested
       full-screen 1440p layers** (exceeding `MAX_LAYER_DEPTH = 16`) and **8
       nested full-screen 4K layers** simultaneously, while still bounding
       hostile/pathological scenes.
   - **Render pass order in `Renderer::encode`:**
     1. Stroke coverage passes (`self.atlas.encode`), unchanged.
     2. For `d` from `max_depth` down to `1`:
        - For each atlas page `p` at depth `d`: begin **one** render pass
          (`LoadOp::Clear(TRANSPARENT)`, `StoreOp::Store`).
        - For each layer `L` packed on page `p` at atlas origin `(ax, ay)` with
          frame span `[x0, y0, x1, y1]`:
          - `pass.set_scissor_rect(ax, ay, x1 - x0, y1 - y0)`.
          - Draw `L`'s batches with all primitives rebased to page coordinates.
     3. Root surface pass (depth `0`): **one** single render pass
        (`LoadOp::Clear(clear)`, `StoreOp::Store`), never split or reloaded.
2. **Exact coordinate rebasing for every primitive inside a shifted layer:**
   Let `shift = (ax - x0, ay - y0)` be the integer pixel offset from frame
   physical coordinates to atlas page coordinates, and `(page_w, page_h)` be
   the atlas page dimensions:
   - `FillRect`, `DrawMask`, `DrawImage`: vertex positions map
     `(frame_px + shift)` to page NDC `[-1, 1]`; UVs stay unchanged.
   - `DrawShape` (`shapes.wgsl:99`): `shape.origin.xy` shifts by `+shift` and
     `shape.ndc` maps to page NDC (`p = input.position.xy - shape.origin.xy`
     reconstructs the span-local pixel center; `shape.origin.xy` is an integer
     span origin, while `ndc` rounds against page dimensions).
   - `DrawShadow` (`shadows.wgsl:185`): `origin_sigma.xy` shifts by `+shift`
     and `ndc` maps to page NDC (same integer span-origin shift).
   - `DrawVector` strokes (`stroke_composite.wgsl:19`): `offset` shifts by
     `-shift` and vertex positions map to page NDC, so
     `vec2<i32>(input.position.xy) + vec2<i32>(input.offset)` reads the exact
     same texel in `strokes::Atlas`.
   - `Gradient` (`gradients.wgsl`, concatenated into the shapes module at
     `shapes.rs:267-270`, and into the phase-2 gradient mask/stroke modules):
     add a 16-byte dynamic-offset uniform buffer (`layer_offset: vec4<f32>`) at
     `@group(1) @binding(2)` (`has_dynamic_offset: true`, aligned to
     `min_uniform_buffer_offset_alignment`), and evaluate
     `let frame_pixel = input.position.xy - layer_offset.xy;` for both `t` and
     Bayer dither `vec2u(frame_pixel)`. Root draws bind dynamic offset `0`
     (`layer_offset = vec2f(0.0, 0.0)`). Exact integer subtraction recovers
     `(x + 0.5, y + 0.5)` bit-for-bit identically to root rendering.
   - Note: `shapes.wgsl`'s solid `fragment` entry point and `Shape` storage
     record layout are unchanged; only the `@group(1)` gradient layout gains
     binding 2 (`shapes.rs:323-328`, `lib.rs:683`).
3. **Layer composite pipeline (`layer_composite.wgsl`):**
   - Instanced quad per composited child layer, reading a compact 96-byte
     `LayerRecord` from a storage buffer (`@group(0) @binding(0)`, bounded by
     `LimitError::LayerRecords`) and the child depth's atlas page texture
     (`@group(1) @binding(0)`):
     - `ndc: vec4<f32>` (quad NDC in parent attachment)
     - `origin_opacity: vec4<f32>` (`span_origin_in_parent.xy`, `opacity`,
       `has_clip` flag)
     - `atlas_shift: vec4<f32>` (child-to-parent pixel shift:
       `[(ax_c - x0_c) - (ax_p - x0_p), (ay_c - y0_c) - (ay_p - y0_p), 0, 0]`,
       which simplifies to `[ax_c - x0_c, ay_c - y0_c, 0, 0]` when parent is
       the root surface where `ax_p = 0, x0_p = 0`)
     - `edges: vec4<f32>` (`PreparedShape` outer edges relative to span origin)
     - `corners: vec4<f32>` (`PreparedShape` corner sizes)
     - `flags: vec4<u32>` (`corner_kinds` 2 bits/corner, `0`, `0`, `0`)
   - Fragment stage:
     - `let texel = vec2<i32>(input.position.xy) + vec2<i32>(rec.atlas_shift.xy);`
     - `let src = textureLoad(atlas_page, texel, 0);` (hardware decodes sRGB
       and handles BGRA/RGBA swizzle; exact 1:1 read, no sampler needed).
     - `var factor = rec.origin_opacity.z;`
     - If `has_clip != 0`: multiply `factor` by
       `ramp(boundary(input.position.xy - rec.origin_opacity.xy, rec.edges, rec.corners, rec.flags.x))`.
     - Return `src * factor`, blended with
       `BlendState::PREMULTIPLIED_ALPHA_BLENDING`.
4. **Retention (`retained.rs`) and elision-toggle cost:**
   - Each command slot in `RetainedGeometry` additionally stores its target
     placement key `(target_side: [u32; 2], shift: [i32; 2])` (`(frame_side, [0, 0])`
     for root commands).
   - Non-layer scenes stay on the exact existing path with zero extra work.
   - Stationary layers reuse their encoded inner command slots across frames.
   - **Elision-toggle caveat:** because `retained.rs:98-101` is index-keyed
     (`retained.rs:372-379`), the single frame on which a `PushLayer`/`PopLayer`
     pair is inserted or removed (e.g. a scrolled item first entering a rounded
     corner, or an opacity transitioning between `1.0` and `< 1.0`) shifts
     subsequent command indices and re-encodes later slots on that transition
     frame (including strokes). Steady-state frames (continuously elided or
     continuously active) do not re-encode. Slice 2 measures a scrolling list
     crossing a rounded container's corners to verify whether that transition
     frame is negligible or warrants a keyed retention follow-up.

## Errors and limits

- `OpacityError::{NonFinite, OutOfRange}` wrapped in `RuntimeError::Opacity`.
- `DrawError::InvalidLayer`: unbalanced `PushLayer`/`PopLayer` in an external
  `DisplayList`.
- `LimitError` additions (`render_limits.rs`, also updating `api/` `serde.txt`):
  - `LayerDepth { depth: u32, max: u32 }` (when nesting exceeds
    `DisplayList::MAX_LAYER_DEPTH = 16`).
  - `LayerBudget { bytes: u64, max: u64 }` (when wgpu layer atlas pages exceed
    `Renderer::LAYER_BUDGET = 256 MiB`, or CPU stacked layer scratch buffers
    exceed `64 MiB`).
  - `LayerRecords { bytes: u64, max: u64 }` (when wgpu `LayerRecord` storage
    exceeds `max_storage_buffer_binding_size`).

## Delivery slices and verification

1. **Slice 1 — Core types, `DisplayList` layers, composition & sound elision:**
   - `Opacity` (with manual `Eq`/`Ord`/`Hash`), `OpacityError`,
     `leaf_conversions!`, `LayerClip` (`new`, `with_inset`, `inset`,
     `as_geometry`), `DrawCommand::{PushLayer,PopLayer}`,
     `Painter::{with_shape_clip,with_opacity,clip_children_shape}`,
     `Component::opacity`, `Container::{clip_shape,opacity,opacity_signal}`,
     `DrawError::InvalidLayer`, `LimitError::{LayerDepth,LayerBudget,LayerRecords}`.
   - Composition in `runtime/tree.rs` and `runtime/compose.rs`: visit-order
     retention for non-drawing / clipped-out opacity wrappers (including
     `PreviewRoot`), `Opacity::TRANSPARENT` skipping while keeping `paint_dirty`
     clean, content-tight bounds, sound physical-pixel corner elision (with
     `+ 1.0` physical-pixel margins for `Round` and `Cut`), adjacent
     opacity+clip merging, `ViewTransform` scaling, promoted-surface exclusion,
     and `VectorRasterizer` pass-through.
   - Unit tests: `Opacity` validation, `-0.0` normalization, and `Ord`/`Hash`;
     unbalanced `PushLayer`/`PopLayer` and `MAX_LAYER_DEPTH` rejection;
     panic/error safety in `with_shape_clip` and `with_opacity`; sound corner
     elision on `Round`, `Cut`, and `InsetRect` (including pixels 0.5 px past
     a round corner and 0.7 px past a cut corner proving no premature elision);
     non-drawing opacity wrapper (`clips_children() == false` with empty
     bounds); opacity+clip merging; promoted `Popover` escaping ancestor clip;
     `opacity_signal` paint-only invalidation; and `ViewTransform` scaling.
2. **Slice 2 — `pert-ui-cpu` and `pert-ui-wgpu` renderers, parity & measurements:**
   - `pert-ui-cpu`: band-striped `Frame` stack (`CPU_LAYER_BAND_ROWS = 64`)
     with `origin`, `solid_box` fast paths, up-front nesting/budget/shape
     validation.
   - `pert-ui-wgpu`: `layers.rs` depth-stratified, content-tight, 64-px-aligned
     non-PoT sRGB atlas, `layer_composite.wgsl` with exact child-to-parent
     `atlas_shift`, frame-space rebasing for fills/shapes/shadows/strokes/masks/images,
     dynamic `layer_offset` uniform in `gradients.wgsl`, retained
     target-placement keying, `LimitError::{LayerDepth,LayerBudget,LayerRecords}`.
   - Headless CPU pixel tests: overlapping opaque elements under 0.5 opacity
     (zero double-blending), rounded/cut/mixed/inset clips over images, text
     (`MaskBlend::Text`), gradients (frame-anchored Bayer dither matches
     non-layered rendering), strokes, and shadows; nested layers (depths 1–4);
     tall layers exercising multi-band striping (`height > 64`); fractional
     scales `1.0`, `1.25`, `2.0`; cropped component captures; `opacity == 0.0`
     and `opacity == 1.0` fast paths.
   - Native CPU/GPU parity corpus in `pert-ui-wgpu/src/cpu_parity.rs` run on
     hardware GPU (Vulkan on Linux), verifying single-layer and cumulative
     nested-layer (`prior_tier + d`) bounds.
   - Before/after timing and upload measurements:
     - Solid non-layer baselines (`mixer`, `diagram`, `cards` / RENDER-05):
       verify unchanged uploaded bytes and median render time within 5%.
     - Layer workloads: 20 rounded-clipped image cards, nested full-window
       opacity+clip at 1440p, moving translucent drag preview, and a scrolling
       list toggling corner elision (measuring both GPU and CPU / J2 impact).
3. **Slice 3 (gated on maintainer decisions) — Built-in surfaces, gallery & docs:**
   - Automatic rounded child clipping on bordered `Container`, decorated
     `FloatingWindow` (including hovered title overlay), and floating
     `ToolWindows` frames.
   - Optional default opacity (`0.85`) on `DragPreview` (`PreviewRoot`).
   - Optional `BoxModelInspection` update if approved.
   - Gallery demonstration (rounded clip over full-bleed images/rows, group
     opacity slider comparing isolated vs per-element alpha), rustdoc +
     doctests, `docs/rendering-platform.md` (including updating line 275 on
     rectangular vs shaped clipping), `docs/contracts.md`, `CHANGELOG.md`,
     `api/` listings (default and `serde`), full workspace gate, API listing
     gate, native checks on Linux (recording Windows/macOS as missing), and
     independent implementation review.

## Decisions asked of the maintainer

1. **Approve Slices 1–2 as specified** (`Opacity`, `LayerClip`,
   `DrawCommand::{PushLayer,PopLayer}`, unified isolated sRGB layers with
   content-tight non-PoT GPU atlases, 64-row CPU band striping, sound physical
   corner elision, and paint-only hit bounds).
2. **`Painter` method naming:** `Painter::with_shape_clip` (accurate for both
   `Round` and `Cut` corners, matching `fill_shape`/`stroke_shape`/`shadow_shape`)
   or `Painter::with_rounded_clip`?
3. **Slice 3 built-in rounded clips:** enable automatic rounded child clipping
   (with corner-intersection elision) on bordered `Container`, decorated
   `FloatingWindow`, and floating `ToolWindows` in slice 3?
4. **Slice 3 drag-preview opacity:** give `DragPreview` (`PreviewRoot`) a
   default group opacity (e.g. `0.85`), or keep it `1.0` unless styled by the
   caller?
5. **Inspection schema:** keep `BoxModelInspection` unchanged (no schema bump
   in phase 4), or add an optional `opacity` field and bump
   `InspectionSnapshot::SCHEMA_VERSION`?

## Review record

- **2026-12-09, revision 1:** independent read-only review by Claude CLI
  (`--tools Read,Grep,Glob --permission-mode plan`) against `main` at `0c8fc92`.
  Found 2 blockers, 7 major issues, 6 minor items, and 2 nits; every finding
  was verified against the cited sources and addressed in revision 2:
  - *C-B1 (Blocker — contradictory child-clip contract):* settled on one
    unambiguous rule (`clip_children_shape` clips non-surface children only;
    all of `paint` runs before and all of `paint_foreground` after), removed
    privileged-path / implicit split language and drafting remarks.
  - *C-B2 (Blocker — layer budget exhaustion at 1440p/4K & wrong `FrameImage::MAX_BYTES`):*
    replaced power-of-two GPU page sizing with content-tight 64-px-aligned
    non-PoT pages capped at `frame_extent` + 256 MiB GPU budget (17 full-screen
    1440p or 7 full-screen 4K nested layers); corrected `FrameImage::MAX_BYTES`
    to 64 MiB (`capture.rs:388`) and added 64-row CPU band striping (≤ 1 MiB
    per depth even at 4K).
  - *C-M1 (Major — missed composition markers for non-drawing / clipped-out
    opacity wrappers):* updated `ordered_tree` and `compose.rs` to keep layer
    entry/exit markers before `commands.is_empty()` / `clip.is_empty()`
    early-outs, covering `PreviewRoot` and non-clipping wrappers.
  - *C-M2 (Major — unsound corner elision margins):* moved elision to physical
    pixels using `PreparedShape` with `+ 1.0` physical-pixel margins for both
    `Round` and `Cut` corners.
  - *C-M3 (Major — index-keyed retention cliff on elision toggles):* documented
    the transition-frame re-encode tradeoff explicitly and added a scrolling
    elision-toggle measurement to slice 2.
  - *C-M4 (Major — bordered container inner-corner conflation):* removed the
    overbroad Goal claim and documented the exact `(1 - c_i) * c_i` inner-corner
    behavior matching `docs/rendering-platform.md:61-65`.
  - *C-M5 (Major — Phase 0 departure unjustified & J2 CPU cost):* added an
    explicit architecture comparison table (per-command clip vs unified layers
    vs corner-only tiles) and slice 2 CPU/GPU measurements.
  - *C-M6 (Major — non-compiling public API):* changed `Opacity` to manual
    `Eq`/`PartialOrd`/`Ord`/`Hash` (matching `NormalizedValue`) and renamed
    `LayerClip`'s inset builder to `with_inset` to remove the name collision
    with `inset(self)`.
  - *C-M7 (Major — cumulative parity & snapped-edge caveat):* stated the
    cumulative depth-`d` bound (`prior_tier + d` steps per channel) and the
    existing wgpu snapped-edge exception for fractional-edge quads.
  - *Minors & Nits:* fixed `atlas_shift` for nested parents, documented
    frame-space rebasing for all primitive types, clarified `gradients.wgsl`
    concatenation in `shapes.rs`, added `LimitError::LayerRecords` to Scope,
    corrected the `docs/rendering-platform.md:275` citation, added AGENTS.md
    "new way" rationales, and passed `&ShapeGeometry` by reference to
    `PreparedShape::new`.
- *Unchecked by reviewer in revision 1:* `api/` listings, `shapes/shadow.rs`,
  `pert-ui-wgpu/src/{shadows.rs, textures.rs, cpu_parity.rs, strokes.wgsl}`,
  `pert-ui-cpu/src/{runs.rs, srgb.rs}`, `diagnostics.rs`, floating-window and
  tool-window sources, and `tests/foundation/app_error_conversions.rs`.
- **2026-12-09, revision 2 re-review:** focused read-only re-review by Claude
  CLI confirmed all blockers (C-B1, C-B2) and all major findings (C-M1 through
  C-M7) resolved with verdict **ready for maintainer decision**. Remaining 5
  minors and 3 nits were incorporated in revision 3: clarified composition vs
  renderer `MAX_LAYER_DEPTH` handling, softened `DrawShape`/`DrawShadow`
  rebasing and wgpu elision wording, added the translucent-pixel-at-opacity-1
  parity tier case, specified `Painter::with_shape_clip` bounds tightening and
  elision, specified skipping resource interning under transparent ancestors /
  empty bounds, corrected MiB figures (`7.91`, `14.06`, `31.64` MiB → 18
  1440p / 8 4K layers), clarified span-relative `PreparedShape` edges in
  elision step 2, documented `clip_children_shape` no-op in `paint_foreground`,
  added `@group(1)` landing-order coordination with `gradient-completion-spec.md`,
  and removed the stale `tree.rs:1502-1505` citation (recorded separately in
  `TODO.md`).
- *Process note:* `plans/rendering-capabilities.md:32-33` originally wrote
  "Codex review"; as in phase 3, this specification uses independent Claude CLI
  review under AGENTS.md's cross-model review policy.
