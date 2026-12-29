# Rendering and platform contract

This document describes coordinates, presentation and supported native
boundaries. [Architecture](architecture.md) explains package ownership;
[verification](verification.md) lists what has actually run on native systems.

## Coordinates and drawing

Component layout and `Painter` geometry use logical pixels. A `Viewport`
connects logical size and physical scale; UI zoom and monitor DPI scale text,
icons, spacing and hit regions together. Explicit transforms map content while
input and clipping follow the same spaces. Changing a viewport's raster
scale requires a finite positive value.
An explicit physical extent must be zero on exactly the same axes as the
logical size. Both `Viewport::with_scale` and `Viewport::with_physical` return
a geometry error on invalid input. Fractional scale may place boundaries
between device pixels. The renderer preserves ordered clipping and alpha
composition rather than silently rounding application coordinates.
Positive `Painter::stroke_shape` outlines have a minimum rendered width of one
physical pixel. This keeps straight sides of thin control borders visible when
zoom falls below 100%, without moving layout or snapping the whole interface.
Built-in controls draw a single inward focus stroke in `FocusRing` at
`FocusWidth`. This applies to pressed, selected and gradient-filled controls
as well. The frame can include the stroke in its own border or use
`Painter::focus_ring`. The built-in palettes distinguish focus from the
pressed fill. Custom themes should preserve this distinction.
`Painter::focus_contrast` and `Painter::focus_contrast_on` are explicit
drawing tools for custom artwork only. Space previously occupied by an
inner stroke remains clear so focus, text and hit bounds stay stable.

`Painter::fill_line` gives a thin straight line the same guarantee: the
thinner side is rounded to whole physical pixels, at least one, about the
line's center, so a separator shows and has one thickness wherever it lies.
Built-in separators and underlines (including the IME composition underline)
use it. The text caret keeps the editor's own placement, a tab strip's
divider stays a plain rectangle that the tab shapes meet by the shared
pixel-center rule, and split and docked tool-window divider lines stay plain
rectangles aligned to their grips.
Filled rectangles, vector strokes, text and images retain their own sampling
rules.

`Painter::draw_shape` records a rounded or cut rectangle as one
`DrawCommand::DrawShape`, whose coverage a renderer computes per pixel from
the geometry, so no coverage is rasterized, cached or uploaded for it. Such a
shape has rules of its own:

- **Edges follow the solid rectangle's pixel-center rule.** A rectangle's
  edges snap to physical pixels exactly as `FillRect`'s do, so a shape and a
  filled rectangle with the same bounds cover the same pixels on their
  straight sides. This is a deliberate exception to the sentence above about
  not rounding coordinates; arcs and triangles keep sub-pixel placement.
- **A border is whole physical pixels,** the width rounded to nearest and at
  least one for a positive width. At scale 1 a width of 1.49 is one pixel
  and 1.5 is two.
- **Corners use a one-pixel distance ramp,** and sizes that do not fit their
  rectangle are scaled down together as CSS does, so one corner may take a
  whole side.
- **Fill and border are one silhouette:** the border lies over the fill and
  the edge coverage is applied once, so no background shows between them.

`fill_shape`, `stroke_shape`, the focus ring, `stroke_arc` and
`fill_triangle` record the same command, one per call. A fill and a stroke
recorded by two calls are two silhouettes, each antialiased on its own; only
`draw_shape` composites them as one. A built-in widget that fills a
rounded or cut rectangle and outlines the same one directly afterwards uses
`draw_shape`. Where something is drawn between the two, they stay two
commands: a caption under a focus ring, or the children of a bordered
container, a view, a toolbar or a floating window, which fill in `paint`
and stroke in `paint_foreground`. Such a pair has the same geometry and so
the same outer coverage, composited twice. Arcs and triangles keep sub-pixel
placement and are antialiased by the same one-pixel distance ramp; an arc's
width is not snapped, and an arc narrower than one physical pixel fades with
its width. `PreparedShape`'s rustdoc holds the preparation steps and the
distance and coverage formulas, which are the definition. A fill
whose corners all have size zero stays a `FillRect`. Composition drops a
shape its clip removes whole, as it drops a rectangle. Composition records shape
geometry without rasterizing it. Both renderers draw `DrawShape` from the same prepared parameters
(`PreparedShape`): the CPU renderer evaluates the reference per pixel, and
the wgpu renderer evaluates the same formulas in its fragment stage from
records in a storage buffer, which needs core wgpu features only. Both
skip evaluating much of a rectangle's uniform pixels. A snapped edge is a
whole pixel, so a pixel no corner reaches has coverages of exactly 0 or 1:
the CPU renderer draws a row's border and interior there as runs, leaves out
what lies outside, and near a corner fills `PreparedShape::solid_run` and
evaluates only the rest. The wgpu renderer draws a `PreparedShape::solid_box` of 4096 pixels or more as a quad of one
color through its fill pipeline and evaluates the strips around it, unless
its fill or border is a gradient. The
wgpu renderer evaluates a rectangle with a smaller box, or none, over its
whole span, interior included, since such a box would cost more as a draw
of its own. Runs and boxes are conservative, so some uniform pixels are
still evaluated; a rectangle whose corners reach every row has no box. A
run or a large box where nothing is drawn, as inside a frame without a
fill, is skipped.
A frame whose records exceed the device's storage buffer binding size fails
with `LimitError::ShapeRecords`.

