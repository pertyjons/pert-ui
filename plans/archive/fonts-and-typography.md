# Plan: optional fonts, icon packs and typography

Status: Done (2026-12-22; F1–F5, T1–T3 and I1–I2 implemented and verified on
Fedora 45 Linux; deferred Windows 11 25H2 and macOS Tahoe 26 native system-font
evaluation is tracked in `TODO.md` (`NATIVE-06`) and `docs/verification.md`;
optional demand-driven T4 extended typography is deferred and recorded in
[`plans/follow-ups.md`](../follow-ups.md)).

## Goal

- **Decouple bundled fonts first.** An application runs on the operating
  system's fonts by default, and **pert-ui's own text service** compiles no text
  font into the application unless it asks for one. **Noto is the reference**
  (`pert-ui-noto`) for deterministic font inputs in tests, captures, screenshots
  and fixed-font applications.
- **Support full inline and control typography.** Bold (weights), italic and
  oblique, underline and strikethrough (plus room for width, overline, spacing
  and OpenType features) work consistently across `RichText`, `Label` (including
  `TextOverflow::Ellipsis` / `MiddleEllipsis`), `SelectableText`,
  `ParagraphLayout` and custom components, without changing `pert-ui-wgpu` or
  `pert-ui-cpu`.
- **Support multi-face font families and optional icon packs.** Applications can
  supply single variable fonts or multi-face static families (Regular, Bold,
  Italic, Bold Italic), combine icon packs, and rely on built-in controls always
  having their standard `Icon` glyphs.

A fixed font source gives the same font files, family selection and fallback
everywhere. It does not promise byte-identical pixels: device scale, renderer
tolerances and platform differences still apply under
[docs/rendering-platform.md](../../docs/rendering-platform.md).

## Why combine these plans and start by breaking out Noto

1. **One registry and identity model.** Before Phase 1, `Registry::register`
   registered every font file under its own unique synthetic family name
   (`pert-ui-font-{index}`) and hardcoded `BundledFont` indices `0..3`. Both
   system fonts and static Bold/Italic custom fonts need multi-face font
   families in `fontique`. Breaking out Noto, separating family vs. exact-face
   identities and establishing role-availability semantics in Phase 1 lets
   typography build directly on the final registry model.
2. **Binary size vs. true italic.** Bundled `NotoSans.ttf` and
   `NotoSansMono.ttf` are variable fonts with `wght` (`100..=900`) and `wdth`
   (`62.5..=100`), but have **no `ital` or `slnt` axis** and no bundled italic
   file. Moving Noto into an opt-in `pert-ui-noto` crate lets us offer
   `NotoSans-Italic.ttf` there without forcing ~2 MB of italic outlines into
   every application binary.
3. **Stable reference baseline.** Pinning `pert-ui-noto` explicitly in reference
   tests and captures before adding weight, slant and decorations gives
   reproducible font inputs while keeping system-font behavior separately
   verified.

## Starting point and verified findings

### Bundled assets and engine capabilities (verified 2026-12-20)

- `pert-ui-runtime` embeds 4,135,107 bytes (~4.1 MB) today: `NotoSans.ttf`
  (2.05 MB), `NotoSansMono.ttf` (1.71 MB), `MaterialIconsOutlined-Regular.otf`
  (0.34 MB) and its codepoint catalog (39 KB).
- Note on Linux desktop binaries: the default Linux facade (`crates/pert-ui/Cargo.toml`)
  enables `winit`'s `wayland-csd-adwaita`, whose `sctk-adwaita` title renderer
  embeds `Cantarell-Regular.ttf` independently of pert-ui's text service.
  Removing Noto removes all text fonts embedded by pert-ui itself; changing
  Linux client-side window decorations is a separate platform trade-off outside
  this plan.
- Both `NotoSans.ttf` and `NotoSansMono.ttf` expose:
  - `fvar` axes `wght` (`100.0..=900.0`, default `400.0`) and `wdth`
    (`62.5..=100.0`, default `100.0`), with no `ital` or `slnt` axis.
  - Line metrics at `unitsPerEm = 1000`: `post` (`underlinePos = -100`,
    `underlineThick = 50`) and `OS/2` (`strike_pos = 322`, `strike_size = 50`).
- **Already wired for variable axes:** `GlyphRasterizer`
  (`crates/pert-ui-runtime/src/text/raster.rs`), `RasterRun`, `PhaseGlyphKey`
  and `tiles::Descriptor` already pass and cache `normalized_coords: &[i16]`
  through `skrifa::ScalerFont`.
- **Parley 0.14.0 / fontique 0.14.0 already provide:**
  - `StyleProperty::{FontWeight, FontStyle, FontWidth, Underline, UnderlineOffset, UnderlineSize, UnderlineBrush, Strikethrough, StrikethroughOffset, StrikethroughSize, StrikethroughBrush, FontFeatures, LetterSpacing, WordSpacing, VerticalAlign}`.
  - `Run::synthesis()` (`fontique::Synthesis` with `skew()`, `embolden()`,
    `variation_settings()`), `Style::{underline, strikethrough}`,
    `FontMetrics::{underline_offset, underline_size, strikethrough_offset, strikethrough_size}`,
    and `GlyphRun::span_metrics()` (ascent, descent, x-height of the span's
    primary font — **not** decoration offsets/thicknesses).
