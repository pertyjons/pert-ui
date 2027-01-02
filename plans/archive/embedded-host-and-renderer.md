# Generalizing `pert-ui` for embedded hosts and external GPU renderers

Status: Done (2026-12-26, 0.3.213). What it deferred is in the
[follow-up index](../follow-ups.md#layout-and-rendering).

## Motivation and scope

`pert-ui` already separates its core engine (`pert-ui-core`, `pert-ui-scene`,
`pert-ui-runtime`, `pert-ui-widgets`) from native windowing and GPU startup via
`pert_ui::host::HostIntegration` and `pert_ui_scene::DisplayList`. Today, an
external host that owns its own window, event loop, and GPU device (such as a
game engine, a custom `wgpu` application, or an embedded tool overlay) still
hits several avoidable coupling points:

1. `pert-ui-wgpu::Renderer` owns `Instance`, `Surface`, `Adapter`, `Device`,
   `Queue`, submission, and root `LoadOp::Clear`, and holds `!Send` (`Rc`/
   `RefCell`) state.
2. `pert-ui-wgpu` compiles only against `wgpu` 31, blocking hosts pinned to
   `wgpu` 30.
3. `pert-ui-runtime` has no public event-arbitration or hit-testing host API,
   and layout wrappers default to `Component::hit_test() -> true`, making HUD
   overlay click pass-through awkward.
4. `Runtime::paint_scene` always derives the scene background from
   `ColorRole::Background`, coupling overlay transparency to theme palette
   mutation.
5. `DisplayList: Send + Sync` is reflected in `api/pert-ui-scene/default.txt`
   but not enforced by explicit source assertions and cross-thread behavioral
   tests.
6. Reusable backend-free host policies (native IME session tracking, text
   admission sanitization, and bounded settle retries) are currently private to
   `crates/ui/src/platform/` and partially duplicated in `crates/web/`.
7. There is no backend-independent primitive for compositing a host-owned GPU
   texture (such as a live 3D viewport or media surface) inside a `pert-ui`
   widget or docked panel.

### Non-goals and invariants

- **Zero behavioral regressions for existing consumers:** `pert-ui::App`,
  `pert-ui-web`, built-in widgets, themes, CPU/GPU parity, and default features
  keep their exact existing behavior.
- **Zero engine-specific dependencies:** No game-engine or sibling-repository
  dependency, assumption, or terminology enters any `pert-ui` crate, public
  doc, or error message.
- **Strict crate boundaries ([AGENTS.md](../../AGENTS.md)):**
  - `pert-ui-core`, `pert-ui-scene`, `pert-ui-runtime`, and `pert-ui-widgets`
    stay completely free of `wgpu`, `winit`, and OS-service dependencies.
  - The `pert-ui` facade exposes `pert-ui`-owned types only (`wgpu` and `winit`
    never leak into `pert-ui` public APIs).
  - `wgpu` types remain strictly behind `pert-ui-wgpu`'s explicit interop
    boundary (expanded and documented in
    [crates/wgpu/AGENTS.md](../../crates/wgpu/AGENTS.md)).
  - Scene extraction, GPU preparation, external-texture resolution, and final
    `Arc` reclamation belong strictly on ordinary UI/render threads — never in
    real-time producer callbacks ([crates/core/AGENTS.md](../../crates/core/AGENTS.md)).
  - Root `[workspace.lints]` (`missing_docs`, `unsafe_code`,
    `missing_debug_implementations`, `#[must_use]`, etc.) remain intact.

### Three explicit lifecycle contracts

Every public API introduced by this plan upholds three explicit lifecycles:

1. **Input ownership lifecycle (WS2):** Pointer ownership is tracked from press
   through matching release or cancellation — including outside-press popup
   dismissal (`dismissed_buttons`), final captured release, plain panels
   without capture, and view/window/application modality. Hover queries stay
   separate from event arbitration.
2. **Prepared GPU resource lifecycle (WS3):** Target placement and format are
   supplied at `prepare` time, one prepared generation is outstanding per
   `SceneRenderer` per `queue.submit`, failed `prepare` invalidates encoding,
   and `encode` returns a generation token checked by `mark_submitted(token)`
   (discarding an encoder leaves the renderer reusable).
3. **External texture freshness & capture correlation lifecycle (WS5):**
   External texture identities are opaque and never reused while referenced;
   swapping a view under an existing ID takes effect on the next `encode`
   without rebuilding an unchanged `DisplayList`, and captures require actual
   rendered or correlated snapshot pixels rather than silent placeholders.

---

## Workstream 1 — Scene `Send + Sync` contract (`pert-ui-scene`)

### Changes

- Add compile-time `Send + Sync` assertions for `DisplayList`,
  `DisplayListParts`, and `VectorRasterizer` in
  `crates/scene/src/display_list.rs` (backing up the auto-traits already
  recorded in `api/pert-ui-scene/default.txt`).
- Declare `#[cfg(test)] mod tests;` in `crates/scene/src/display_list.rs` and
  add a behavioral test in `crates/scene/src/display_list/tests.rs` that moves
  an owned `DisplayList` across threads and reads its commands and resources
  there (and verifies vector lowering preserves the guarantee).
- Document on `DisplayList` that extracted scene data is `Send + Sync` while
  `Runtime`, `WidgetId`, and focus identities remain UI-thread-owned.

---

## Workstream 2 — Host HUD input arbitration and background policy (`pert-ui-runtime`)

### 2A. Pass-through hit participation and pointer arbitration

Problems verified in `crates/runtime/src/runtime/pointer.rs` and
`crates/runtime/src/runtime/surfaces.rs`:
- `Runtime::pointer_input` returns `InputOutcome::Ignored` both over empty
  space and over a visible panel with no click handler.
- Pressing outside an open popup or modal consumes the press in
  `surface_pointer` (before updating `pointer_position`) and records the button
  in `dismissed_buttons` so the matching release is also consumed; a naive
  post-dispatch query misses both.
- Final release clears pointer capture during dispatch, and pressing a plain
  panel does not acquire capture, so a post-dispatch query loses drag ownership.
- Default `Component::hit_test` returns `true` for every layout wrapper
  (`Container`, `Row`, `Column`, `Wrap`, `Grid`, `View`, `Group`, etc.).
- Checking `focused().is_some()` as a blanket keyboard block breaks unfocused
  `Tab`, `Escape` dismissal, `receives_unfocused_keys`, and window/application
  command bindings.

Proposed design:

1. **General pass-through property on `Element` (`pert-ui-runtime`):**
   - Add an opt-in body-hit participation property on `Element` (e.g.,
     `Element::pass_through(self, enabled: bool) -> Self`, default `false`),
     checked in `Runtime::pointer_hit` **before** `Component::hit_test`.
   - Children and foreground controls remain independently hit-tested; custom
     non-rectangular shapes continue to use `Component::hit_test` as the
     advanced mechanism. This works uniformly for every built-in and custom
     widget without duplicating builders across layout types.
   - Changing pass-through during reconciliation triggers a stationary-pointer
     hover refresh (`refresh_hover`) without forcing a full layout pass.
2. **Separate hit-test, interaction snapshot, and event arbitration on
   `HostIntegration`:**
   - **Hit-test query (read-only, observes current arranged state without
     flushing):** `fn pointer_hits_ui(&self, point: Point) -> bool` (reusing
     internal `pointer_hit` under `Phase::Inspect`).
   - **Interaction state snapshot (read-only, `#[non_exhaustive]` struct):**
     reports distinct facts without conflating them:
     - `pointer_captured: bool`,
     - `dragging: bool`,
     - `modal_scope: ModalScope` (`None`, `View`, `Window`, `Application` —
       accounting for application-modal dialogs on other native windows too),
     - `focused: bool`,
     - `text_input_active: bool`.
     *(No blanket `wants_keyboard()` heuristic; hosts use `KeyDispatch`,
     `text_input_active`, focus, and modality explicitly.)*
   - **Event-aware pointer arbitration:** expose a host dispatch outcome (e.g.,
     `HostIntegration::dispatch_pointer(&mut self, event: PointerEvent) ->
     Result<PointerDispatch, RuntimeError>` alongside existing
     `Runtime::pointer_input`) that reports both `outcome: InputOutcome` and
     `claimed_by_ui: bool`, latching button ownership in the runtime from press
     (including popup/modal outside-press dismissal, `dismissed_buttons`, plain
     visible non-pass-through panels, and capture) through matching release or
     `cancel_input` / `clear_focus`.

### 2B. Host scene background override

- Add `fn set_scene_background(&mut self, color: Option<Color>) -> Result<(),
  RuntimeError>` and `fn scene_background(&self) -> Option<Color>` on
  `HostIntegration` (stored per native window, defaulting to `None`).
- Enforces standard runtime writable-phase checks and marks the selected
  window's scene dirty **only** when the effective background color changes.
- When `Some(color)`, `Runtime::paint_scene` uses `color` as
  `DisplayList::background()` without modifying the active theme or the palette
  passed to components. When `None`, behavior follows `ColorRole::Background`
  of the active theme (including subsequent theme changes).
- Document explicitly:
  - Captures inherit the override because `capture_scene` calls `paint_scene`.
  - Detached windows start with `None` (theme background) unless configured by
    the host; redocking preserves the destination window's override.
  - Opaque native surfaces (GPU `CompositeAlphaMode::Opaque` and native CPU
    `softbuffer`) still force output alpha to `1.0`.
  - Under `TargetLoad::Load` (WS3), the attachment's existing pixels are
    preserved regardless of `DisplayList::background()`.

---

## Workstream 3 — Reusable, `Send + Sync`, surface-free GPU `SceneRenderer` (`pert-ui-wgpu`)

### 3A. Split `SceneRenderer` and `SceneShared` from surface-owning `Renderer`

Refactor `crates/wgpu/` into a surface-free embedded core and a thin surface
wrapper:

1. **`SceneShared` (device-scoped, `Send + Sync` on native):**
   - Permanently associated with **one** `wgpu::Device` (retaining a cloned
     `wgpu::Device` handle). Validates minimum required device limits (storage
     buffers in vertex/fragment stages, binding sizes, 2D texture dimensions)
     on creation and **never** installs `on_uncaptured_error` or
     `set_device_lost_callback`.
   - Holds format-keyed render pipelines and the device-wide weak
     content-keyed mask/image GPU texture pools (`Arc` + `Weak`), separate from
     per-scene bound texture references.
   - Accepts target format(s) at construction (`new` on native, `new_async` on
     `wasm32`) so WebGPU async error scopes work cleanly without lazy blocking
     pipeline creation during render.
   - Format contract for the initial release: **8-bit sRGB targets**
     (`Rgba8UnormSrgb`, `Bgra8UnormSrgb`) with `sample_count == 1` and no depth
     attachment. Unsupported formats return a typed `RenderError`. Isolated
     layer atlases stay 8-bit sRGB so `PushLayer`'s 8-bit sRGB contract,
     4-byte/px `LAYER_BUDGET`, and CPU/GPU parity hold identically.
     *(`Rgba16Float` root targets with dual root/layer pipelines are deferred to
     a later slice once their color and precision contract is defined.)*

2. **`SceneRenderer` (per-target, `Send + Sync` on native):**
   - Created from `&SceneShared` and a target `wgpu::TextureFormat`.
   - Owns all per-target mutable GPU state: retained geometry, vertex buffer,
     shape/shadow/layer storage buffers, gradient table, stroke coverage atlas,
     layer atlas, per-scene strong texture bindings (`bound`), external texture
     registry (WS5), and `VectorRasterizer`.
   - **Prepared target placement (`TargetSpec`):**
     Passed to **`prepare`** (not `encode`), because NDC vertices, shape/shadow
     origins, stroke offsets, gradient shifts, and layer atlas planning all bake
     placement and format at preparation time:
     - `attachment_size: PhysicalExtent` (full destination attachment extent),
     - `frame_extent: PhysicalExtent` (physical UI frame extent driving
       `FrameMapping`),
     - `origin: [i32; 2]` (signed physical origin inside the attachment, with
       checked arithmetic and validated visible intersection; negative origins
       and offscreen regions handled explicitly without overflow).
     Update `TargetPlacement::root` in `crates/wgpu/src/layers.rs` to separate
     frame extent from attachment extent and include placement in the
     preparation cache key.
   - **Preparation (`prepare`):**
     - `prepare(&mut self, queue: &wgpu::Queue, scene: &DisplayList, target: TargetSpec) -> Result<(), RenderError>`
       (with an internal fast path comparing the original unlowered scene
       **before** `VectorRasterizer::prepare_fills`, and an optional
       `prepare_arc(&mut self, queue, scene: Arc<DisplayList>, target)` retaining
       a strong `Arc` for O(1) `Arc::ptr_eq` skip without caller-managed
       revision numbers).
     - On any failure during `prepare`, marks the renderer **unprepared** so a
       subsequent `encode` returns a typed `RenderError::NotPrepared` rather
       than drawing stale `encoded` buffers.
     - Document invariant: **one prepared generation per `SceneRenderer` per
       `queue.submit`** (multi-view hosts use one `SceneRenderer` per view
       sharing one `SceneShared`).
   - **Encoding (`encode`) and submission acknowledgement (`mark_submitted`):**
     - `encode(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, load: TargetLoad) -> Result<EncodedFrame, RenderError>`
     - Validates prepared state and target compatibility before opening any
       render pass.
     - Always sets a scissor rect on the root pass.
     - **`TargetLoad` semantics:**
       - `TargetLoad::Load` — preserves existing attachment pixels (for HUD
         overlays and sub-viewports).
       - `TargetLoad::ClearOpaque` / `TargetLoad::ClearPremultiplied` — uses
         `LoadOp::Clear` **only** when `origin == [0, 0]` and
         `frame_extent == attachment_size`; for sub-viewports uses `LoadOp::Load`
         plus a scissored replace-blend background quad so pixels outside the
         sub-viewport are never erased.
     - Returns an `EncodedFrame` generation token. After `queue.submit(...)`,
       the host calls `renderer.mark_submitted(token)` (checking the generation
       so a stale token is safely ignored; forgetting to call it or abandoning
       an encoder only causes conservative stroke redraw on the next frame).

3. **Existing `Renderer` (unchanged behavior):**
   - Becomes a thin wrapper owning `Instance`, `Surface`, `Adapter`, `Device`,
     `Queue`, `SurfaceConfiguration`, capture readback, and an inner
     `SceneRenderer`.
   - Explicitly decide and review `api/pert-ui-wgpu/default.txt` for whether
     surface `Renderer` remains `!Send` (matching its current snapshot) or
     becomes `Send`.

### 3B. Thread-safe interior state (`Send + Sync` on native)

Convert the four `!Send` sites in `crates/wgpu/src/`:
- `crates/wgpu/src/pipelines.rs`: `SceneShared` uses `Arc` + `Mutex` (explicit
  poison handling without `unwrap`) and separates format pipelines from
  per-scene bound textures.
- `crates/wgpu/src/textures.rs`: split `Textures<T>` into shared device-wide
  `Shared<T>` (`Arc`/`Weak` pool with `Mutex`, keeping GPU upload outside
  unnecessary lock holds where practical) and per-target `BoundTextures<T>`
  holding strong `Arc<Entry<...>>` references for the active scene.
- `crates/wgpu/src/strokes.rs`: remove `RefCell` on `drawn`; update via
  `&mut self` in `mark_submitted(token)`.
- `crates/wgpu/src/renderer.rs`: share `Arc<SceneShared>` instead of `Rc<Shared>`.
- Keep `Send + Sync` compile-time assertions gated to
  `#[cfg(not(target_arch = "wasm32"))]` so WebGPU builds remain clean.

### 3C. `wgpu` 30 compatibility and `surface` feature split (`pert-ui-wgpu`)

Constraints verified against `Cargo.toml`, `crates/wgpu/`, `api/generate.sh`,
and locally cached `wgpu 30.0.2` / `31.0.1`:
- **`wgpu30` is embedded `SceneRenderer`-only** (no `surface` / `Renderer`
  support on 30), avoiding duplicate OS backend wiring, readback, and surface
  recovery maintenance.
- **Keep `wgpu` named `wgpu` for version 31** in `[workspace.dependencies]`
  (preserving internal paths and public doctests) and add
  `wgpu30 = { package = "wgpu", version = "30", default-features = false }`.
- **Keep `pollster` on native even without `surface`**, because
  `SceneShared::new` / pipeline validation uses `pollster::block_on`; extract
  shared buffer-upload helpers (`upload_retained_buffer`) out of `renderer.rs`
  before gating `surface`, and gate surface-only tests and rustdoc links
  cleanly.
- **Four verified `wgpu 30` vs `31` differences** isolated in an internal
  `wgpu_compat` module:
  1. `TextureDescriptor::texture_binding_view_dimension` (31 only).
  2. `Features::UNRESTRICTED_BYTES_PER_ROW` (31 only; surface readback already
     has padded-row fallback).
  3. `TextureFormat::has_srgb_suffix()` (31) vs `is_srgb()` (30).
  4. `Queue::submit` returning `Option<SubmissionIndex>` (31) vs
     `SubmissionIndex` (30).
  WGSL shaders must also be validated under `naga` 30.
- **Cargo feature unification strategy (spike first):**
  - **Preferred:** Run a short compile spike at the start of Slice 7 testing an
    **additive** `wgpu30` feature exposing `pert_ui_wgpu::v30::{SceneShared,
    SceneRenderer, ...}` alongside the default `wgpu` 31 API (sharing the same
    core source files with parent-module `wgpu` alias and a scoped
    `clippy::duplicate_mod` allow). Additive modules never break under Cargo
    feature unification even if another crate in a workspace enables
    `pert-ui`'s defaults.
  - **Fallback (if the additive spike proves too invasive):** Mutually
    exclusive `wgpu31` (default) vs `wgpu30` with `compile_error!`, setting
    `default-features = false` on the workspace `pert-ui-wgpu` entry with
    explicit opt-ins in `crates/ui`, `apps/native-checks`, and `crates/web`,
    and documenting + testing the unsupported mixed-version graph.
- **API listings & packaging:**
  - Add every supported `pert-ui-wgpu` feature configuration to
    `api/generate.sh`, `scripts/gate.sh feature-matrix`, and isolated consumer
    packaging checks (including verifying `crates/web` and `apps/web-gallery`
    lockfiles).
  - Expand [crates/wgpu/AGENTS.md](../../crates/wgpu/AGENTS.md),
    [docs/architecture.md](../../docs/architecture.md), and
    [docs/rendering-platform.md](../../docs/rendering-platform.md) to document the
    embedded device/queue/encoder/view interop boundary.

---

## Workstream 4 — Focused backend-free host helpers (`pert-ui-runtime::host`)

Scoped to what is genuinely shared without fighting host-specific differences
verified in `crates/ui/src/platform/` and `crates/web/`:

1. **Move validated text admission downward into `pert-ui-runtime`:**
   - Move the single-line and multiline text-admission rules (currently
     `check_text` in `crates/widgets/src/text/text_fields/editor.rs`) into
     `pert-ui-runtime` beside `TextEditError` and `MAX_TEXT_BYTES`, and have
     `TextField::check` and `TextArea::check` delegate to it. Preserves acyclic
     crate direction (`widgets -> runtime`).
   - Expose shared preedit/commit sanitization helpers (`sanitize_preedit`,
     `sanitize_commit`) reused by both native `App` and `crates/web/src/ime.rs`.
2. **`HostImeSession` in `pert_ui_runtime::host`:**
   - Extract the native untagged IME state machine from
     `crates/ui/src/platform/ime.rs` over a `pert-ui`-owned `NativeImeEvent`
     enum (`Enabled`, `Disabled`, `Preedit { text, cursor }`, `Commit(String)`),
     preserving clipped-caret handling, `note` on undelivered events, and
     `(WidgetId, session)` correlation via `text_preedit_to` / `text_input_to`.
   - Keep `crates/web`'s DOM-specific hidden-`<textarea>` interruption machine
     in `crates/web/src/ime.rs`, sharing only the sanitization helpers above.
3. **Bounded settle helper (`host::paint_settled`):**
   - Extract the bounded retry policy from `crates/ui/src/platform/schedule.rs`
     and `crates/web/src/frame.rs`: clamps `now.max(runtime.now())`, retries
     `DrawError::PendingUpdates` **only** while
     `runtime.next_deadline().is_some_and(|t| t <= runtime.now())` (never
     spinning on a component-originated `PendingUpdates`), and supports
     preserving/reselecting a target `NativeWindowId` (returning `Ok(None)` if
     retired or repeatedly deselected by callbacks).
4. **Explicitly deferred (not extracted now):**
   - `ModifierTracker` (native's `earlier_modifiers` ordering with queued
     motion is subtle and `crates/web` reads modifiers per DOM event — keep
     documented in host guidance rather than inventing a dirty-flag protocol).
   - `MotionCoalescer` (only native uses it; `crates/web` extracts discrete
     button transitions from `pointermove`, so coalescing would break web
     events — defer until a second consumer needs it).
   - `winit` key/button translation remains private to `crates/ui/src/platform/`.

Update curated host re-exports in both `crates/runtime/src/host.rs` and
`crates/ui/src/lib.rs`.

---

## Workstream 5 — Backend-independent external texture primitive (`pert-ui-scene`, `pert-ui-runtime`, `pert-ui-wgpu`, `pert-ui-cpu`)

### 5A. Scene representation (`pert-ui-scene`)

- Define a validated, opaque, `Copy + Eq + Hash + Ord` handle
  `ExternalTextureId` (backed by a non-zero `u64`, with documented
  never-reuse / generation discipline so stale retained scenes never alias a
  recreated resource).
- Define `ExternalTextureAlpha` (`#[non_exhaustive]`):
  - `Opaque` — ignores source alpha (treats alpha as `1.0`), suited for 3D
    render targets whose alpha channel is undefined or non-compositing.
  - `Premultiplied` — linear-premultiplied RGB with linear alpha, matching
    `RasterImage` filtering and blending semantics.
  *(Defer `Straight` bilinear filtering until per-texel premultiplication
  before interpolation is implemented, since post-filter premultiplication
  produces color fringes around transparent edges.)*
- Add `#[non_exhaustive]` `DrawCommand::DrawExternalTexture` with a public
  constructor `DrawCommand::draw_external_texture(...)` (preserving
  `DrawCommand: Copy + PartialEq`):
  - `rect: Rect`,
  - `texture: ExternalTextureId`,
  - `sampling: ImageSampling`,
  - `turn: QuarterTurn`,
  - `alpha: ExternalTextureAlpha`,
  - `tint: Color`,
  - `clip: Option<Rect>`.
- Add a portable `SceneError::UnresolvedExternalTexture(ExternalTextureId)`
  variant carried through `RenderError`, `CpuRenderError`,
  `CaptureRenderError`, `CaptureError`, and `AppError` as a **recoverable
  component failure** (`AppError::is_component_failure() == true`), never a
  fatal `AppError::Graphics` device error.

### 5B. Runtime & `Painter` (`pert-ui-runtime`)

- Add `Painter::draw_external_texture` (using an options struct / builder for
  sampling, turn, alpha, and tint) so custom widgets can embed host textures
  with no privileged built-in path.
- Wire explicit handling into **every** composition & lowering site (avoiding
  silent drops at the `_ => return Ok(None)` fallback):
  - `crates/runtime/src/runtime/compose/placement.rs` (`Placer::command` and
    `command_logical_bounds`, so clipping, `ViewTransform`, and isolated
    `PushLayer` sizing/culling work identically to `DrawImage`),
  - regression test verifying `VectorRasterizer` passes `DrawExternalTexture`
    through unchanged.
- Defer any built-in `ExternalTextureView` widget until custom widgets have
  exercised the public `Painter` contract.

### 5C. GPU registry & preflight (`pert-ui-wgpu`)

- Add an explicit per-renderer registry on `SceneRenderer`:
  - `set_external_texture(&mut self, id: ExternalTextureId, texture: ExternalTextureBinding)`
    (declaring `&wgpu::TextureView` plus explicit view metadata: format,
    filterable single-sampled 2D view requirement, forbidding sampling the
    active render target, creating/updating the owned bind group on
    registration),
  - `remove_external_texture(&mut self, id: ExternalTextureId)`.
- Updating a view under an existing `ExternalTextureId` takes effect on the
  next `encode` **without** requiring `Runtime::paint` or `SceneRenderer::prepare`
  to rebuild an unchanged `DisplayList`.
- **Encode-time preflight:** Before opening the first render pass (strokes,
  isolated layers, or root), validate that **every** `ExternalTextureId`
  referenced in the prepared `DisplayList` (including inside skipped/zero-
  opacity layers, preserving CPU/GPU validation parity) is currently
  registered. A missing texture fails cleanly before touching the caller's
  `CommandEncoder`.
- Distinguish `(ExternalTextureId, ImageSampling, ExternalTextureAlpha)` in
  batch source equality (`geometry.rs`), pipeline state (`pipelines.rs`), and
  `tests/pass_timing_probe.rs`.
- Surface `Renderer` / native `App` / `pert-ui-web` have no external texture
  registry and therefore report `UnresolvedExternalTexture(id)` cleanly as a
  recoverable component error (never silently dropping the command).

### 5D. CPU renderer & capture contract (`pert-ui-cpu`)

- **No synthetic placeholder colors in ordinary captures** (upholding
  [crates/cpu/AGENTS.md](../../crates/cpu/AGENTS.md) and
  [crates/wgpu/AGENTS.md](../../crates/wgpu/AGENTS.md)).
- Add a per-render borrowed resolver entry point on `CpuRenderer` (e.g.,
  `render_with_external_textures(&mut self, scene, resolver)`), keeping
  `CpuRenderer` free of stored trait objects so `CpuRenderer: Send + Sync`
  stays intact.
- Snapshot pixels must distinguish already-premultiplied readbacks from
  straight `RasterImage::from_srgba8` input (preventing double premultiplication),
  and resolve each referenced `ExternalTextureId` **once** before band-striped
  layer execution (and validate every command in `check()` before allocating
  pixels).
- Without a resolver (or for a missing ID), return
  `CpuRenderError::UnresolvedExternalTexture(id)`.
- Captures with external textures require synchronous capture service with
  frozen UI state and a correlated external-resource snapshot (documenting the
  limitation for async render-thread readbacks).

---

## Sequenced implementation plan

Small, independently reviewable slices:

| Slice | Scope | Primary crates |
|---|---|---|
| 1 | **Done** — WS1 (`Send + Sync` assertions & cross-thread test) + WS2B (per-window `set_scene_background`) | `pert-ui-scene`, `pert-ui-runtime`, `pert-ui` |
| 2 | **Done** — WS2A (`Element::with_pass_through` + hover refresh, `pointer_hits_ui`, `interaction_state`, event-aware `dispatch_pointer` latching across popovers/modals/panels) | `pert-ui-runtime`, `pert-ui` |
| 3 | **Done** — WS4A (move text-admission validation to runtime, extract `HostImeSession` + shared preedit/commit sanitizers, migrate `crates/ui` and `crates/web` sanitizers) | `pert-ui-runtime`, `pert-ui-widgets`, `pert-ui`, `pert-ui-web` |
| 4 | **Done** — WS4B (extract bounded `paint_settled` preserving deadline check, window reselection, and retirement; migrate `crates/ui` and `crates/web`) | `pert-ui-runtime`, `pert-ui`, `pert-ui-web` |
| 5 | **Done** — WS3A/B part 1 (split `Textures` pipelines from `bound`, `Send + Sync` `SceneShared`, per-target `SceneRenderer` on `wgpu` 31 with surface `Renderer` delegating to it) | `pert-ui-wgpu` |
| 6 | **Done** — WS3A/B part 2 (`TargetSpec` sub-viewport offsets, scissored local clear vs full `LoadOp::Clear`, failed-`prepare` guard, `EncodedFrame` + `mark_submitted(token)`, native `Send + Sync` assertions) | `pert-ui-wgpu` |
| 7 | **Done** — WS3C (additive `pert_ui_wgpu::v30` module on `wgpu` 30, `wgpu31`/`surface`/`wgpu30` feature split, `wgpu_compat` shims, `naga` 30 WGSL validation, `api/generate.sh`, `feature-matrix`) | root `Cargo.toml`, `pert-ui-wgpu`, `scripts/gate.sh`, `api/` |
| 8 | **Done** — WS5 (`DrawExternalTexture` with `Opaque`/`Premultiplied`, placement, `SceneRenderer` registry + encode preflight, `CpuRenderer` snapshot resolver, recoverable error propagation, CPU/GPU parity) | `pert-ui-scene`, `pert-ui-runtime`, `pert-ui-wgpu`, `pert-ui-cpu`, `pert-ui` |

---

## Verification matrix

Per [AGENTS.md](../../AGENTS.md), [docs/verification.md](../../docs/verification.md),
and [docs/releasing.md](../../docs/releasing.md):

### Gates by slice

- **Every slice:**
  - `scripts/gate.sh dev-local` (runs `workspace-dev` — fmt, clippy, tests,
    doctests, examples, strict rustdoc — plus `diagnostics`, `consistency`, and
    `doc-hygiene`)
  - `scripts/gate.sh api-update`, review `api/` diffs, commit, then
    `scripts/gate.sh api`
  - Update rustdoc, doctests, `docs/architecture.md` (and diagrams if package
    boundaries change), `docs/rendering-platform.md`,
    `docs/contracts/component-and-host-authors.md`, `crates/wgpu/AGENTS.md`,
    and `CHANGELOG.md`
- **Slices 3 & 4 (touching `crates/web` and platform integration):**
  - `scripts/gate.sh web` (compile/clippy/doc) and `scripts/gate.sh web-browser`
    where browser tooling is available
- **Slices 5, 6, 7 & 8 (GPU, features, dependencies, cross-crate rendering):**
  - `scripts/gate.sh feature-matrix` (expanded with every supported
    `pert-ui-wgpu` configuration plus negative-configuration checks where
    applicable)
  - `scripts/gate.sh workspace-release`
  - `scripts/gate.sh web` (verifying `crates/web/Cargo.lock` and
    `apps/web-gallery/Cargo.lock`)
  - `scripts/gate.sh packaging` plus isolated consumer checks (including
    embedded `wgpu 30` and `wgpu 31` consumers from extracted packages)
  - MSRV check (`1.101.0`)
  - Native hardware GPU checks (`cargo run --locked -p pert-ui-native-checks`)
    and CPU/GPU parity recorded in `docs/verification.md`
  - Independent review before finalizing high-risk concurrency/rendering slices

### Key behavioral tests to add alongside each slice

- **WS1:** cross-thread scene consumption; `VectorRasterizer` preservation.
- **WS2:** empty pass-through HUD; visible inactive panel; nested pass-through
  wrappers; stationary-pointer hover refresh on pass-through redescription;
  outside-press popover dismissal and matching release ownership; view/window/
  application modality; capture and drag transitions; scene background override
  with theme reset and capture inheritance.
- **WS3:** two independent `SceneRenderer` targets prepared before one
  `queue.submit`; encoding after failed `prepare`; abandoned encoder and stale
  `EncodedFrame` token; non-zero and negative sub-viewport offsets with shapes,
  gradients, shadows, strokes, and nested layers; `Load` preserving pixels
  outside sub-viewport; device-limit rejection and device recreation.
- **WS4:** callback-selected and retired windows in `paint_settled`; component-
  originated `PendingUpdates` not looping; IME recipient/session switches and
  malformed UTF-8 preedit offsets.
- **WS5:** missing, replaced, and stale `ExternalTextureId`; swapping texture
  views with an unchanged `DisplayList`; preflight error leaving caller's
  `CommandEncoder` untouched; missing texture inside a skipped layer; `Opaque`
  and `Premultiplied` alpha with tint, quarter turns, clips, and isolated
  layers; CPU band consistency, correlated capture, and recoverable `AppError`
  handling.