`Painter::shadow_shape` records an analytic outer box shadow as one
`DrawCommand::DrawShadow`, prepared per frame with `PreparedShadow::new` and
evaluated per pixel by both renderers without blur passes or cached shadow
masks. A zero blur radius snaps edges and matches `DrawShape` coverage; a
positive blur radius keeps unsnapped edges, mixes an antialiasing floor of
`0.35` physical pixels in quadrature with `blur_radius * scale * 0.5`, extends
the span by `ceil(4σ)` physical pixels so linear-to-sRGB tails fade below
`0.5/255` even for an opaque glow on black, and integrates the exact per-corner
`Shape` (square, round or cut) with closed-form `erf` on flat and x-gated
regions and 8-point Gauss-Legendre quadrature on corner bands. Large uniform
interiors use `PreparedShadow::solid_box` (fill quad on wgpu, uniform run on
CPU). Unlike ordinary commands, `DrawShadow` clips against the recording
component's inherited ancestor clip rather than its own allocated bounds so
outer shadows extend into surrounding space while staying clipped by enclosing
containers, scroll areas, explicit `Painter::with_clip` and the viewport. The
wgpu renderer uses a dedicated storage buffer and pipeline (`shaders/shadows.wgsl`),
leaving `shaders/shapes.wgsl` unchanged and reporting `LimitError::ShadowRecords` if
records exceed the binding limit. Built-in elevated surfaces (popovers, menus,
selects, dialogs, toasts, decorated floating windows and floating tool-window
frames) draw shadows in `ColorRole::Shadow`; setting that role to a
transparent color disables them.

`Painter::inner_shadow_shape` records a `ShadowCaster::InnerShape` after the
fill. Its ordinary component clip and sharp snapped shape bound the result,
including in isolated layers. `PreparedShadow::inner` prepares a translated
hole with opposite spread in that same pixel span. Positive spread thickens
the shaded rim. A missing hole shades the whole shape. Zero blur subtracts
the sharp hole coverage, floored at zero, avoiding a coincident-edge seam.
With blur the snapped receiver coverage multiplies one minus unsnapped hole
coverage. Both renderers normalize the vertical quadrature weights to the
Gaussian integral over each corner band to avoid a faint interior tint.
The wgpu shadow record now occupies
128 bytes including the optional receiver boundary, so fewer shadows fit
the same storage binding. A gradient still suits a single straight edge.

Coverage shadows cast the same `Shadow` (offset, blur radius, spread) from
any coverage rather than a shape: `Painter::shadow_mask` and
`shadow_mask_turned` from a `MaskImage`, `Painter::shadow_path` from a filled
or stroked `Path`, and `TextLayout::paint_shadow` / `paint_shadow_turned` and
`Label::shadow` / `shadow_role` from text, whose spans and inline icons cast
one combined mask. They are recorded as `DrawShadow` with a
`ShadowCaster::Mask` or `ShadowCaster::Vector` caster, clipped like box
shadows, and lowered by the `VectorRasterizer` both renderers use into an
ordinary `DrawMask` tinted with the shadow's color. Unblurred coverage
uses `MaskBlend::Linear`. A blurred mask stores the square root of coverage
in each byte so faint glows fade smoothly over dark backgrounds. Both
renderers apply `MaskBlend::Squared` after bilinear filtering and before
multiplying the paint by coverage. wgpu refuses unlowered coverage shadows.
The derivation runs in physical pixels with a Euclidean spread (a 5×5 chamfer
distance with coverage-placed edges, so a spread rounds corners a box shadow
keeps square), then a separable Gaussian blur of the shared
`σ = hypot(blur_radius · scale · 0.5, 0.35)`, directly up to σ = 4 and on a
reduced grid above, so its cost does not grow with the blur. A mask is
derived at its own pixels, each axis by its own stretch, and a vector from
its coverage over the clip grown by the shadow's reach, so geometry outside
the window still casts into it. An unblurred mask shadow moves by whole frame
pixels; an unblurred, unspread path shadow is the path drawn at the offset.
Derived masks are cached by their source and parameters for the frames that
use them, like vector coverage. Derived coverage is held in 8-bit linear
steps, so over a very dark background the faintest tail of a light glow
shows them (up to 13/255 in sRGB at its first step), where an analytic box
shadow fades smoothly; dark shadows over light backgrounds agree with the
box within 2/255.

Disabled framed Buttons use Surface fill, Muted content and an inward Outline
at BorderWidth, sharing the inactive field frame. Framed Menu triggers with no
available items inherit it, and so do disabled Select and MultiSelect anchors,
through one shared frame routine. Frameless disabled buttons omit fill and outline.
The roles are shared with panels, fields and supporting text; Button overrides
affect enabled action surfaces. Zero BorderWidth omits the stroke, while a
stroke reaching half the smaller extent fills the silhouette. These paint
choices do not change layout, permissions or input admission.

Color inputs are straight linear RGBA; drawing blends premultiplied color in
linear light and stores RGB through the sRGB attachment encoding. Custom hosts
may override a window's composed `DisplayList::background` independently of
the active theme via `HostIntegration::set_scene_background` (for example to
clear an overlay target to transparent black while preserving
`ColorRole::Background` for widgets). Native surfaces
prefer opaque compositor alpha: the background retains its RGB with alpha one.
If opaque is unavailable, premultiplied compositor alpha is required and the
background is premultiplied before clear. Other compositor alpha policies are
rejected rather than inferred. Surface recreation retains and validates the
selected alpha policy. Offscreen captures always preserve background alpha with
linear-premultiplied RGB encoded as sRGB, independently of native presentation.
The wgpu renderer asks for `UNRESTRICTED_BYTES_PER_ROW` where the adapter has
it, so a capture's read-back buffer holds exactly its pixels; without it, rows
are padded to wgpu's 256-byte copy alignment and the padding is dropped after
mapping. No drawing depends on the feature.
PNG encoding converts that linear-premultiplied representation to straight color;
it does not divide the encoded sRGB bytes directly.