- **Renderers need no changes:** Both `pert-ui-wgpu` and `pert-ui-cpu` render
  text through `DrawMask` (`MaskBlend::Text`) and thin straight lines through
  `Painter::fill_line` (`FillRect`), which rounds the thinner side to at least
  one prepared physical pixel (positive thickness only; zero draws nothing) and
  supports both horizontal and vertical lines for `QuarterTurn`.

### Historical system-font trial observations (2026-12-16, Fedora 45)

The numbers below are historical trial observations from one Linux desktop
machine (Windows and macOS were read in `fontique` source only and not run);
they are inputs to F4's design and must be re-measured on all target platforms:

- Swapping Noto for Adwaita Sans and Adwaita Mono in a scratch copy left 4
  failures across runtime, widgets, CPU, extras and facade tests (every doctest
  passed):
  - `bundled_noto_fonts_use_skrifa_autohinter` (Noto-specific test),
  - `a_tab_and_a_missing_character_never_share_phase_coverage` (needs a font
    where tab and missing character share a glyph),
  - `hinted_curves_have_no_tile_seams` (off by 1/255) — **resolved in F3**:
    real defect in `Outline::render` (`f64` prefix sums were non-associative
    across tile boundaries near half-integer coverage); fixed with exact `i64`
    fixed-point accumulation so cropped tiles match full renders bit-for-bit.
  - `turned_label_shadow_follows_the_turned_text` (1 pixel difference) —
    **resolved in F3**: test assumption comparing black `MaskBlend::Text`
    (contrast-boosted) against `MaskBlend::Linear` (hard shadow) at a `< 255`
    threshold where `1/255` coverage quantizes differently; updated to assert
    exact pixel agreement at neutral mid-luminance ink (zero contrast boost)
    across both Noto and non-Noto curved fonts.
- Shaping with Parley's `system` feature found 622 faces (~26 ms startup, 1–6 ms
  first use, ~10 MB RAM, +0.2 MB binary) and shaped Chinese, Arabic and emoji
  through system fallback. Drawing was not yet tested.
- **Technical constraints verified in dependency source:**

| Finding | Consequence |
|---|---|
| `pert-ui-runtime` must build/test without OS-service dependencies ([AGENTS.md](../../AGENTS.md)) | **Architecture decision required before F4:** either place OS font discovery behind a platform adapter feeding `pert-ui-runtime`, or document an explicit narrow exception (see C1 below) |
| With no fonts, Parley gives zero width and no error | Needs a typed `TextError::NoFont`, decided by font availability, not width |
| Color-only emoji fonts on macOS/Windows lack outlines; current rasterizer fails the whole layout | F4 requires a cluster-level drawable-font fallback algorithm before system fonts can ship |
| Parley adds emoji/fallback families automatically and prunes its `SourceCache`, allowing `fontique` to reload path-backed files | Fixed sources must disable system scanning via `fontique::CollectionOptions`; system sources must pin loaded blobs or track fallback generations so mid-session file removal/replacement cannot corrupt caches |
| Parley does not expose `fontconfig-dlopen` | Direct `fontique` dependency with `fontconfig-dlopen` on Linux |
| Fontconfig answered Cantarell for `system-ui` on GNOME using Adwaita Sans | "System default" is fontconfig's answer, not always the desktop setting |
| System monospace in fontique is Courier on macOS; `ui-monospace` was empty on Linux | Ask for Menlo first on macOS; use `monospace` on Linux |
| Chinese text picked a Korean variant | Locale is not forwarded yet; documented initial limit |
| `fontique` has unwrap sites in Windows (`backend/dwrite.rs:54`) and macOS (`backend/coretext.rs:181`) collection code | Verify on Windows and macOS, report/patch upstream or record explicit disposition before F5 |
| System font files can be 31 MB multi-face collections | System faces stay separate from custom-registration limits (16 MiB single face); identity must track exact collection indices |

## Design

### 1. Architecture boundary for system font discovery (decision gate before F4)

[AGENTS.md](../../AGENTS.md) and [docs/architecture.md](../../docs/architecture.md)
specify that `pert-ui-runtime` builds and tests without window, GPU or
OS-service dependencies. Enabling `parley/system` pulls in `fontique`'s OS
backends (DirectWrite on Windows, Core Text on macOS, Fontconfig via dlopen on
Linux).

Before starting F4, settle one of two boundaries and update
[docs/architecture.md](../../docs/architecture.md) accordingly:

1. **Adapter boundary (keeps `pert-ui-runtime` OS-service-free):** `pert-ui-runtime`
   stays `FontSource`-driven without `parley/system`; a small platform/facade
   discovery adapter (or optional crate wired by `pert-ui`) resolves system
   families and supplies them to the runtime.
2. **Narrowly scoped runtime exception:** Approve system font discovery as an
   explicit, documented exception in `pert-ui-runtime` (with `fontconfig-dlopen`
   on Linux and explicit headless-configuration rules).

Whichever option is chosen, F4 must test dependency graphs and fixed-source
isolation with Cargo feature unification across multiple workspace consumers.

### 2. Font sources, identity model and role availability (F2a–F2b)

**The source is fixed for the life of a runtime.** `FontSource` is chosen via
`App::fonts` or `Runtime::with_fonts`:

```rust
App::new("Editor", build)                       // system fonts (after F5)
App::new("Editor", build).fonts(pert_ui::system_fonts()) // opt-in system fonts (F4)
App::new("Editor", build).fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?)                                             // Noto, or any fixed fonts
```

