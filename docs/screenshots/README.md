# Gallery screenshots

These images come from the [component gallery](../../apps/gallery/README.md),
using its public capture contract and CPU renderer. They show the gallery's
initial state in the default dark theme, except the Toolbar capture, which uses
the gallery's Violet preset on the dark palette, and the captures under
[Themes](#themes). They are actual rendered UI,
without an operating-system window frame or a GPU presentation. A still image
does not demonstrate hover, focus, animation or interaction behavior.

The PNGs under [Views](#views) are 1280 × 800 pixels at scale 1. Component PNGs were
captured at scale 2, with the pixels outside the captured component removed by
the capture API. The still WebP files in the root README are lossless copies of
the matching PNGs. Choose PNG for inspection or reuse, and WebP when a smaller
web download is helpful.

[The gallery tour](gallery-tour.webp) in the root README is an animated WebP
slideshow of whole-window PNGs from this catalog, each shown for three
seconds and looping. It is lossy (quality 90) to keep its download small; the
PNGs are the exact captures. [The theme tour](theme-tour.webp) is made the
same way from the scale-2 PNGs under [Themes](#themes), each shown for two
and a half seconds.

## Views

Each view is the whole window on the page with the given key.

| Screenshot | Gallery page (key) | What it shows |
|---|---|---|
| [Amiga scrollers](amiga-scrollers.png) | Animation › Scrollers (`scrollers`) | A sine scroller with a bitmap greeting, copper bars and a checkerboard ball. |
| [Welcome](welcome.png) | Start here › Welcome (`welcome`) | Illustrated goal cards beside the searchable page list. |
| [Waveform](waveform.png) | Animation › Vector graphics (`vectors`) | The paused vector waveform with its gradient fill and travelling highlight. |
| [Build your own](build-your-own.png) | Start here › 3. Build your own (`build`) | A lesson that builds a rating component one method at a time, with its source. |
| [Toolbar](toolbar.png) | Controls & forms › Toolbar (`toolbar`) | The dark Violet palette, grouped actions and readouts, an editable name and compact numeric controls. |
| [Tool windows](tool-windows.png) | Menus, windows & feedback › Tool windows (`tool-windows`) | A workspace with tool stripes on three edges, a docked file tree beside the editor, and the switches for what its user may rearrange. |
| [Floating windows](floating-windows.png) | Menus, windows & feedback › Floating windows (`windows`) | Overlapping in-view windows with controls, tabs and a resizable frame. |
| [Input & parameters](input-parameters.png) | Controls & forms › Knobs & sliders (`input`) | A workbench for knobs and sliders: the options, the live control and the code that builds it. |
| [Controls](controls.png) | Controls & forms › Choices & toggles (`controls`) | Workbenches for on/off controls and choices: the same value in different controls, with their code. |
| [Collections](collections.png) | Lists, tables & files › Collections (`collections`) | A selectable list followed by a virtual grid. Tree and table examples continue below. |
| [File browser](file-browser.png) | Lists, tables & files › File browser (`files`) | A host-supplied folder tree and sortable entries with link icons and an unreadable file. |
| [Text input](text-input.png) | Controls & forms › Text input (`editing`) | A workbench for text fields, followed by single-line and multiline editors. |
| [Adaptive forms](adaptive-forms.png) | Controls & forms › Adaptive forms (`forms`) | A responsive form beside a resizable preview pane. |
| [Images](images.png) | Text, graphics & appearance › Images (`images`) | A test card in three fits, pixel sampling and a worker-decoding example. |
| [Vector shapes](vector-shapes.png) | Text, graphics & appearance › Vector shapes (`shapes`) | Named fill rules, caps, joins and outlines drawn through the public `Painter` API, followed by analytic box shadows. |
| [Themes](themes.png) | Text, graphics & appearance › Themes (`theme`) | The palette's color roles, each accent above its container, then framed and frameless groups. |
| [Typography](typography.png) | Text, graphics & appearance › Typography & drawing (`text`) | A workbench for label styles, colors and overflow, above every text style with its size in the bundled Noto Sans and Noto Sans Mono. |
| [Fonts & icons](fonts-icons.png) | Text, graphics & appearance › Fonts & icons (`fonts`) | Compare body and monospaced text, mix fonts and colors, and try label truncation. |
| [Gradients](gradients.png) | Text, graphics & appearance › Gradients (`gradients`) | The Horizon scene composed from gradients, then linear, radial and sweep gradients over shared stops. |
| [Color controls](color-controls.png) | Controls & forms › Color controls (`colors`) | Translucent swatches over a checkerboard, hexadecimal entry and a color picker with alpha. |
| [Chips](chips.png) | Controls & forms › Chips & multiple choice (`chips`) | Static and removable chips, the same tags as a list, and the start of the multi-select examples. |
| [Property grid](property-grid.png) | Controls & forms › Property grid (`properties`) | Two sections of aligned property rows with text, check, select, number, knob, color and toggle editors. |
| [Control matrix](control-matrix.png) | Controls & forms › Control matrix (`matrix`) | Framed and inline controls in one row, then each control's default, read-only and disabled presentation. |
| [Nested regions](nested-regions.png) | Layout & navigation › Nested regions (`shells`) | A region layout inside another, with switches for which edges can be dragged. |
| [Drag & drop](drag-drop.png) | Lists, tables & files › Drag & drop (`dragdrop`) | Two reorderable lists that rows can be dragged between. |
| [Progress](progress.png) | Menus, windows & feedback › Progress (`progress`) | A workbench for a progress bar's status, every resting status, and a task the application starts, steps and cancels. |
| [Theme presets](theme-presets.png) | Theme editor › Presets (`theme-presets`) | Ready-made themes as previews, and seed swatches that make a theme from one or two colors. |
| [Theme palette](theme-palette.png) | Theme editor › Palette (`theme-palette`) | The palette's color roles in groups, each fill showing its text color, with a color editor that reports text contrast. |
| [Theme surfaces](theme-surfaces.png) | Theme editor › Surfaces & gradients (`theme-editor`) | Button, panel and title bar surfaces by state, and the looks and gradient fills they can take. |
| [Typeface & glyphs](typeface-glyphs.png) | Theme editor › Typeface & glyphs (`theme-type`) | The body, heading and monospace typefaces, and every icon role as a tile with the glyph it shows. |

## Themes

The Control matrix page (`matrix`) in each theme `--theme` offers, captured
as whole windows at scale 2 (2560 × 1600 pixels), which stays sharp when a
browser scales the image to its column on ordinary and high-density screens.
It shows every built-in control in one row and in its default, read-only and
disabled presentation.

| Screenshot | Theme (`--theme`) | What it shows |
|---|---|---|
| [Dark](control-matrix-dark.png) | Built-in dark (`dark`, the default) | The built-in dark palette. |
| [Light](control-matrix-light.png) | Built-in light (`light`) | The built-in light palette. |
| [Violet](control-matrix-violet.png) | Violet (`violet`) | The dark palette made from the Violet seed color. |
| [Dracula](control-matrix-dracula.png) | Dracula (`dracula`) | The Presets page's Dracula theme. |
| [Nord](control-matrix-nord.png) | Nord (`nord`) | The Presets page's Nord theme, made from a background, a text and an accent color. |
| [VS Code Light Modern](control-matrix-code.png) | VS Code Light Modern (`code`) | The Presets page's VS Code Light Modern theme. |
| [Classic Aqua](control-matrix-aqua.png) | Classic Aqua (`aqua`) | The Presets page's Classic Aqua theme, with glossy buttons and title bars. |

## Components

Each component was captured at scale 2 with the given page and target.

| Screenshot | Page and target | What it shows |
|---|---|---|
| [Checkbox and toggle](checkbox-toggle.png) | `controls key:boolean` | Two controls sharing one Boolean value, beside a disabled checkbox. |
| [Image fits](image-fits.png) | `images key:fits-section` | Contain, cover and fill for one square test card in equal display boxes. |
| [Virtual grid](virtual-grid.png) | `collections key:collections-grid` | A cropped `GridList` viewport on the Collections page. |
| [Painter shapes](painter-shapes.png) | `shapes key:vector-shapes` | A close view of named path fills, caps, joins, ellipses and a trace. |

## Recreating a capture

From the repository root, run the gallery's `--screenshot` mode. The first
argument selects a page by key, the second selects the whole window or a
component, and the last is the output PNG path:

```sh
cargo run --locked -p pert-ui-gallery -- --screenshot scrollers window docs/screenshots/amiga-scrollers.png
cargo run --locked -p pert-ui-gallery -- --screenshot windows window docs/screenshots/floating-windows.png
cargo run --locked -p pert-ui-gallery -- --screenshot --theme violet toolbar window docs/screenshots/toolbar.png
cargo run --locked -p pert-ui-gallery -- --screenshot --scale 2 controls key:boolean docs/screenshots/checkbox-toggle.png
```

The mode's full syntax and target choices are in the
[gallery guide](../../apps/gallery/README.md). Before
replacing a checked-in image, compare it visually with the current gallery and
keep its description accurate. Lossless WebP copies can be produced with
ImageMagick, for example:

```sh
magick docs/screenshots/floating-windows.png -strip -define webp:lossless=true -quality 100 docs/screenshots/floating-windows.webp
```

The gallery tour starts with the Amiga greeting. Rebuild it from the PNGs in playback order.

```sh
cd docs/screenshots
magick -delay 300 -loop 0 amiga-scrollers.png welcome.png toolbar.png tool-windows.png \
  floating-windows.png controls.png input-parameters.png control-matrix.png \
  property-grid.png color-controls.png chips.png collections.png \
  text-input.png typography.png fonts-icons.png typeface-glyphs.png \
  gradients.png vector-shapes.png images.png theme-presets.png \
  theme-surfaces.png -strip -quality 90 -define webp:method=6 gallery-tour.webp
```

The theme tour is rebuilt from the scale-2 captures in the same way:

```sh
for theme in dark light violet dracula nord code aqua; do
  cargo run --locked -p pert-ui-gallery -- --screenshot --scale 2 --theme "$theme" \
    matrix window "docs/screenshots/control-matrix-$theme.png"
done
cd docs/screenshots
magick -delay 250 -loop 0 control-matrix-dark.png control-matrix-light.png \
  control-matrix-violet.png control-matrix-dracula.png control-matrix-nord.png control-matrix-code.png \
  control-matrix-aqua.png -strip -quality 90 -define webp:method=6 theme-tour.webp
```