## CPU rendering

`pert-ui-cpu` interprets the same `DisplayList` as the GPU renderer, through its
public accessors, and produces a `FrameImage`. It serves the runtime's capture
requests headlessly, so window, region, component and path screenshots work
without a display or GPU, and serves as the automatic Canvas 2D software
fallback for browser sessions in `pert-ui-web`.

Before allocating RGBA8 pixels, hosts and renderers can call
`FrameImage::required_bytes(width, height)` with physical dimensions.
A zero dimension returns zero bytes. The host then suspends presentation.
A completed frame still requires two positive dimensions.

At full coverage the CPU renderer writes opaque gradient fills directly as
sRGB bytes. `Gradient::sample_opaque_srgba8` shares stop selection and
interpolation with `Gradient::sample`. For each frame-anchored dither phase,
it finds the linear input that reaches each byte boundary after the reference
sampler's rounding steps. A shared index narrows each lookup to two threshold
comparisons. Partial coverage and translucency still blend in linear light.
An opaque solid border covering an entire run skips fill sampling.
`Gradient::sample_opaque_srgba8_row` returns the same bytes for a run. In a
padded diagonal ramp between opaque stops it selects the stops once for all
pixels clear of a stop, and samples the pixels near one individually, where a
tie may decide the color. It evaluates each pixel's phase from its own
coordinates, never from the previous pixel.

Horizontal and vertical ramps repeat after eight pixels on the perpendicular
axis. The renderer can copy the encoded rows or columns within a draw,
including inside a layer band. Between frames it can retain one opaque
linear fill outside isolated layers. Eligible rectangles need a clipped
RGBA span of at least 64 KiB whose encoded pixels fit 8 MiB after accounting
for repetition. The renderer ranks them by solid interior area capped at the
number of pixels in a single repeating tile for axis-aligned ramps. A border
that consumes the entire shape leaves no eligible interior.

Reuse requires the same prepared shape, gradient value and physical mapping.
Only fully covered runs with zero border coverage are copied. The renderer
releases the buffer when no candidate remains or when capacity exceeds twice
the new requirement. Failed reservations fall back to direct sampling.

### Software presentation

With the `desktop-cpu` feature an application can call `App::software_rendering`
(or omit `desktop` so every window presents on the CPU without compiling wgpu).
Every native window then presents frames rendered by `CpuRenderer` through
softbuffer, and no GPU adapter or device is created. It is opt-in and chosen
once before `run`: an unsupported GPU still fails explicitly, and nothing
switches renderers during a session. Each presented frame is rendered whole on
the UI thread, as an opaque surface: the clear uses the background's RGB at
full alpha, as an opaque GPU surface does, and the sRGB bytes are packed into
softbuffer's `0x00RRGGBB` pixels. Transparent native windows are not offered.
Captures render separately with the background's alpha kept, so a capture
follows the same contract on either path.

Input, IME, focus, scale, captures and native windows go through the same
host as with the GPU. Only the presenter differs, behind an internal seam in
the platform layer; no backend type reaches the public API. A window whose
frame would exceed `FrameImage::MAX_BYTES` stays unpresented and reports
`LimitError::FrameSize` through the error policy, as an oversized GPU surface
reports `SurfaceExtent`. There is no device loss to recover from. On Linux the
presentation uses Wayland shared memory; X11 is not supported here either.

Its model is the GPU's, written down so that both can be checked against it:

- **Storage.** Each command blends in linear-premultiplied `f32` and stores the
  result as 8-bit sRGB-encoded premultiplied RGBA with linear alpha, so
  translucent overlaps are quantized after every primitive, as the GPU's sRGB
  attachment does. The frame is cleared with the background's RGB multiplied by
  its alpha.
- **Coverage.** Rectangles are not antialiased. A physical pixel is covered when
  its center lies in the half-open span of the logical rectangle times the
  scale, which is the top-left rule. Clips intersect before iteration.
- **Sampling.** Masks and linear images are filtered bilinearly with
  clamp-to-edge addressing at the pixel center, mapped through the command's
  quarter turn. Image texels are decoded from sRGB to linear before filtering.
  Nearest images take the texel under the center.
- **Blending.** Source-over: `out = src + dst × (1 − src.a)`, with fills and
  mask tints premultiplied from straight `Color`, and image texels multiplied
  by the premultiplied tint.