- `App::fonts` applies before the initializer runs; **the last call wins**.
  (Prior to F2a, `App::new` constructed `Runtime::new()` eagerly in
  `crates/pert-ui/src/app.rs`; F2a deferred runtime construction so
  `.fonts(...)` configures the source before the text service is created.)
- `pert_ui::system_fonts()` (from `pert-ui-system-fonts`, built on
  `pert_ui_runtime::FontSource::with_discovery`) stays infallible at
  construction and discovers system fonts lazily per runtime when text
  preparation or an unoverridden text-role query first needs them — **never**
  on icon-only preparation, icon-pack registration, or when all roles are
  overridden with custom fonts.
- `FontSource::fixed(body, monospace)` validates all supplied font data up front
  and disables system discovery explicitly via `fontique::CollectionOptions`,
  even when system support is compiled in via Cargo feature unification.
- **No Cargo feature selects the default font source.** Cargo unifies features
  across a workspace, so a dependency must never silently switch an
  application's fonts.
- **OS font installation/removal semantics:** Installing or removing OS fonts
  takes effect in the next runtime. Within a running session, admitted system
  font bytes are pinned in memory via bounded reads (with `.ttc`/`.otc` faces
  extracted into standalone SFNT blobs and registered atomically under private
  synthetic family names), so no path-backed font data is retained and no path
  reload or `mmap` happens during shaping or rasterization. Transient `mmap`
  inside upstream `fontique` during initial OS catalog enumeration remains a
  documented upstream backend limitation.

#### Family identity vs. exact-face identity

Keep **exact-face identity** and **family identity** distinct so neither
`IconGlyph` nor multi-face weight/italic matching is ambiguous:

- **`FontId` (exact face):** Continues to identify one immutable face in one
  runtime (including exact collection face index for system fonts). `IconGlyph`
  and `FontManager::icon_glyph` continue to validate a character against one
  exact face with no fallback.
- **`FontFamilyId` (immutable family):** Identifies an immutable, atomically
  registered family of one or more faces under one internal `fontique` family
  name (a single variable font, a multi-face static family such as Regular +
  Bold + Italic + Bold Italic, or a resolved system family).
  - A single-face `FontId` can convert into or be wrapped as a single-face family
    where needed, while an explicit `FontId` in `TextSpan::font` keeps exact-face
    semantics (only its own variation axes apply; it never jumps to a sibling
    face).
  - `TextSpan::font_family(FontFamilyId)` and `FontRole` defaults operate on
    families so weight/slant select across all faces in the family.
  - Family membership is **immutable after registration** (no post-hoc face
    appending). Multi-face registration validates every face up front, rejects
    duplicate `(weight, width, style)` attributes deterministically (avoiding
    silent shadowing from `fontique::merge_families` prepending), and commits to
    `fontique::Collection` only after the whole batch passes validation.
  - **Registration changes neither defaults nor fallback.** Only `set_default`
    / `reset_default` changes role defaults.

#### Atomic resource accounting

Define explicit, separate limits for custom registrations (excluding system
faces):

- Per-face byte limit (`FontData::MAX_BYTES`, 16 MiB),
- Maximum custom families and maximum custom faces,
- Maximum total retained custom bytes (`FontManager::MAX_TOTAL_BYTES`, 64 MiB),
  with documented accounting for shared `FontData` blobs and fixed-source fonts.
- Validate the entire family batch against all limits and outline-table checks
  before mutating `fontique::Collection` so a rejected final face leaves both
  `Registry` and `fontique` completely unchanged.

#### Role availability and `NoFont` state model

Role availability was designed and implemented in **F2a** (ahead of system-font
discovery in F4) so `FontManager` never enters a half-updated state:

- Each `FontRole` resolves to `Option<FontFamilyId>` (`Heading` inherits `Body`
  when unoverridden).
- `default_font(role)` returns `Result<FontFamilyId, RuntimeError>` (failing
  with `TextError::NoFont` when absent) or `Option`, and
  `default_font_binding(role)` returns `ReadSignal<Option<FontFamilyId>>` so
  resetting a role back to an unavailable source default after binding creation
  remains total and sound.
- `change_default` computes and validates all affected role resolutions before
  mutating `Registry`, notifying `FontSubscribers` or publishing to
  `SettingsSignals`, keeping registry and signal state atomic.
- **Icon-only content and empty text:** Icon-only `RichText` and `Painter::icon`
  must **not** require a text font during resolution; icons still draw when no
  text font exists. Empty text still checks whether a required text role is
  available (or follows one documented rule). Explicit-font spans work even if
  default roles are absent.
- **Partial availability & startup check:** Startup requires **both `Body` and
  `Monospace`** (decision C3, settled 2026-12-21). `App::run` and `App::headless`
  run the availability check **after** the initializer (so the initializer can
  register a font and set defaults) and on failure run `finish_runtime`,
  preserving the existing runtime-shutdown and state-drop order.

#### `pert-ui-noto`

`pert-ui-noto` owns the unmodified Noto font bytes, SHA-256 hashes, origin and
SIL OFL licenses as documented constants (`SANS`, `SANS_MONO`, and optionally
`SANS_ITALIC` for T3). It has no dependency on `pert-ui-runtime`, so runtime
tests and captures can depend on it directly. `FontData::bundled` is removed in
F5.

### 3. Icon packs

