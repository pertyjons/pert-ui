# Gallery presentation review

Status: Done (2026-12-21).

See [Progress](#progress) for the 0.3.183 inventory and final decisions.
The original review below describes 0.3.167 on 2026-12-12. For current navigation,
lessons and workbenches see the [gallery guide](../../apps/gallery/README.md).
This plan covers presentation in the gallery app. Record any required
library changes separately.

## Method and evidence

The top 1280 × 800 of every page was captured headlessly in the dark theme
with `pert-ui-gallery --screenshot PAGE window PATH`. Further sections were
captured by key, and each page's source was read. Four reviewers each took a
category group. The shared-helper findings, the Floating windows overlap and
the Parameter families toggle were rechecked against source and images. The
captures were not kept. No native session, light theme or narrow width was
reviewed; slice verification below covers them.

The gallery's strengths stay: workbenches whose code follows the options,
code listings cut from the running source, the goal cards on Welcome, the
Floating windows and Transforms canvases, the Shadow editor, the theme
thumbnails on Presets, and the Horizon, brushed-metal and stripe gradient
samples.

## Shared findings

These recur across pages and are cheapest to fix where they originate.

1. **Unframed, fixed-width stages.** `gallery::stage` is a 640-pixel
   `Container` with no border or fill inside a card about 960 pixels wide.
   Free space, clipping and stage edges are invisible, a third of the card is
   dead, and on Collections the table's Note and Progress columns sit outside
   the view at rest. Affects layout, splits, shells, scroll, breadcrumbs,
   state, collections, files, virtual and workspace.
2. **Tiles blend into their card.** `gallery::tile` paints `SurfaceContainer`
   on a card of nearly the same color, weakest in the dark theme, so Justify,
   Align and Grow on Rows, columns & grids are hard to read.
3. **Empty workbench stages.** `card.rs` centres the preview in a stage at
   least 96 pixels tall and as wide as the column. A single small control
   floats in an empty box on buttons, controls, editing, numbers and input.
4. **The most telling content comes last or below the fold.** Horizon follows
   four single-swatch cards on gradients, Color roles the last on theme, the picker
   the third card on colors, the tabs the third card on state (the Try it
   points at them), and scroll opens with a Fixed View that does not scroll.
   The Live sample on Surfaces & gradients sits below the fold.
5. **Empty until the visitor acts.** meters and live show empty grids and
   grey bars while stopped. profiling shows no snapshot although profiling
   is on from startup (`gallery.rs`). overlay needs the Settings menu
   although `debug_overlay_binding` could drive an on-page switch.
   file-dialog shows only buttons. virtual shows nothing of what makes it
   virtual.
6. **Readouts that look like debug output.** `{:?}` and similar text:
   `Dialog: Idle` for two different dialogs on surfaces,
   `Active mode: PhaseLine` on text-rendering, `Held: [KeyA, …]` on keyboard,
   `Preview: None` on input, an unlabelled `pert-ui-file-dialog-memory 2` on
   file-dialog, and "Saved canonical time: 0.0009 seconds" on toolbar.
7. **States shown only after interaction.** Normal, warning, error and
   pending appear one at a time on fields, sign-in and numbers. Only matrix
   shows states side by side.
8. **Gallery chrome looks like demo content.** The "How it works" and "Code"
   disclosures look exactly like the Collapsibles on sections, and the
   play-arrow in the Try it banner reads as a disclosure that can be
   clicked.
9. **Tall header.** Title, purpose, Try it and See also take roughly 140 to
   225 pixels before the first card; the component list wraps on matrix.
10. **`intro` hides essential facts.** It shows text up to the first ". " and
    folds the rest, which hides facts the Try it depends on on sign-in
    (the taken name `admin`), chips, colors, toolbar and properties.
11. **Placeholder data.** "Item 1", "folder-3", "Entry N" and "Control 0001"
    on collections, virtual and matrix, while dragdrop and files already use
    a coherent sample-library domain.
12. **Prose written for implementers.** API paths and terms such as
    "drained", "analytically" and "premultiplied" in intros on shapes,
    images and meters. Keep API names in the code listing and the reason in
    plain words.
13. **Inconsistent structure.** Floating windows and Static & live have no
    card or code listing, and live has no purpose line or Try it.
    tool-windows uses `wide_page`, which makes its card wider than every
    other page's. The three lessons use three different steppers.

## Defects

Visible errors, each small and independent:

- **windows**: the undecorated Quick controls palette covers the
  Properties window's "Open local dialog" button at load, and Out-1 is half
  hidden. Place the windows so that they overlap on purpose
  (`pages/surfaces.rs`).
- **families**: `InlineToggle::for_parameter` shows the parameter name's
  first glyph by design, so the Boolean card shows a lone "B". Give the
  example a caption or glyph that reads as a control.
- **sign-in**: the counters 0/20 and 0/8 are red before anything is typed,
  and the password placeholder is cut to "At least 8 characte". Check
  whether the red is the library's counter policy before changing it.
- **workspace**: the status says "Arrange the sample below" with the sample
  above it.
- **profiling**: the Try it says "Enable profiling" although it is enabled.
- **text-rendering**: the two mode buttons do not show which mode is active.
  Use a SegmentedControl bound to the setting. The edit field cuts off its
  own text.
- **build**: the Next button puts its chevron before the text.
- **README**: the "What to try" line for shapes omits the shadows the
  catalogue lists.

## Page changes

Grouped by category; H marks the changes with the largest effect.

**Start here.**
compose (H): highlight the lines the current step adds instead of showing
the whole function each time, and frame the Result like a workbench preview.
build: overlay what the current part contributes (the measured box for
Measure, the hover preview for Pointer, the focus ring for Keyboard).
remember: turn "Which one do I use?" into a table of API, in a code font,
and when to use it. welcome: give each goal card a small glyph, and show
what the whole-program listing opens. Use one stepper style in all three
lessons.

**Layout & navigation.**
layout (H): contrasting tiles of different heights, with the free space and
the gap marked, so Justify, Align and Grow are visible; keep only the static
sections the workbench cannot express (Grid, spans, Container).
splits (H): fill each pane and show where spare space remains; split the
single large card into titled cards and drop rules the workbench covers.
shells: put the five lock toggles in one row. scroll (H): lead with the
vertical ScrollArea and make clipped edges visible. sections (H): depends on
shared finding 8. state (H): lead with the tabs or rewrite the Try it, and
fold the status lines into one outcome next to the button. navigation:
group each reveal action with where its target hides and flash the revealed
target. breadcrumbs: frame the narrow breadcrumb and list the current
folder below it. keyboard (H): draw held keys as keycaps that light up, with
repeat and release as badges. transforms: mute the grid lines.

**Controls & forms.**
buttons (H): show the variants in a row (framed, frameless, disabled,
icon-only) and mark the current one; explain that the "icons on the right"
card is about semantic color on a tinted icon; show the press count beside
Standard action. controls: drop or merge the two cards that repeat the
workbenches, and align checkboxes and toggles with the card title. chips:
put the two MultiSelect commit modes side by side and move the Each/Show
explanation to the state pages. editing (H): split "Text fields and areas"
into titled cards, move the tall-field alignment check to matrix, and make
the workbench label visible as its text promises. numbers (H): lay the
seven field configurations out as a grid of configuration, field and saved
value. input (H): show a larger knob or all three variants, put the vertical
slider beside the knobs, and recast "One parameter, multiple editing views"
as one picture of base, preview and effective values. families (H): add
intros and visible labels, show what a logarithmic or power mapping does
with ticks, and move Undo next to the Try it with a visible log. fields (H):
show the four statuses side by side. sign-in (H): title the card "Sign-in
form", surface the facts the Try it needs, and name the simulated server
check. properties (H): show the grid as an inspector about 420 pixels wide
beside a preview of what it edits, which also stops the swatch stretching
into a 790-pixel bar, and make the column handle visible. colors (H): lead
with the picker, hex field and swatch in one card. toolbar: add a width
control so the visitor can narrow it. matrix (H): replace the five theme and
density buttons with two SegmentedControls, match the 960-pixel card width,
centre row labels, use the same MultiSelect value in every column, and add
hover, focus and error columns.

**Menus, windows & feedback.**
menus (H): draw a small canvas whose grid and zoom follow the View menu.
popups (H): draw the nine compass zones in the tooltip area and put each
action in a labelled row. surfaces (H): name the two dialog readouts and put
a mock document behind the view-modal card. windows: add a card and code
listing like other pages. tool-windows: show stripe names by default or give
the icons tooltips. progress (H): move "Every status" up after the bench as
a two-column grid, widen the bench bar and show its label, and move the
interval clock elsewhere.

**Lists, tables & files.**
collections (H): lead with the table with a row selected, and use the
sample-library data. files: widen the stage so names are not cut, align the
filter with the list, and split the help text by feature. file-dialog (H):
show the dialog inline or as a still, and label the memory document as what
the host stores. dragdrop: name the copy modifier (Ctrl, Option on macOS)
and show a grab cue. virtual (H): show "Mounted: N of 100,000 rows" and
report Pick beside the list.

**Text, graphics & appearance.**
text (H): outline the 230-pixel box the Wrap and ellipsis options act on,
show the type styles as a specimen ladder with sizes, and replace the
Painter square-and-stripes with a composed drawing. fonts: open with mixed
fonts and colors, move Truncation to text, add before/after samples for the
alternate font, and name the icons. theme (H): lead with Color roles and
pair each accent with its container. images (H): use a sample with straight
edges and a box outline so contain, cover and fill differ, show the SVG
larger, and shorten the worker-thread card. shapes (H): caption every shape
(fill rule, cap, join) and move shadow variety to the Shadow editor.
shadow-editor: keep the controls beside the preview, right-align the values
and mark the active preset. gradients (H): open with Horizon, and put
linear, radial, sweep and fixed into one captioned grid with stop markers
and a line on extend. meters (H): show a seeded frame while stopped, and
label and scale both meters.

**Theme editor.**
theme-presets: color the seed buttons. theme-palette (H): show each pair as
"Aa" on its background with a hint of where it is used. theme-editor (H):
put the Live sample next to the fill. theme-metrics (H): a small diagram per
group showing what each measurement changes. theme-type (H): an icon tile
grid with a large glyph above its name and a highlighted selection, and a
browsable list of Material icon names.

**Tools & runtime.**
workspace: capture once on open so the document format is visible, and
frame the split sample. profiling (H): show the snapshot on open as a table.
overlay (H): an on-page overlay switch, and show the explanation only when
the sample is wrong. live (H): show evidence of the page's point, such as a
repaint count for the static checkboxes, and give the page a purpose line,
a Try it and a margin.

## Delivery

The original delivery proposal called for a version bump per slice. The final gallery changes share the current workspace version.

1. **Defects.** The list above.
2. **Shared helpers.** Frame `stage` and let it fill the card, strengthen
   `tile`, distinguish the gallery's disclosures from demo Collapsibles,
   change the Try it marker, compact the header, and stop `intro` from
   hiding facts the Try it needs. Review every page afterwards, since all of
   them move.
3. **Workbench stage.** A content-sized stage, or a strip showing the
   variants with the current one marked.
4. **First views and readouts.** Reorder the pages in shared finding 4, fill
   the empty first views in shared finding 5, and replace debug readouts.
5. **States side by side.** fields, sign-in, numbers and families.
6. **Graphics showcase.** gradients, shapes, images, text, meters.
7. **Theme editor.** palette, metrics, type, surfaces, presets.
8. **Remaining page changes**, in category-sized changes.

Verification per slice: `cargo test -p pert-ui-gallery`, regenerating and
reviewing the compiled workbench recipes with
`GALLERY_RECIPES=overwrite cargo test -p pert-ui-gallery recipes` when a
workbench's code changes, and CPU captures of the affected pages in the dark
and light themes at 1280 × 800 and below 720 pixels wide. Refresh the
[screenshots](../../docs/screenshots/README.md) whose pages changed, update the
gallery README where a Try it or page order changes, and run the native
interaction check after slices 2 and 4.

## Decisions

Taken when implementation started on 2026-12-12:

- Gradients leads with Horizon, with the captioned swatch grid directly after
  it. This replaces the earlier review's "a basic shape or swatch first".
- Physical keys stays under Layout & navigation; moving it would change its
  workspace address for no visual gain.
- The sample-library domain replaces placeholder data on the first view of
  a page; large generated datasets keep generated names.

## Progress

### Completion on 2026-12-21

Slice 8 closes the presentation review. Navigation keeps the destination and
outcome visible after a reveal. Breadcrumbs identifies the current folder
even in its narrow frame. A refused window request replaces the previous
receipt. The status hint yields space to the zoom controls at 320 × 640.

Fonts & icons starts with matching body and fixed-width samples. Control
matrix uses real hover and keyboard focus and links to the validation
examples on Field status. Transforms keeps the shared ZoomView grid because
its color is set by the library. Level & trace stays empty until the
producer sends data. Static & live demonstrates the synthetic waveform
with a gradient and segmented meter.

Agy reviewed the branch diff. Level & trace keeps a themed background
under the theme-colored Trace. Only the synthetic instrument uses the
dark backdrop. Short code views account for wrapping and available height.
Compass help resets on anchor changes, leave, scrolling or cancellation.
Line backgrounds use the same minimum row height as layout.

The gallery and extras tests and the headless session passed. The release
live benchmark reported no dropped or rejected samples and no scheduled
work during the 30-second idle check. This measures headless composition,
with no GPU execution timing.
Reviewed the changed pages in dark and light at desktop and narrow widths.
Updated the Fonts & icons and Control matrix captures and both tours.

On Fedora 45 Wayland, the native gallery interaction check passed on GPU
(debug and release) and CPU (release and debug). Two earlier CPU debug runs failed
at different steps, opening About and accepting a command palette result.
The debug rerun with Wayland keyboard focus logging passed all steps.
The cause of the earlier failures remains unconfirmed. The check injects
input at runtime entry points and does not verify OS input translation.

### Inventory on 2026-12-21

Reviewed `0cca6d00` (0.3.183). Slices 1–7 shipped in 0.3.168–0.3.173.
Slice 8 was partly complete at inventory time. The
[page changes](#page-changes) above record the original proposals.

**Evidence.** Captured every page in the [catalogue](../../apps/gallery/src/catalogue.rs)
with the [CPU screenshot mode](../../apps/gallery/README.md) at scale 1 in
dark and light, at 1280 × 800 and 680 × 800. For the narrow run only,
a temporary build changed the [screenshot viewport](../../apps/gallery/src/checks/screenshot.rs)
from 1280 to 680 logical pixels wide. This exercised the actual narrow
layout. Reviewed the first views as contact sheets and checked individual
captures and source for specific findings. The captures are local review
material. This pass did not exercise native input, open every disclosure
or verify every state below the fold.

### Visual direction for slice 8

The first visual studies are complete. The [Welcome cards](../../docs/screenshots/welcome.png)
use gradient illustrations and theme shadows. The landscape shares the
Horizon drawing. The signal card uses the same [drawing function](../../apps/gallery/src/pages/wave.rs)
as the [interactive waveform](../../docs/screenshots/waveform.png). The link
under Signals and controls opens Vector graphics on that still frame.
Consider using illustration or depth selectively on lesson results and the
property preview where it clarifies what the visitor is editing.

The [gallery player](../../apps/gallery/src/pages/animation.rs) owns playback,
steering and effect selection. It uses `UpdateContext::animate` for live
frames. Keep these controls local. Revisit a shared clock if another
application needs the same pause, resume and elapsed-time behavior.
`Transition` already covers finite changes between scalar targets.

Reviewed CPU captures of Welcome and Vector graphics in both themes and
widths from the inventory. The Gradients capture matched its dark 1280 × 800
baseline byte for byte. The [headless test](../../apps/gallery/src/tests/animation.rs)
checks the link, paused start, amplitude and palette changes, reset, effect
switching, reduced motion and idling after leaving the preview. Only one
component updated in the sampled playing frame.

### Slice 8 delivery order

[Source listings](../../apps/gallery/src/code.rs) now use read-only `Document`
views with line numbers, syntax colors and selectable text. Compose shades
new statements and marks them in the gutter. Copy takes the current source,
including lines outside the viewport. The Tool windows sample also uses
Document for its files and keeps its nested editor writable.

Page keys work with `--page`.

| Order | Pages | Current evidence and proposed check |
|---|---|---|
| 1 | Gallery shell, `tool-windows` | Done. The [status hint](../../apps/gallery/src/gallery.rs) points to the page-list button at either width. [Tool windows](../../apps/gallery/src/pages/layout/tool_windows.rs) wraps its switches below the workspace when stacked. At 680 × 800, Search and its instructions are visible together. |
| 2 | `welcome`, `compose`, `remember`, `build` | Done for the inventory scope. Illustrated Welcome cards lead to the [lessons](../../apps/gallery/src/pages/start.rs). Compose and Build frame the result next to or above the source. Build annotates the selected part while preserving the rating. The state guide stacks API names above their use cases when space is tight. |
| 3 | `layout`, `splits`, `scroll`, `keyboard` | Done. The [guides](../../apps/gallery/src/pages/layout/guides.rs) measure gaps, spare space and pane limits. Edge fades track clipped content. The [keyboard](../../apps/gallery/src/samples.rs) highlights held keys, counts repeats and shows releases. Focus loss clears the display and reduced motion skips the flash. |
| 4 | `properties`, `toolbar`, `matrix` | Done. The [inspector](../../apps/gallery/src/pages/properties.rs) edits a channel preview that moves above it at narrow widths. Narrow preview exercises More on the same [toolbar](../../apps/gallery/src/pages/controls.rs). The [matrix](../../apps/gallery/src/pages/matrix.rs) shows matching values across states, including changes to gain. |
| 5 | `chips`, `editing`, `input`, `buttons`, `controls` | Done. The [choosers](../../apps/gallery/src/pages/chips.rs) compare commit modes and stack at narrow widths. [Text input](../../apps/gallery/src/pages/text.rs) separates submission, normalization, multiline editing, selection and refused writes. The tall-field check moved to Control matrix. Larger knobs and a [live diagram](../../apps/gallery/src/pages/controls.rs) show the three parameter readings. Button examples share a counter and the remaining switch and choice examples demonstrate shared bindings on one card. |
| 6 | `menus`, `popups`, `surfaces`, `windows` | Done. The View menu changes the grid and zoom on a [landscape](../../apps/gallery/src/pages/surfaces.rs). A [compass](../../apps/gallery/src/pages/controls.rs) marks nine tooltip zones above labelled actions. The view dialog blocks the document title while the paper tint remains available. Floating windows share a card with a source listing and retain their saved layout paths. |
| 7 | `collections`, `virtual`, `files`, `file-dialog` | Done for the gallery. The [sample table and list](../../apps/gallery/src/pages/data.rs) start with bass.wav selected. The virtual list counts actual mounts, including retained focus, and shows picks beside the list or below it. The [browser](../../apps/gallery/src/pages/data/files.rs) uses the available width and separates help by topic. The picker has a static multi-file preview. FileBrowser owns the entry filter above both panes and the initial equal split. Aligning that filter with the list and changing the initial split remain library work. |
| 8 | `theme-metrics`, `theme-type`, `images`, `shadow-editor` | Done. Each Shape & measurements group has a [live diagram](../../apps/gallery/src/pages/tools/appearance/diagrams.rs) driven by the active density. The [glyph editor](../../apps/gallery/src/pages/tools/appearance.rs) now pairs selectable role tiles with a searchable virtual list of bundled Material icons. The [Images page](../../apps/gallery/src/pages/data.rs) compares fits in wide, square and tall frames, shows a larger SVG dial beside theme-tinted marks and groups background decoding with its result. The [shadow editor](../../apps/gallery/src/pages/shadow_editor.rs) marks the matching preset or shows Custom after edits. Its readouts use the same steps as the preview. |
| 9 | `workspace`, `profiling`, `live` | Done. [Workspace and Profiler](../../apps/gallery/src/pages/tools.rs) show the first capture in an editable, numbered Document and compare snapshot timings in a grid with relative self-time bars. [Static & live](../../apps/gallery/src/live.rs) samples trace, meter and checkbox paint counts on request so the readout adds no per-frame work. |

### Already covered

- Slice 8 introduced the matrix segments, Buttons press count, one row of
  region locks, two columns of progress statuses and named copy modifiers.
- Scrolling starts with the vertical example and State starts with tabs.
  Field statuses already reflow and parameter undo appears above the cards.
- The [shadow editor](../../apps/gallery/src/pages/shadow_editor.rs) already
  pairs options with the preview. Images compares fit modes. Gradients opens
  on Horizon. The theme editor includes glyph tiles and a live sample.
- The [tool stripe](../../crates/pert-ui-widgets/src/windows/tool_windows/stripe.rs)
  supplies delayed help for unnamed buttons. The Debug overlay page already
  has its own mode selector and changes the explanation with the sample.

### Earlier verification

Both native interaction checks subsequently passed on Fedora GNOME/Wayland
on 2026-12-13 (see [native evidence](../../docs/verification.md#native-evidence)).
The whole-window captures and both tours were refreshed on 2026-12-15
with the Animation category visible.

A read-only Codex review of 2c97c8f..5373507 on 2026-12-12 found no
blocker. Its seven defects and nine nits were fixed in 0.3.176: the hex
field now follows picker edits, the linear swatch spans the width its stop
marks assume, page hooks run once for the page finally shown, and the
texts on Level & trace, Field status, the type ladder, Sign in, Profiler,
Gradients and text rendering match what the pages do. Each fix that
changes behavior has a regression test.