- **Vectors.** A stroke is covered per pixel center from its distance, by
  the reference `PreparedStroke::coverage`, its curves flattened to chords
  within 0.2 physical pixels at the displayed size: the ramp
  `clamp(0.5 − D, 0, 1)` of the smallest candidate distance over the
  stroke's segments, times the stroke's width in pixels when that is below
  one. No mask is built, and the view's eight-pixel cap does not apply.
  Fills are prepared into coverage masks by the runtime's
  `VectorRasterizer::prepare_fills`, with its limits. A fill at its
  displayed size is rasterized on the frame's own pixels, whatever its
  position within one, and its mask lies on whole pixels with one texel
  each, so both renderers read each texel at its center; a fill that moves
  by a fraction of a pixel is rasterized again. Coverage that a magnifying
  view holds below the displayed size, and a mask in a frame whose logical
  size is not a whole number of pixels, are stretched as before. The wgpu
  renderer covers the same strokes from the same records: one quad per
  segment evaluates the reference's candidates into the stroke's region of
  a half-float coverage page, with a maximum blend, in a pass before the
  scene's, and the scene pass draws the stroke's covered tiles from the
  page. The masks `VectorRasterizer::prepare` and `DisplayList::rasterized`
  return for a stroke, for a renderer without that path, hold the same
  reference coverage rounded to eight bits, one texel per pixel of the
  frame the viewport maps to. In a frame up to 16 384 pixels per axis the
  mask's `f32` rectangle lies within 2⁻⁸ of a pixel of the stroke's span
  and carries no clip, the span being cut to it already; in a larger frame
  a mask whose rectangle left the pixel edges keeps the command's clip.
  Drawn by the CPU and wgpu renderers, these masks differ from their own
  strokes by the eight-bit rounding and the placement, measured in linear
  light, besides each frame's own encoding to bytes.
- **Budget.** The frame must fit `FrameImage::MAX_BYTES`, checked before
  allocation; vector preparation keeps its own limits. A refused scene leaves
  the renderer usable.

Byte-identical output across backends is not promised. The CPU renderer is
tested against hand-computed pixels. On hardware it is compared with the GPU in
two tiers. The exact tier (opaque integer-aligned fills in exact sRGB colors,
nearest images and their quarter turns, the opaque clear) must match byte for
byte. The tolerance tier (translucency, bilinear filtering, text, vector
fills, fractional edges and scales, arbitrary linear colors) allows one step
per
channel. One exception is outside both tiers: a rectangle edge within the GPU's
subpixel precision of a pixel center (typically 1/256 pixel) can be snapped
across it by the hardware. That pixel is then covered by one renderer and not
the other, a full color difference. The CPU renderer tests the unsnapped edge.
No shared snapped grid exists yet, so the corpus keeps its fractional edges
away from pixel centers.

Analytic shapes (`DrawShape`) are compared pixel by pixel against the CPU
reference, `PreparedShape::coverage`, which classifies each pixel of a
shape's span:

- **Decided pixels.** A pixel is decided when exact arithmetic settles its
  saturated coverage (`ShapeCoverage::exact_arithmetic`), or when every
  reference distance that applies, the outer one and the inner one of a
  border, is at least half a pixel plus `PreparedShape::PARITY_MARGIN`
  (1/16 pixel) from its boundary. Its coverage is 0 or 1 in both renderers,
  so it belongs to the exact tier with opaque exact-sRGB paints over an
  exact destination, and to the tolerance tier otherwise.
- **Edge pixels** are all the others. They form the edge tier, which allows
  **one step per channel**: the largest difference measured over the shape
  corpus (rounded and cut corners, borders, arcs, triangles and clips at
  sub-pixel phases and scales 1, 1.25 and 2, and geometry up to 65 000
  pixels from its span). A destination that already differed adds its own
  tolerance.
- **No snapped-edge exception.** A shape's span has whole-pixel edges and
  its coverage comes from the formulas, so the hardware's edge snapping
  does not decide any of its pixels, clip edges included.

Strokes are compared the same way against
`PreparedStroke::coverage`: a pixel is decided when its distance is at least
half a pixel plus the margin from zero (`StrokeCoverage::is_decided`), and
an edge pixel otherwise. The stroke corpus (the three joins and caps, open
and closed paths, short segments, a reversal, a straight continuation, a
point, widths from a quarter pixel to twelve, a miter limit of eight, a
translucent stroke, geometry a million pixels away, a clip that cuts
segments, and the frame cutting them, at scales 1, 1.25 and 2; strokes
under a view transform at factors below and above eight; miters thousands
of pixels long at turns close to a reversal under a miter limit in the
thousands) measured one step for edge pixels and kept
decided pixels in the tolerance tier. A pixel on the edge of several
commands may differ by the tier once for each of them, since every command
stores its result in 8 bits; the corpus measured two steps where two
strokes' edges overlap.

The edge tier and the margin are measurements, not proofs: they were set on
Intel UHD Graphics 770 with Mesa on Vulkan, the only adapter available.
Other GPUs, Windows and macOS are missing evidence; a larger difference
there is corrected in the shader or the preparation, up to a bound of four
steps, not by widening the tier silently. Analytic box shadows (`DrawShadow`)
follow the shape exact/edge tiers when `blur_radius == 0`, and place every span
pixel in the one-step tolerance tier when `blur_radius > 0`, with zero change
outside the span. Coverage shadows reach both renderers as the same derived
mask and share the mask tiers.