An icon pack is a standalone crate depending on `pert-ui-runtime` (not the
facade), shipping a subsetted font and a name lookup built on `FontManager`:

```rust
let symbols = MaterialSymbols::register(&ui.fonts())?;
let icon = symbols.icon("match_word")?; // IconGlyph
```

- **Register once at startup, look up anywhere:** `register` is a font-manager
  write (prohibited during update, layout, paint, inspection and delivery) and
  retains its copy until shutdown. The returned handle can be cloned and performs
  read-only lookups (returning `RuntimeError::Closed` after shutdown; foreign-
  runtime rejection occurs naturally when a glyph is used in another runtime).
- `pert-ui-runtime` keeps a minimal built-in icon font with only the glyphs of
  the `Icon` roles (~5 KB in a historical trial) so built-in controls always
  render regardless of font source.
- `IconManager` overrides and multiple icon packs coexist unchanged.

### 4. Typography and text decorations

All public typography types are pert-ui-owned and follow
[api-policies.md](../../docs/contracts/api-policies.md): no `parley`/`fontique`
leakage, fallible constructors + `TryFrom` + `get()` + raw `From` for validated
numeric quantities, unit error variants for invalid floats, associated constants
of type `Self`, and no excessive `bool` parameters.

#### Public types (sketch)

- **`FontWeight`:** Validated `f32` in `1.0..=1000.0` (rejecting non-finite and
  out-of-range values with a unit error variant), with associated constants
  `THIN` (100), `EXTRA_LIGHT` (200), `LIGHT` (300), `NORMAL` (400), `MEDIUM`
  (500), `SEMIBOLD` (600), `BOLD` (700), `EXTRA_BOLD` (800), `BLACK` (900).
  Document explicitly that valid weights outside a font's variable range (e.g.
  `1000` on Noto's `100..=900` `wght` axis) clamp to the font's supported axis
  extent during shaping.
- **`FontStyle` (or `FontSlant`):** `Normal`, `Italic`, `Oblique` (prefer a
  fixed default oblique angle in T3 to keep validation and cache keys simple; if
  custom angles are added later, bound them away from ±90° singularities and
  document the sign convention vs. OpenType `slnt`).
- **`FontWidth` (optional alongside weight):** Validated percentage or standard
  stretch presets matching Noto's `wdth` (`62.5..=100`).
- **Decorations (`Underline`, `Strikethrough`, optional `Overline`):**
  Three-state inheritance on `TextSpan` — **Inherit**, **None** (explicitly turn
  off a whole-text decoration on a sub-span), or **Enabled** (with optional
  `TextColor` override). Document that an inherited decoration color follows the
  span's resolved foreground color.

#### Whole-text formatting API and `TextOverflow::Ellipsis`

- Introduce a lightweight `TextFormat` (implementing `From<TextStyle>`) carrying
  `style`, `weight`, `slant`, and decorations.
- Accept `impl Into<TextFormat>` across every public preparation entry point so
  existing `TextStyle` callers keep compiling and custom widgets share the exact
  same path as built-in widgets:
  - `MeasureContext::{text, rich_text, fitted_text, paragraph}`
  - `Painter::{text, rich_text}`
  - `EventContext::{text, paragraph}`
  Preserve each context's distinct dependency-tracking rules (layout vs. paint
  vs. none).
- Define `.style(TextStyle)` semantics explicitly on `TextFormat` (sets base
  typography role/size while preserving explicit weight/slant/decoration
  overrides, or replaces — choose one and document it).
- **Preserve formatting across all internal `TextRequest` derivations:** Audit
  every site that constructs a fresh `TextRequest` (`prepare_plain`,
  `plain_shape`, `fit_whole` in `crates/pert-ui-runtime/src/text.rs`) so
  measurement, candidate width checks and final rasterization never drop
  weight, slant or decorations.
- **`Label::prepare` and icon slots:** Whole-label `TextFormat` flows through
  every stage of `Label::prepare` (measuring icon/gap reservations, fitting
  plain text, rebuilding adorned `RichText`, preparing and retrying on overhang)
  while leaving icon typography unchanged. Explicitly styled `RichText` spans
  keep the documented clipping contract unless rich-text truncation is
  separately designed. `RichText::as_plain()` must return `None` whenever a span
  sets any weight, slant or decoration override.
- **Layout stability vs. typography correctness:** Bold and italic can
  legitimately change glyph advances, wrapping, ascenders/descenders and raster
  overhang. Application layout stability (keeping row heights and adjacent
  columns fixed when selection toggles bold) belongs to reserved column widths,
  constrained rows or measuring both states in the consumer fixture, not an
  unconditional promise of `FontWeight`.

#### Shaping, synthesis and rasterization

- **Variable axes & multi-face matching:** Push `StyleProperty::FontWeight` and
  `StyleProperty::FontStyle` (and `FontWidth` if included) in `build_parley`.
  Preserve the `tabs.rs` compile-time `MAX_STYLES <= u16::MAX` invariant (multiple
  properties on existing span ranges do not multiply final style runs; re-verify
  if T4 introduces independent ranges).