Isolated layers (`DrawCommand::PushLayer` / `DrawCommand::PopLayer`, recorded
from `Painter::with_shape_clip`, `Painter::with_opacity`,
`Painter::clip_children_shape`, `Component::opacity`, and `Container::clip_shape`
/ `opacity` / `opacity_signal`) render their enclosed commands into a transparent
offscreen target (`RGBA8UnormSrgb` on wgpu, band-striped `RGBA8` sRGB scratch
buffers on CPU) and composite back in linear-premultiplied `f32` with optional
analytic shaped clip coverage (`LayerClip`, evaluated with the same formula as
`DrawShape`) and group `Opacity`. Built-in bordered `Container`,
decorated `FloatingWindow`, and floating `ToolWindows` clip their children to
their rounded corners by default (elided whenever children stay clear of the
corner exclusion regions), and `DragPreview` composites at
`DragPreview::DEFAULT_OPACITY` (`0.85`) unless overridden with
`DragPreview::opacity`. Layer nesting is bounded by
`DisplayList::MAX_LAYER_DEPTH` (16); total layer memory is bounded by
`Renderer::LAYER_BUDGET` (256 MiB across depth-stratified non-PoT sRGB atlas
pages in `pert-ui-wgpu`, and 64 MiB of band-striped scratch memory in
`pert-ui-cpu`), with layer records bounded by `LimitError::LayerRecords`.
Scenes without layers allocate no layer surfaces and execute the unchanged
single-pass root path. In CPU/GPU parity, an exact-tier opaque fill inside an
opacity-`1.0` shaped clip remains exact (zero difference) in decided interior
pixels; because each 8-bit layer composite quantizes once, a tolerance-tier or
edge pixel inside `d` nested layers has a cumulative bound of `prior_tier + d`
steps per channel. [Verification](verification.md#cpu-rendering-cost) records where the
comparison ran and what rendering costs.

## Three transform tools

There is no arbitrary transform stack on `Painter`. Rectangular clipping,
half-open hit regions and prepared coverage depend on axis-aligned rectangles;
shaped clipping (`LayerClip`, `Painter::with_shape_clip`,
`Painter::clip_children_shape`, `Container::clip_shape`) is paint-only and does
not narrow layout or pointer hit-testing.
The implemented tools cover distinct needs without changing that invariant:

| Need | Public tool |
|---|---|
| Pan and uniform zoom of ordinary child components | `ViewTransform` through `Component::child_transform`, or `ZoomView` with `ZoomController`. Input is mapped back into content space. |
| Rotate, mirror or stretch drawn path geometry | `Transform2D` applied to the path; child layout does not rotate. |
| Turn a text mask or image sideways | `QuarterTurn`, preserving axis-aligned destination bounds. |
| Map independent data axes to pixels | One `AxisMapping` per axis, in the component; text and stroke widths remain undistorted. |

`ZoomView::grid_opacity` multiplies each grid line's theme outline alpha
without changing the focus ring or other views. The default factor is one.
Zero omits grid drawing. Lines remain one physical pixel wide.

A pan repositions retained child drawing without changing text measurement.
A settled zoom prepares descendants at the shown scale. During consecutive
scale changes within 150 ms, the runtime stretches prepared drawing and
prepares it once when the scale rests. This rule came from a local release-mode
headless canvas measurement on Fedora 44: repeated full preparation cost
10–18 ms in the median for the measured directions, while the retained path
was under 1.1 ms at the 95th percentile after the optimization. The first
change and the final preparation still cost substantially more; this is not a
GPU or cross-platform performance guarantee. View magnification caps coverage
preparation to eight physical pixels per local pixel, and very large text is
prepared within its font-pixel limit then stretched. Shapes are not prepared
coverage, so neither the stretch nor the cap applies to them: a retained
shape command is mapped by the view and evaluated at the resulting scale,
during a gesture too, with snapping and the minimum border width applied
after that mapping, and it stays sharp at any magnification its geometry
stays within the evaluation range at. This is established for the recorded
commands and, on the CPU renderer, by captures of one framed tile under a
16× view and during a live zoom, compared with the full frame and with the
tile drawn directly at its displayed size; the wgpu renderer's zoomed
captures are not compared. Surfaces opened by a
transformed child are placed at the window's scale. Vector coverage is bounded
per primitive: besides the flattening budget and the mask size limit, a fill
whose edges would cross more than
`VectorRasterizer::MAX_COVERAGE_WORK` sub-scanlines is rejected with
`DrawError::TooComplex` before any coverage work. A stroke, in the renderers
and in the fallback's masks alike, is bounded instead by
`PreparedStroke::MAX_SEGMENTS` kept after its curves are flattened and it is
clipped, by `PreparedStroke::MAX_TILE_REFERENCES` and
`PreparedStroke::MAX_TILE_SEGMENTS`, with the same error, by the flattening
budget, and by the evaluation range of 65 536 pixels, beyond which it is
refused with `StrokePrepareError::OutOfRange`. It is prepared at the
displayed scale without the eight-pixel cap, so a curve under a large
magnification is flattened into more chords; a stroke that misses the frame
or its clip is skipped before it is flattened.

Vector fallback preparation retains the documented 0.2 physical-pixel chord
tolerance within its generated-point budget. If that tolerance
requires more work, it returns a typed path budget failure instead of reducing
accuracy. Cropped coverage uses bounded local indices for extreme offsets and
retains the original grid phase and visible endpoint geometry. Path bounds round
outward when needed to contain every endpoint/control point; a path without a
finite conservative extent is rejected. The mask and active-coverage budgets remain distinct; intermediate row-index memory admission
remains a separate limitation.

Widgets record solid fills, text coverage masks, raster images and vector
geometry through `Painter`. `DisplayList` is an owned, readable scene of drawing
commands and resources. Runtime contains no GPU type. The GPU adapter validates
surface and device limits, prepares buffers and textures, and renders the scene.
The current adapter caches command encodings and uploads changed byte ranges;
presentation still draws a full render pass when a frame is due. Damage
rectangles and partial presentation remain measurement-led proposals, not a
generic runtime guarantee.

## Text, icons and images

Native `App::new` defaults to operating-system font discovery through
`pert_ui::system_fonts()` (implemented by `pert-ui-system-fonts`, with
per-cluster drawable fallback and in-memory pinning), while `pert-ui-runtime`
stays free of OS font-service dependencies and takes a `FontSource` explicitly
(`FontSource::fixed`, `FontSource::fixed_families`, `FontSource::none` or
`FontSource::with_discovery`). A minimal built-in icon subset covers standard
`Icon` roles regardless of text font source. Text shaping, layout and coverage
preparation are retained and bounded. Font and text admission limits are
reported as typed errors. Font fallback inspects a bounded number of faces per
prepared text; an unfinished search shows the glyph it has and continues on
later flushes, and an unreadable fallback file is skipped and listed by
`FontManager::unreadable_fallback_fonts`. Rich text can combine spans and icons; the same text
service supports labels and editable fields. Consumers may register font and
icon replacements through the public manager APIs, or pin deterministic fixed
fonts such as the optional `pert-ui-noto` crate. Asset attribution and licenses
ship with the relevant packages.

Literal tabs preserve the original string, font-dependent advance and Unicode
analysis but emit no tab-only coverage in either text mode. A custom font's
mixed tab/printable atom retains its inseparable glyph. No tab stops or input
normalization are introduced; other missing glyphs keep their ink. Removing
hanging-tab ink can shrink the canvas and translate RTL public coordinates;
vertical origin/baseline are unchanged by that tab-only repair. Zero-area
rasters now add no placement or bounds after normal cache lookup/admission;
removing a ghost pen-point edge can also change the canvas/origin. Positive-area
raster rectangles remain eligible without alpha scanning, including transparent
phase rasters; phase-mask extents can differ from default layout bounds. Changed
mask partition/extent can change fractional-edge sampling. Pixel identity needs
unchanged partition, extent, destination and clipping, not only glyph positions.
Public raw selection/hit coordinates use the resulting origin and may extend
past the layout box. Wrapping TextArea pins only displayed caret/reveal/IME
geometry to max(layout width,wrap width), with a shared nonnegative wheel range.
Outward physical rounding can leave a bounded shift below one physical pixel;
selection fill and preedit underline remain unpinned and clipped. TextArea
rustdoc specifies the presentation and freshness limits.

`UiSettings::set_text_rendering` chooses between quarter-pixel horizontal phase
glyphs composited into an integer-aligned run mask (`PhaseLine`, the default)
and a single retained line mask (`LineMask`). Both modes snap vertical text
baselines to whole physical pixels so horizontal stems stay sharp without
blurring across rows, round multi-line text line heights to whole physical
pixels for even baseline rhythm, and snap 1:1 icons to whole physical pixels.
Glyph rasterization drives `skrifa`'s `ScalerFont` directly with grayscale
hinting (`RasterTarget::Normal`, linear metrics preserved, classic ClearType
for the TrueType interpreter), snapping horizontal
stems vertically while keeping Parley's linear horizontal advances, and routing
unhinted TrueType fonts lacking `fpgm` and `cvt ` tables (such as the optional
`pert-ui-noto` Noto Sans and Noto Sans Mono variable fonts) to `skrifa`'s
autohinter instead
of a no-op bytecode interpreter; a font that needs its instructions for
correct contours runs them, as `skrifa` decides. Each font is opened once from
Parley's shared font data, without copying it, and keeps the autohinter's
per-font data for every size; sizes cached at one variation location share
that location's data. Text and icon masks record `MaskBlend::Text`, applying
foreground-luminance contrast compensation (`MaskBlend::adjust_coverage`)
identically in `pert-ui-wgpu` (`shaders/masks.wgsl`) and `pert-ui-cpu` so
light-on-dark text avoids linear-blending halos and dark-on-light text retains
crisp weight on sRGB surfaces; vector fills, SVGs and `Painter::draw_mask` keep
`MaskBlend::Linear`. A mode change repaints text without changing layout, caret
or selection geometry. Phase glyph and run-mask caches use LRU eviction and
each admit at most 16 MiB of coverage data per runtime; cache keys, metadata
and retained display-list resources add memory. Quarter-turned text reuses the zero-phase mask in `PhaseLine` mode, while text
stretched during a live zoom uses the unphased mask until its stable geometry is
prepared. Both CPU and GPU consume the same display list, so this setting does
not select a backend. The gallery's Text rendering page offers live controls
for visual comparison. On a phase-cache miss, inline icons also use an unphased
reference raster to keep their vertical alignment when fractional coverage
changes the ink bounds. If phase coverage exceeds a raster limit, that paint
uses its already prepared line mask.

`RasterImage` and `Image` separate owned pixels from layout and sampling.
Decoding belongs to optional facade features. Vector paths preserve geometry
through the display list; the backend prepares their coverage. Optional SVG
loading parses supported drawing content and reports unsupported or hostile
input instead of inventing a fallback. SVG text is outside the current parser
contract. If support is added, implement `usvg::FontResolver` over the
existing pert-ui font registry and keep the optional `fontdb` dependency
disabled. Text, image and vector resources are shared by content where the
scene's ownership permits it.

## Scheduling and visibility

The event loop presents on demand. Changed bindings invalidate their readers;
live sources and animations request shared deadlines only while their content
is visible and active. Missed frames skip ahead. Hidden, unmounted and fully
clipped components stop unnecessary presentation work; reveal refreshes their
stale presentation. One accepted exception: a native window whose surface is
blocked before its first presented frame, as macOS reports until the window
server first shows a window, pauses its own presentation, updates and timers
but stays visible to the runtime, so the focus and timers set up while it was
created survive. Live sources are shared, so while another window is active
that window's subscribers keep their sources draining until it presents or
reports occlusion. This was accepted on 2026-10-12 until a bug report shows a
window that stays blocked without an occlusion event; the fix would be a
runtime state that pauses a window's sources without ending its input. A
reported monitor refresh rate is a scheduling ceiling,
not a promise that every frame is delivered. Static content can retain its
layout, text and drawing beside a changing source.

Before composing cached drawing, `Runtime::paint` settles derived bindings.
If their results change and leave readers in the selected window waiting for
an update, paint returns `DrawError::PendingUpdates` until the host flushes.

Worker computation may deliver results through the UI mailbox. It does not run
component callbacks on a background thread. The GPU is never used from a
time-critical producer callback. Selective parallel preparation and stable visual layer identities are
possible future optimizations after workload measurements and ownership rules
justify them.

## Native platform boundary

The default facade owns windows and translates native pointer, keyboard, IME,
scale and monitor events into runtime events. The runtime remains headless.
On macOS, winit 0.30's default application menu wires Quit (`Cmd+Q`) directly
to `NSApplication::terminate:`, bypassing `WindowEvent::CloseRequested` and
`App::on_close` and terminating before `App::run` returns cleanup errors;
closing windows through their close button or `Runtime::request_close` runs
`App::on_close` and full runtime shutdown normally.
The selected native stack uses current window and GPU dependencies with Metal
on macOS, DirectX 12 on Windows and Vulkan with Wayland on Linux. Compatible
integrated hardware is preferred; CPU or virtual adapters are rejected. On
`wasm32-unknown-unknown`, `pert-ui-wgpu::Renderer::new_web` targets WebGPU
(`BROWSER_WEBGPU`), configuring an sRGB `view_formats` attachment view over the
browser canvas's linear 8-bit swapchain format so linear blending, isolated
layers and sRGB output match desktop presentation; `pert-ui-web` automatically
falls back to `pert-ui-cpu` over Canvas 2D when WebGPU is unavailable (see
[web-guide.md](web-guide.md)). The
renderer requests a conservative capability profile, an SDR sRGB surface and
FIFO presentation. Surface, adapter, device-loss and size failures have typed
outcomes and defined recovery behavior. Colors in the public drawing API are linear; the
surface applies the sRGB encoding on output, and `Color`'s sRGB conversions use
the same IEC 61966-2-1 transfer, so a color given as sRGB bytes is presented
with those bytes.

Native multi-window support can move a retained view into another OS window
and return it without assigning a new component identity. Each window has its
own scale, presentation state and focus; application-scoped commands remain
shared. The feature is experimental pending broader native evidence. In-view
floating windows, dialogs, popovers and tooltips are runtime surfaces within an
existing OS window and follow their own focus and dismissal contracts.

The initial platform matrix and the evidence for each tested contract are in
[verification](verification.md#native-evidence). Headless compilation and tests
do not establish native GUI or GPU behavior on an untested platform.

## Embedded host GPU rendering (`SceneShared` and `SceneRenderer`)

Hosts that own their own `wgpu::Device`, `wgpu::Queue`, `wgpu::CommandEncoder`,
and render-target `wgpu::TextureView` (such as game engines or custom
compositors) can render `DisplayList`s without creating a `pert-ui-wgpu`
surface or letting `pert-ui` install device error/loss callbacks:

- **`SceneShared`** binds permanently to one cloned `wgpu::Device`, validates
  minimum hardware limits and supported 8-bit sRGB target formats
  (`Rgba8UnormSrgb` and `Bgra8UnormSrgb`), caches pipelines keyed by format,
  and shares weak content-keyed mask and image texture pools across all targets
  on that device. On native targets `SceneShared` and `SceneRenderer` are
  `Send + Sync`.
- **`SceneRenderer`** owns per-target retained geometry, storage buffers,
  gradients, stroke coverage pages, and isolated layer atlases. Multi-view
  hosts keep one `SceneRenderer` per target per `queue.submit(...)` call (one
  prepared generation per submit).
- **Target placement (`TargetSpec`)** is supplied at `prepare` / `prepare_arc`
  time (`TargetSpec::full` or `TargetSpec::sub_viewport` with signed physical
  `origin`), so vertex NDC, analytic shapes and shadows, gradient offsets,
  stroke composites, and isolated layer composites all land in attachment space
  with a mandatory scissored root pass. Completely offscreen or empty targets
  skip vector lowering and emit no render passes.
- **Load policy (`TargetLoad`)** preserves existing pixels (`TargetLoad::Load`),
  or clears the UI frame area (`ClearOpaque` / `ClearPremultiplied`) using
  `LoadOp::Clear` for full attachments and `LoadOp::Load` plus a scissored
  replace-blend quad for sub-viewports so pixels outside the sub-viewport stay
  intact.
- **Preflight & submission tokens:** A fresh `SceneRenderer` or one whose last
  `prepare` failed returns `RenderError::NotPrepared` from `encode` before
  touching the caller's `CommandEncoder`; `encode` also preflights
  `view.texture()` metadata (2D, single-sampled, compatible format family, and
  attachment extent) before opening passes, and returns a renderer- and
  generation-bound `EncodedFrame` token that the host passes to
  `mark_submitted` after `queue.submit` (on `wgpu` 31 native targets, only when
  `queue.submit` returned `Some(_)`; on `wgpu` 30, where `queue.submit` always
  returns a `SubmissionIndex` even when validation fails under a host error
  handler or error scope, only after the host establishes submission succeeded,
  or omit `mark_submitted` conservatively so stroke coverage is re-encoded next
  frame).
- **Features and `wgpu` 30 compatibility:** Default features are
  `["wgpu31", "surface"]`. Embedded hosts on `wgpu` 31 can disable `surface`
  (`default-features = false, features = ["wgpu31"]`). Hosts pinned to `wgpu`
  30 enable the additive `wgpu30` feature
  (`default-features = false, features = ["wgpu30"]`), which compiles without
  pulling `wgpu` 31 into the dependency graph and exposes
  `pert_ui_wgpu::v30::{SceneShared, SceneRenderer, ExternalTextureBinding}`
  alongside re-exports of the
  shared crate-root types (`TargetSpec`, `TargetLoad`, `EncodedFrame`,
  `RenderError`, `LimitError`, `ResourceKind`). Because `v30` is additive,
  enabling `wgpu30` alongside `default` unifies cleanly in multi-crate
  workspaces; surface ownership (`Renderer`, `Frame`, `Notice`) remains
  `wgpu` 31 only. Enabling neither `wgpu31` nor `wgpu30` is rejected at compile
  time.
- **Host-owned external textures (`DrawExternalTexture`):** Custom widgets
  record host-owned textures via `Painter::draw_external_texture` with a
  non-zero `ExternalTextureId` and `ExternalTextureOptions` (`ImageSampling`,
  `QuarterTurn`, `ExternalTextureAlpha::Premultiplied` or `Opaque`, and linear
  `tint`). `Opaque` ignores source alpha (treating it as `1.0` before tint
  multiplication and source-over blending, suited to 3D render targets whose
  alpha channel is undefined); `Premultiplied` matches `RasterImage` filtering
  and blending. On `pert-ui-wgpu`, hosts validate views with
  `ExternalTextureBinding::new` (single-sampled 2D filterable float color
  textures with `TEXTURE_BINDING` usage) and register them per `SceneRenderer`
  with `set_external_texture`, `remove_external_texture`, and
  `clear_external_textures`. Swapping a view under an existing ID takes effect
  on the next `encode` without rebuilding an unchanged `DisplayList`. Before
  opening any render pass, `encode` preflights every referenced
  `ExternalTextureId` in the prepared scene (including inside skipped or
  zero-opacity layers): missing IDs fail with
  `RenderError::Drawing(SceneError::UnresolvedExternalTexture(id))` and target
  aliasing fails with `RenderError::Graphics` without modifying the caller's
  `CommandEncoder`. After a successful preparation,
  `SceneRenderer::referenced_external_textures` lends that same list of unique
  IDs in first-occurrence order, so a host can bind views and order its passes
  without scanning the `DisplayList`. The list states what must be bound, not
  what is visible: it also covers clipped-out draws and offscreen or empty
  targets. It is empty while unprepared, including after a failed preparation,
  and binding changes never affect it. On `pert-ui-cpu`, `CpuRenderer` stays `Send + Sync` with no
  stored callback and resolves each unique ID once per frame via
  `render_with_external_textures` (or `serve_captures_with_external_textures`)
  and borrowed `ExternalTextureSnapshot` pixels (avoiding double
  premultiplication). Ordinary renderers without a registry (`Renderer`,
  `App`, `CpuRenderer::render`, `pert-ui-web`) never emit placeholder pixels
  and report `SceneError::UnresolvedExternalTexture` as a recoverable component
  failure (`AppError::Drawing`). Captures of scenes with external textures
  require synchronous capture service with frozen UI state and a correlated
  external-resource snapshot.

## Gradient paints

CPU and wgpu evaluate linear, concentric elliptical radial, and angular sweep
paints on rectangles, analytic shape fills and borders, arcs, triangles,
coverage masks in every `MaskBlend` mode, and vector fills
and strokes. Endpoints, centers and radii are in the painting component's
logical coordinates, and sweep angles are measured clockwise in degrees from
`+x` in y-down coordinates. Clipping, rounding a shape and resizing its bounds
preserve the paint coordinates. Pad extends the endpoint colors (a partial
sweep holds its final stop color from its ending ray back to its starting ray),
Repeat tiles the interval, and Reflect reverses alternating intervals.
The default uses premultiplied Oklab interpolation and frame-anchored RGB
dithering. Use `Gradient::prepare_paint` to replay recorded gradients; direct
gradients report unrepresentable geometry, while theme gradients and the color
picker's alpha strip use an undithered solid of their final resolved stop when
a frame exceeds the numeric domain. Placement and range policy participate in
positioned identity, and stop uploads can be shared across placements and
policies. A pixel center on a hard stop or a repeat seam takes the color after
it. Both renderers decide the side from one formula (using a shared
deterministic `f32` polynomial `atan2`/`sin`/`cos` for sweep gradients) and
read a result within four rounding steps of its terms as that tie, so a
renderer that fuses a multiplication into the sum decides such a pixel as one
that does not. The native parity corpus covers linear, radial and sweep
gradients across color spaces, scales, extend modes, hard stops, masks,
vectors, arcs and triangles. See the
[prototype measurements](../plans/rendering/gradient-probe/README.md).