- **Synthetic oblique (`Run::synthesis().skew()`):** Apply the baseline x-shear
  (`x' = x + y * tan(θ)`, converting `fontique`'s degree angle with the exact
  sign convention, and **never** double-applying skew when a variation `ital` or
  `slnt` axis already supplies slant) in:
  1. `RunRasterizer::placement` (`Scratch::bounds`) and `RunRasterizer::render`
     (`Mask::transform`) in `crates/pert-ui-runtime/src/text/raster.rs`, and
  2. outline flattening (`Outline::flatten` / `ZenoPen`) in
     `crates/pert-ui-runtime/src/text/raster/tiles.rs` for `ParagraphLayout`.
  Verify placement/render equivalence across TrueType, CFF and variable fonts
  (do not assume hinting leaves x-coordinates untouched).
- **No faux bold by default:** `skrifa::ScalerFont` and `zeno` have no
  morphological outline emboldening; document clearly that single-face static
  fonts without a `wght` axis or sibling bold face render at their native
  weight.

#### Text decorations across `TextLayout`, `ParagraphLayout` and `Document`

- **Shared extraction routine:** Build one decoration-extraction pass operating
  on the finalized `parley::Layout` and call it from **both**
  `TextService::shape` (`TextLayout`) and `TextService::paragraph`
  (`ParagraphLayout`), returning `Arc<[DecorationLine]>` (counted in both
  `PreparedCache` and `ParagraphCache` byte budgets).
- **Metric selection:** `GlyphRun::span_metrics()` exposes only ascent, descent
  and x-height; obtain `underline_offset/size` and `strikethrough_offset/size`
  from the primary font's `FontMetrics` (converting font-coordinate y-up sign
  conventions around the baseline, falling back cleanly if a font reports zero
  or non-finite thickness, and defining merge rules across mixed-size spans).
- **Painting via `Painter::fill_line`:**
  - Draw decorations in both `TextLayout::paint_turned` and
    `ParagraphLayout::paint` (with viewport clipping in paragraphs).
  - Define placement for **every** `placed_parts` branch: snapped `PhaseLine`,
    vertically snapped `LineMask`, unsnapped `QuarterTurn` (transforming
    rectangles with `turn.place`), and stretched/view-transformed text,
    including non-binary scales (`0.9`, `1.1`) and canvas-origin offsets.
  - Guard against very short fragments (`width < thickness`) where `fill_line`
    would otherwise treat horizontal length as thickness, and skip zero-width
    or zero-thickness fragments.
  - Explicitly define and test `HiddenTab`, inline icons and `RichText::gap()`,
    hanging whitespace, canvas-bounds extension/clipping, and shadow behavior in
    `TextLayout::paint_shadow_turned`.
- **Decoration color invalidation:**
  - A theme `Palette` change of a `ColorRole` repaints without reshaping
    (`TextColor::Role` resolves at paint time).
  - Changing a component's own decoration color specification (literal-to-literal
    or role-to-role, e.g. `.underline_color(red)` → `.underline_color(blue)`)
    must **never** leave stale colors in a retained layout: either pass whole-
    component decoration colors at paint time (like `Label`'s foreground color)
    or reprepare the layout on reconciliation.
- **`Document` (`pert-ui-extras`):** Adding `DocumentDecoration::Strikethrough`
  is paint-only but requires full batch support (validation, overlap rules,
  visual merging, selection/clipping behavior) and a breaking-change changelog
  note because `DocumentDecoration` is currently a closed enum.
- **`Link` (`pert-ui-widgets`):** Retain `Link`'s dedicated interaction
  underline initially (so hover stays paint-only and never collides with
  underlined rich spans) with an explicit policy for already-underlined spans.

#### Cache correctness invariants

Every cache and signature must distinguish shaping, layout, coverage and paint
identity cleanly:

| Cache / representation | Required invariant |
|---|---|
| `Resolved`, `ResolvedSpan`, `Key` | Include effective weight, slant, width and decoration settings, including empty-line defaults and span inheritance. |
| `PreparedCache::find_plain` | Match the complete applicable whole-text `TextFormat` on the borrowed fast path. |
| `key_hash`, `entry_key_hash` | Produce identical hashes for equivalent plain and resolved keys. |
| `signature_hash`, `find_signature` | Preserve full equality checks; on a signature hit in `TextService::shape`, recompute decoration geometry when line/width geometry changed, and keep mask reuse independent of paint-only changes. |
| `FitKey` | Include every advance- or bounds-changing property (font/family, size, weight, width, slant, scale, width, overflow). |
| `RasterRun`, `PhaseGlyphKey`, `tiles::Descriptor` | Include actual face `(data.id(), index)`, normalized variation coordinates **and** effective synthetic skew. |
| `PhaseLineKey` | Verify `phase_parts` canvas-origin adjustment remains exact if decoration bounds grow the canvas without changing glyph ink. |
| `ParagraphLayout::ShapeKey` | Include effective paragraph `TextFormat` (and any system-fallback generation). |
| `ParagraphLayout::TileKey` | Existing ink identity isolates independently prepared paragraphs; account for retained decoration storage in `ParagraphCache` budgets. |

## Execution order and slices

Each slice lands on its own branch with rustdoc, manual updates, `CHANGELOG.md`,
`api/` updates, the required checks from [AGENTS.md](../../AGENTS.md) and an
independent review. New crates are also added to the workspace, CI,
`api/generate.sh`, [docs/architecture.md](../../docs/architecture.md) (with its
package diagram) and packaging checks.

### Sequence

```text
Phase 1 (Decouple Noto, availability model & family-aware registry)
  F1 -> F2a -> F2b -> F3

Phase 2 (Typography & system fonts can advance in parallel after F2b/F3)
  Typography track:    T1 -> T2 -> T3 -> [T4 optional]
  System-font track:   [C1 architecture decision] -> F4 -> [Joint Checkpoint] -> F5
  Icon track:          I1 (independent) -> I2 (coordinate with F2b identity & F5 size check)
```

---

### Track F: Font decoupling and font sources

#### F1. Extract `pert-ui-noto`

1. Move `NotoSans.ttf`, `NotoSansMono.ttf`, their SIL OFL licenses and asset
   documentation into a new `crates/pert-ui-noto` crate exporting documented
   static constants (`SANS`, `SANS_MONO`), with no dependency on
   `pert-ui-runtime`.
2. Depend on `pert-ui-noto` from `pert-ui-runtime` temporarily so public
   behavior and captures stay byte-for-byte identical.
3. Add `pert-ui-noto` to workspace `Cargo.toml`, CI, `api/generate.sh`,
   packaging checks and [docs/architecture.md](../../docs/architecture.md).

#### F2a. `FontSource::fixed`, role availability and lifecycle

1. Replace hardcoded `BundledFont` indices in `Registry`, limits and fallback
   order.
2. Add `FontSource::fixed`, `Runtime::with_fonts`, `App::fonts` (deferred
   runtime creation / pre-init source configuration, last call wins) and
   complete `Option`-based role availability / atomic `change_default` /
   icon-only decoupling from text roles (Noto remains the default until F5).
3. Define startup `NoFont` behavior and `finish_runtime` cleanup order; test
   repeated `App::fonts` calls, invalid font data, role changes/resets with
   live `default_font_binding`s, icon-only content without text roles, multiple
   windows and two runtimes with different sources.

#### F2b. Multi-face families and atomic resource accounting

1. Introduce `FontFamilyId` alongside exact-face `FontId`, atomic multi-face
   family registration (validating all faces and rejecting duplicate attributes
   before mutating `fontique::Collection`), and separate family/face/byte
   budgets.
2. Preserve exact-face `IconGlyph` validation and the guarantee that
   registration alone changes neither defaults nor fallback.
3. Test invalid final faces (unchanged registry and `fontique` state), duplicate
   styles, boundary budgets, shared `FontData` accounting, ellipsized labels and
   text fields.

#### F3. Explicit Noto pinning for reference tests, doctests & non-Noto verification (Done, 2026-12-21)

1. Pinned `pert-ui-noto` explicitly in reference tests (`pert-ui-runtime`,
   `pert-ui-cpu` oracle, `pert-ui-wgpu` CPU/GPU parity and smoke tests,
   `pert-ui` presentation/editing reference tests, `pert-ui-extras` control
   tests, `layout_checks`), gallery screenshots/sessions/checks, native smoke
   checks and all headless example sessions (keeping windowed examples on the
   default source).
2. Audited and classified workspace doctests: fontless-safe (no text flush),
   general UI (any available font, kept clean for first-time readers) and
   font-/capture-/metric-dependent doctests (explicitly pinned to `pert-ui-noto`
   with `pert-ui-noto` in crate `dev-dependencies` for packaged doctests).
3. Added a pinned non-Noto test pass (synthetic curved TrueType font + CFF
   curves) and resolved both 2026-12-16 findings (`Outline::render` fixed-point
   tile-seam fix in `tiles.rs`, and neutral-luminance pixel agreement in
   `turned_label_shadow_follows_the_turned_text`).

#### F4. Opt-in `pert_ui::system_fonts()` (Implemented 2026-12-21; Linux checkpoint verified, Windows/macOS deferred)

1. Implement the approved C1 boundary: add an OS-free `host::FontDiscovery`
   contract and `FontSource::with_discovery` in `pert-ui-runtime`, and add a
   new `pert-ui-system-fonts` crate (wired into `pert-ui`'s `system-fonts`
   feature, implied by `native`, while leaving `--no-default-features` and
   headless `cpu` OS-service-free) using `fontique/system` with
   `fontconfig-dlopen` on Linux, keeping system scanning off for
   `FontSource::fixed` and `FontSource::none`.
2. Implement pure-Rust seek-based SFNT face extraction for `.ttc`/`.otc`
   collections (splitting Fontconfig `FC_INDEX` bits, omitting `DSIG`,
   recomputing `head.checkSumAdjustment`, bounded reads before allocation) and
   atomic synthetic-family admission, plus the **drawable-glyph cluster
   fallback algorithm** (`.notdef` + covered-blank range overrides across both
   `TextLayout` and `ParagraphLayout`, excluding `sbix`/`CBDT`/`CBLC` at
   admission while allowing `COLR`+`glyf`, preserving selection/editing
   geometry, ligatures, ZWJ sequences, variation selectors, combining marks,
   spaces and tabs).
3. Implement session-stable memory pinning, explicit custom vs. system budgets,
   `fallback_generation` cache keying, `pert_ui::system_fonts()`, post-initializer
   startup checks in `App::run` / `App::headless`, structural + subprocess
   reference-test guards (with positive control), and a gallery `--fonts
   noto|system` switch (fixing labels that hardcode "Noto").
4. **Joint evaluation checkpoint before F5** on Linux, Windows and macOS:
   - Fixed-source isolation with `system-fonts` compiled in (including Cargo
     feature unification across consumers),
   - Empty Fontconfig, missing Fontconfig library (where dynamically testable)
     and partial role availability,
   - Windows and macOS startup, mixed-script drawing, multi-index/large files
     (including measuring `PingFang.ttc` and `msyh.ttc`),
   - True bold/italic matching and synthetic slant, CPU/GPU parity, editable
     text and visible-ink evidence,
   - Explicit disposition of the `fontique` unwraps in `backend/dwrite.rs:54`,
     `backend/coretext.rs:181` and `backend/fontconfig.rs:678`.
   - Keep the deferred Linux IME composition check tracked separately.

#### F5. System fonts as the default (Implemented 2026-12-21 on Linux; Windows/macOS execution deferred under `NATIVE-06`)

1. Switch `App::new()` (including `.headless()`) to default to
   `pert_ui::system_fonts()`, remove `Runtime::new()`, `Default for Runtime`,
   `Default for FontSource` and `FontData::bundled` (leaving explicit
   `Runtime::with_fonts(...)` so `pert-ui-runtime` stays OS-service-free under
   C1), and move `pert-ui-noto` to `dev-dependencies` of `pert-ui-runtime`.
2. Update [docs/architecture.md](../../docs/architecture.md),
   [docs/rendering-platform.md](../../docs/rendering-platform.md), the guide and
   package READMEs.
3. Verify an external minimal release binary directly for **absence of Noto**
   (and full Material Icons after I2), record stripped release binary size and
   dependency graphs, and update "Script coverage beyond the bundled fonts" in
   [follow-ups.md](../follow-ups.md) (also correcting its stale claim that
   registered fonts have no fallback).

---

### Track T: Typography and text decorations

#### T1. Whole-text `TextFormat` and `FontWeight` (Done, 2026-12-21)

1. Added validated `FontWeight` (`1.0..=1000.0`, `TextError::InvalidWeight`),
   `TextFormat` (`From<TextStyle>`, `with_style` preserving overrides per M6)
   across `MeasureContext`, `Painter`, `EventContext`, `TextSpan`, `Label` and
   `SelectableText` (`FontWidth` deferred).
2. Threaded `TextFormat`/`FontWeight` through `build_parley`,
   `RichText::as_plain`, `Resolved`, `ResolvedSpan`, `TextRequest`
   (`prepare_plain`, `plain_shape`, `fit_whole`), `PreparedCache`, `FitKey`,
   `ParagraphLayout::ShapeKey`, `Label::prepare` (including icon slot retries)
   and `SelectableText` reconciliation/preparation.
3. Added tests for variable weights (`100..=1000` with clamping above Noto's
   `900`), static multi-face bold, single-face static no-faux-bold,
   `TextOverflow::Ellipsis` / `MiddleEllipsis` with and without icon slots,
   `SelectableText` selection/copy/reconcile, reserved-column/row stability at
   100% and 125% zoom, and full cache isolation.

#### T2. Text decorations (`Underline`, `Strikethrough`) (Done, 2026-12-21)

1. Added three-state per-span decoration inheritance (`Inherit` / `None` /
   `Enabled(TextColor)`) on `TextSpan` (`underline`, `underline_color`,
   `underline_color_role`, `strikethrough`, `strikethrough_color`,
   `strikethrough_color_role`) and whole-text decoration builders on
   `TextFormat`, `Label` and `SelectableText` (`Overline` deferred).
2. Implemented shared `DecorationLine` extraction in `text/decorations.rs` for
   both `TextLayout` and `ParagraphLayout` using `FontMetrics`, painting via
   `Painter::fill_line` (with short-fragment `fill_rect` guard) across
   `PhaseLine`, `LineMask`, `QuarterTurn`, view-stretched text and scales
   `0.9..=2.0`, excluding hanging whitespace, inline icons and gaps, merging
   across non-hanging tabs, and keeping `paint_shadow` glyphs-only.
3. Added `DocumentDecoration::Strikethrough` in `pert-ui-extras` (validation,
   non-overlap, visual merging, selection/clipping, changelog breaking note)
   and documented `Link`'s paint-only interaction underline policy.

#### T3. Italic and oblique (`FontStyle`) (Done, 2026-12-21)

1. Added `FontStyle` (`Normal`, `Italic`, `Oblique`) to `TextFormat`,
   `TextSpan`, `Label` and `SelectableText`, pushing `StyleProperty::FontStyle`
   in `build_parley` and updating `PreparedCache`, `FitKey` and `ShapeKey`.
2. Implemented 14° clockwise baseline x-shear from `Run::synthesis().skew()`
   inside `ZenoPen` (shared by `RunRasterizer::placement`,
   `RunRasterizer::render`, and `tiles::Outline::flatten` for `ParagraphLayout`),
   keyed in `RasterRun`, `PhaseGlyphKey` and `tiles::Descriptor` without
   double-skewing true italic or variable slant faces.
3. Verified placement/render equivalence across TrueType, variable weight and
   CFF, multi-face true italic and bold-italic selection, synthetic oblique
   overhang and ellipsis truncation, icon slant isolation, `QuarterTurn` and
   both raster modes (`NotoSans-Italic.ttf` and variable `ital`/`slnt` axis
   fixtures remain optional for later asset additions).

#### T4. Extended typography (Deferred, 2026-12-22 — tracked in [follow-ups.md](../follow-ups.md))

Take up only for demonstrated consumer needs:
- `LetterSpacing`, `WordSpacing`, OpenType `FontFeatures` (`tnum`, `smcp`,
  `liga`), line-height overrides and multi-line text alignment.
- Wavy/dashed diagnostic underlines via `Painter::stroke_path`.
- Span-styled `ParagraphLayout` for bold/italic syntax highlighting in
  `Document` (revisiting `NumberKey`, retained view geometry and font identity
  comparisons in `crates/pert-ui-extras/src/document/control.rs`).
- Named installed fonts (`system_font("Inter")`).

---

### Track I: Icon packs (Done, 2026-12-21)

#### I1. `pert-ui-material-symbols` (Done, 2026-12-21)

1. Built the static subsetted font from pinned upstream commit
   `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7`: Outlined, `opsz` 24, `wght` 400,
   `GRAD` 0, `FILL` 0 (778,292 bytes vs. 10,744,832 bytes upstream, generated
   with `hb-subset` 15.0.0).
2. Checked in the font, unmodified codepoints catalog, Apache 2.0 license,
   `generate.sh` script and asset README (commit, hashes, tool version and
   Apache 2.0 section 4(b) modification notice); no build runs the script.
3. Added `MaterialSymbols::{register, icon, font, names, codepoint}` with full
   catalog resolution, unknown-name rejection, closed-runtime refusal,
   foreign-runtime refusal, zero duplicate registration on lookup,
   register-once lifecycle enforcement and coexistence tests with built-in
   icons and custom fonts.
4. Added Material Symbols alongside built-in roles on the gallery's Fonts &
   icons page and verified rendered output at 100, 125, 150 and 200% scale in
   dark and light themes.

#### I2. Smaller built-in icon font and `pert-ui-material-icons` (Done, 2026-12-21)

1. Subsetted `pert-ui-runtime`'s built-in icon font to
   `MaterialIconsOutlined-Builtin.otf` containing only `Icon::ALL` glyphs
   (6,080 bytes vs. 339,168 + 38,739 bytes previously), with a reproducible
   `generate-builtin.sh` script and byte-for-byte parity tests verifying
   identical measured size, draw bounds and rendered mask pixels for every
   `Icon` role across scales 1.0–2.0.
2. Moved the unmodified full Material Icons Outlined font and catalog into
   `pert-ui-material-icons` (`MaterialIcons::{register, icon, font, names, codepoint}`),
   removed `FontManager::material_icon`, generalized `FontError::UnknownIcon`,
   and migrated the interval editor, gallery, native font smoke check, guide
   and integration tests.
3. Verified both icon packs coexisting in one runtime and verified that the
   facade `pert-ui` carries no runtime dependency on either icon pack (full
   external minimal binary verification remains paired with F5).

## Typography regression matrix

Verify T1–T3 across focused fixtures covering:

- Regular, bold, true italic, synthetic oblique and combined bold italic.
- Variable fonts, static multi-face families and single-face fonts.
- Plain, rich, fitted (`Ellipsis` and `MiddleEllipsis`, with and without icon
  slots), `ParagraphLayout` (including oversized paragraphs) and
  `SelectableText` (preserving selection and copying).
- Both rendering modes (`PhaseLine` and `LineMask`) and both renderers (CPU and
  GPU).
- Tabs (`HiddenTab` and ligated tabs), bidi text, combining sequences, inline
  icons and gaps.
- Cold and warm caches, signature hits, LRU eviction, theme palette changes,
  literal/role decoration color changes and role replacement.
- Fractional and non-binary scales (`0.9`, `1.0`, `1.1`, `1.25`, `1.5`, `2.0`),
  `QuarterTurn`, shadows and clipped overhangs.

## Open decisions

| Question | Suggestion |
|---|---|
| Where does OS font discovery live (C1)? | **Settled (2026-12-21):** dedicated `pert-ui-system-fonts` adapter crate (re-exported as `pert_ui::system_fonts()` via `system-fonts` / `native`) over an OS-free `pert_ui_runtime::host::FontDiscovery` contract, keeping `pert-ui-runtime` OS-service-free. |
| Startup availability when only `Body` is found and `Monospace` is absent (C3) | **Settled (2026-12-21):** require both `Body` and `Monospace`. |
| `TextFormat::with_style(...)` behavior on existing overrides (M6) | **Settled (2026-12-21):** replace base `TextStyle` while keeping explicit overrides (weight, and future slant/decorations). |
| Should `TextLayout::paint_shadow` cast shadows from underline and strikethrough? | **Settled (2026-12-21):** glyphs and inline icons only; underline and strikethrough decorations do not cast shadows. |
| Should `pert-ui-noto` include `NotoSans-Italic.ttf`? | Yes as an optional constant (`SANS_ITALIC`) once Noto is out of the runtime, so reference/fixed-font apps can opt into true italic without inflating other binaries. |
| Should `Runtime::new()` use system fonts too after F5? | **Amended (2026-12-21, three-agent consensus):** No — under C1 `pert-ui-runtime` stays OS-service-free. In F5, `App::new()` (including `.headless()`) defaults to `pert_ui::system_fonts()`, while `Runtime::new()`, `Default for Runtime` and `Default for FontSource` are removed in favor of explicit `Runtime::with_fonts(...)` (`FontSource::none()`, `FontSource::fixed(...)`, or `pert_ui::system_fonts()`). |
| Icon pack lookups as strings or typed constants? | Strings (as in `material_icon`) to avoid ~4,300 generated public items. |
