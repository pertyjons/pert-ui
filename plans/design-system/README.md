# Default layout audit

Evidence for the [design system plan](../archive/design-system-consistency.md).
Linux, 2026-12-21, production revision `8e03fd1c`. D1 baseline passed with
ast-grep 0.51.1, the structural guard, the facade presentation suite and
the filtered audit layout tests. The default presentation build omits
CPU-only pixel tests. A second run with
`cargo test --locked -p pert-ui --no-default-features --features cpu --test presentation`
also passed. The initial observations below predate the fixes. See the
[review results](#implementation-and-review-d5d8) for the current behavior.

## Reproduce the observations

Use revision `e12dd6d5` for the initial comparison scenes and the current
branch for the repaired scenes and application references.

From the repository root with the workspace dependencies cached, run
`bash plans/design-system/run.sh`. The script makes an unpublished scratch
package under `target/design-audit` from the workspace lockfile and uses
Cargo offline. It prints logical bounds and writes PAM images there. Compare
`Light-Standard-2-rest.pam`, `Light-Standard-2-text.pam` and
`Light-Standard-2-link.pam` at actual size.

[The scene](probe.rs) uses a 360 × 320 logical viewport, fixed Noto, default
zoom, no timed content, both palettes, all built-in densities and display
scales 0.75, 1, 1.25, 1.5 and 2. Focus is programmatic. Each text sample
occupies its own uniform row. The probe counts previously non-background
pixels whose RGBA changes on focus. This includes antialiased edges and
cannot alone distinguish obscured ink from a background change.

## Findings in priority order

1. **F01 — SelectableText loses ink on focus.** In the light Standard 2×
   capture the left edge cuts through Å and the right edge covers part of y.
   At 1× the 89 × 20 sample changes 75 ink pixels in each palette.
   [Measurement and painting](../../crates/pert-ui-widgets/src/text/selectable_text.rs)
   use the layout size and origin zero. The two-band ring is painted last
   inside those same bounds. Reproduce with the text sample above. Require
   visible focus with intact glyphs, selection geometry and stable layout.
   Compare reserving space with a different focus treatment before changing
   text measurement. Check wrapped lines, selection, clipping and keyboard
   and pointer entry. This reproduces a failure on selectable text. The
   original application's exact control is unknown.
2. **F02 — Link needs a separate clearance check.**
   [Link](../../crates/pert-ui-widgets/src/controls/link.rs) reserves FocusWidth per
   side and paints the ring before the text. The same 1× sample measures
   93 × 24 and changes four ink pixels in light and zero in dark. Check
   the inner contrast band and breadcrumb reuse. No confirmed loss of ink
   here. Reconcile the size wording in the control geometry contract with
   the link rustdoc when deciding the shared rule.
3. **S01 — Spacing depends on the parent.** In the default Column, the
   measured gaps after both Toolbar and Row follow ItemGap (4, 8, 12 logical
   units across densities, allowing for float rounding). Toolbar also pads
   its contents. A missing sibling gap did not reproduce here. Row centers
   the button and label by default. Compare RegionLayout, wrapped groups
   and explicit zero gaps before considering any extra margin.
4. **S02 — Tab content starts flush.** In
   [Tabs::arrange](../../crates/pert-ui-widgets/src/layout/tabs.rs) the child begins
   at x zero and y equal to strip height. At Standard 1× the strip starts
   at y 208 and the 36-unit strip leaves 20 units for the label. The root
   column and tab text both touch the left allocation edge. Keep the
   selected tab visually connected. Compare an inset for form content
   with a flush table or editor. This remains a design question.

## Family inventory and gaps

The inventory uses direct Component implementations in the checked-in
[widget](../../api/pert-ui-widgets/), [extras](../../api/pert-ui-extras/)
and [facade](../../api/pert-ui/) listings, including optional configurations.
Implementation names below are modules under the corresponding crate's
`src`. Test paths are starting points under `crates/pert-ui/tests` unless
qualified. They indicate where to extend coverage. The remaining column
needs visual inspection even when behavior tests pass.

| Family and implementation | Existing reference | Remaining comparison |
| --- | --- | --- |
| Row, Column, Wrap, Grid, Container in containers | foundation/flex_layout, foundation/composite_layout | Cross-axis alignment, nested gaps and minimums |
| View, Group, ScrollArea, Divider in views, Dynamic, Each, Show in described | surfaces/views, foundation/described | GroupPadding versus outer margins when children disappear |
| RegionLayout, SplitPane, ZoomView in region_layout, split, zoom_view | surfaces/splits, presentation/zoom_view | Pane edges, dividers and clipping under zoom |
| Button, Label in controls, Link, SelectableText, Breadcrumb, Chip in their own modules | presentation/typography, controls/link, editing/selectable_text | F01–F02, icon-only, rich, rotated and ellipsized variants |
| Checkbox, Toggle, RadioGroup, InlineChoice, SegmentedControl in choice_controls, InlineToggle and InlineReadout in inline_controls | controls/choice_controls, controls/segmented_control | Inline versus framed insets, marks and labels |
| TextField, TextArea, SearchField, DraftEditor, InlineText, IntegerInput, DecimalInput, InlineInteger, InlineDecimal in text_fields | editing/narrow_fields, controls/inline_numbers | Rest to edit, placeholders, adornments, carets and steppers |
| Field, Form, PropertyGrid in field_status, form, property_grid | controls/forms, collections/property_grid | Top-aligned adaptive cells versus single-line peers, help and errors |
| Select, InlineSelect, MultiSelect, QuickPick, CommandPalette in select, multi_select, quick_pick, command_palette | collections/multi_select, collections/quick_pick | Trigger to popup, wrapped captions, trailing slots |
| Slider, InlineSlider, DragControl in numeric_controls, ColorPicker, ColorSwatch | controls/numeric_controls, controls/color_picker | Track endpoints, focus, readouts and swatches |
| ProgressBar, Spinner in progress, Trace, LevelMeter in live_widgets, Badged, Image and facade Svg | foundation/live_widgets, presentation/images, features/svg | Thin marks, badge overhang, scaling and adjacent text |
| VirtualList, Table, Tree, CollectionFilter in virtual_list, table, tree, collection_filter | collections/virtual_list, collections/table_editing, collections/tree | RowHeight, indentation, header joins and editor placement |
| Toolbar, Tabs, Accordion, Collapsible, HistoryButtons, HistoryNavigator in toolbar, tabs, collapsible, history_navigator | controls/toolbar, surfaces/tabs, collections/history_navigator | S01–S02, overflow, wrapping and collapsed headers |
| ToolWindowLayout, WindowLayer in tool_windows, windows | surfaces/tool_window_geometry, surfaces/windows | Docked and floating edges, grips and titles |
| Menu, ContextMenu, MenuBar, Popover, Tooltip in menu, menu_bar, popover | surfaces/menus, surfaces/tooltip_help | Icon columns, shortcut alignment, anchor and viewport edges |
| Dialog, AlertDialog, ToastHost, Banner, FileBrowser, FileDialog in dialog, notifications, file_browser, file_dialog | surfaces/transients, collections/file_browser, surfaces/file_dialog | Button rows, filters, body edges, transient sizing |
| Extras Knob, Fader, Gauge, RangeSlider, Document and Plot in their own modules | pert-ui-extras/tests/controls | Local dimensions versus theme changes, overlays, axes and document edges |
| Custom ControlBox, Painter, ControlState and line metrics in runtime | presentation/consistency, presentation/focus_ring | Public custom control beside a built-in peer |
| Gallery Sheet and page wrappers in apps/gallery/src/card.rs | gallery review and example headless sessions | Compare explicit ContentMargin with bare roots and nested panels |

This table records the initial comparison agenda. The decisions below
cover the families at the audited revision. Recheck new variants and
internal parts that do not implement Component directly before archiving.

## D2 comparisons on the same production revision

Run the probe above, then optionally run `bash plans/design-system/review.sh`
with ImageMagick 7. Open `target/design-audit/review.html` locally. Palette,
density and scale select unmodified CPU captures converted to PNG. Spacing
uses 100% throughout. The HTML surrounds each capture with a caption and
does not scale the image. No server or native window is required.

[Comparison scenes](comparisons.rs) use the same fixed fonts and zoom as
the first sample. Two runs produced identical measurement logs. The
observations below are for these inputs only. They are not golden values.

### V01. A single line aligns in a row but sits high in a grid

Compare a Label and a Button with identical body text. The vertical offset
of the button's text mask from the label's mask at 100% is in logical units.
The repeated string removes differences in ascenders and descenders.

| Composition | Compact | Standard | Comfortable |
| --- | ---: | ---: | ---: |
| Row or Wrap | 0 | 0 | 0 |
| Grid with fixed tracks or equal columns | 4 | 6 | 10 |
| Grid with an unpadded Container around the label | 4 | 6 | 10 |
| Form with the two controls as direct children | 4 | 6 | 10 |
| Row explicitly stretched to 80 units | 30 | 30 | 30 |

At 125% Standard the Grid offset is 6.4. Row and Wrap stayed aligned at
every sampled scale. [Grid](../../crates/pert-ui-widgets/src/layout/container.rs)
gives cells the full row height. [Label](../../crates/pert-ui-widgets/src/controls.rs)
paints from the origin, while Button centers its contents. A stretched row
exposes the same difference. [Form](../../crates/pert-ui-widgets/src/text/form.rs)
top-aligns measured children by contract. A Form with labeled Field children
is a separate case.

**Decision needed.** Trial centering single-line peers in grid cells. Check
what happens when the same label wraps, gains a second line or sits inside
a container. Compare with preserving the top edge of descriptions and
multiline editors. A global change to Label would also move standalone
text in oversized roots. Review those cases before changing measurement
or alignment defaults.

### F01–F03. Separate contact from obscured text

The focus comparison puts one control at its natural size in a Column.
It replays each mask and each focus border separately against the scene
background. For measurement only, a red border replaces the border paint
so contrast bands matching the background remain detectable. The original log shows
one pair per mask in draw order, outer then inner contact in physical
pixels. The current probe requires one focus outline in every case and
rejects an inner stroke before replaying the scene. A pixel with partial coverage can appear in both columns. The
counts include antialiased edges. They do not measure lost glyph area.

- **F01 SelectableText.** At Light Standard 100% the outer band shares 36
  pixels with the text and the inner band 41. The ring is drawn on top.
  This confirms the priority of the legibility fix above.
- **F02 Link.** The inner band touches the text at every sampled scale.
  At 75% and 125% the outer band also touches it. Link reserves FocusWidth,
  while [Painter](../../crates/pert-ui-runtime/src/painting/shapes.rs) draws an
  additional inner contrast band. The text is painted last. Compare a
  clearance allowance for both bands with the inline Breadcrumb, which
  uses the same link painter with more room.
- **F03 Removable Chip.** At Compact 75% the inner band touches the label
  and close glyph, and the outer band touches the close glyph. At Standard
  75% the inner band touches the close glyph only. [Chip](../../crates/pert-ui-widgets/src/controls/chip.rs)
  draws both glyphs over the frame. Review the small pill ends at fractional
  scales before increasing height or moving its remove target.
- Button, InlineText, Checkbox, Toggle, TextField and the active Breadcrumb
  segment showed no mask contact in this sample. Focus left all measured
  target bounds unchanged. The probe does not cover pointer press, selection,
  hover, caret strokes or arbitrary custom themes.

### S01–S02. Identify the owner of each gap

The 240 × 180 scene puts a Name label and Edit button below a toolbar or tab.
For tabs, the reference edge is the theme strip minimum for this one-line
title. For toolbars it is the measured lower edge. The second measurement
changes the active theme in place. Restoring it recovered the original
recorded geometry in all samples.

| Composition | Standard left inset / gap above row | Distinct metrics | Owner |
| --- | --- | --- | --- |
| Column, wrapped toolbar or Column inside ScrollArea | 0 / 8 | 0 / 11 | ItemGap |
| RegionLayout | 0 / 8 | 0 / 13 | ResizeWidth, including the divider |
| Column with explicit zero | 0 / 0 | 0 / 0 | Caller |
| Column inside Group | 12 / 8 | 17 / 11 | GroupPadding and ItemGap |
| Column inside a padded page | 12 / 8 | 23 / 11 | ContentMargin and ItemGap |
| Raw Tabs | 0 / 0 | 0 / 0 | Flush content allocation |
| Tabs with a padded page | 12 / 12 | 23 / 23 | ContentMargin |

The same eight units can be blank space or a divider. An unconditional
bottom margin on Toolbar would duplicate spacing in several parents. Test
a page-level default against full-width data views and nested groups. Compare
the short toolbar background in a start-aligned Column with the full-width
region toolbar before deciding which surfaces should stretch.

### A1 and A12. Check the source of fixed dimensions

Structural searches for `$A.gap($N)`, `$A.padding($N)`, `$A.row_gap($N)`
and `$A.column_gap($N)` covered widget and extras sources, the gallery and
examples. Most gallery matches for `padding(Length::from(12))` are generated
teaching recipes repeating the [workbench tile](../../apps/gallery/src/pages/bench.rs).
The [gallery tile](../../apps/gallery/src/gallery.rs) is a demonstration
surface. Treat its fixed size separately from default component padding.
These patterns miss local arithmetic and constants passed through helpers.
The implementation review traced the affected paths through measurement,
arrangement and paint. This search cannot rule out every local offset.

## Application review and decisions (D2–D4)

The [application scenes](references.rs) cover the D3 references, including
an empty directory and an invalid settings form. They use fixed Noto, the
two default palettes and Standard density. Each mounted scene goes from
1280 × 800 to 640 × 480, then 125% UI zoom at that size, then 1600 × 900
and back to its starting size at 100%. The original CPU frames returned
byte for byte at the end of the sequence on Linux. All content is local.
Buttons without a relevant action are inert in these layout samples.

| Areas | Evidence and priority | Decision for implementation |
| --- | --- | --- |
| A1, A12 | Gallery recipe duplication, fixed file metadata columns, floating-window minimums and Fader travel | Keep application examples, content widths, interaction minima and handle geometry separate from spacing. Use theme roles on pages. |
| A2, A9 | F01 loses ink. F02 and F03 have contact. The inline and framed peers in the comparison stay clear. | First reserve room for both focus bands before focus. Move selection, clip and hit testing together. Preserve zero-width themes. Check pill ends separately. |
| A3, A5 | V01, including a container around a label | Center shorter grid children like Row. Retain a full-cell option for surfaces, and top alignment for multiline descriptions. Keep standalone labels at the origin. |
| A4, A8 | S01 and S02. Dashboard cards and bare property labels meet the window edge. The editor and file panes already have internal organization. | Give page content a named ContentMargin wrapper. Keep tabs, split panes, raw roots and toolbars flush for full-width content. Do not accumulate margins on every child. |
| A6 | The dialog uses its own inset. Help and error text stay with the control as fields reflow into one column. | Keep Form top-aligned. Centering fields of different message heights would move their inputs apart. Field uses half ItemGap internally. |
| A7 | VirtualList and Tree use RowHeight. Table uses ControlHeight for headers and ControlPaddingX in cells. FileBrowser uses RowHeight and independent filters. | Keep row sizes caller-selectable. Review folder and entry filter relocation separately under the widget plan because it affects restored addresses. |
| A10 | Small zoomed toolbar moves controls into overflow, settings reflow and a long file name elides. | Keep collapse and ellipsis policies. Compare the restored frame as well as the narrow one. |
| A11 | Knob and Fader use local face dimensions and focus insets. RangeSlider follows control geometry. Document owns its line gutter. | Keep these dimensions local. Include extras in the structural guard. Compare plot annotations, a recent-items menu and a notification at rest in the additional reference scenes. |

A fresh read-only review of the initial findings at e12dd6d5 confirmed the
selection risk and the separate causes of grid and form placement. The
review did not run captures. No change to platform code, font discovery,
selection ownership or workspace schema is planned. The screen comparisons
are samples. They do not establish exhaustive coverage of every interaction,
custom font, style or renderer.

## Implementation and review (D5–D8)

Reproduce the fixed-font Linux CPU comparison from the repository root with
the scripts above. The viewport selector applies to the application scenes.
The probe now fails on focus contact, movement or unequal return frames.
The [geometry tests](../../crates/pert-ui/tests/presentation/default_layout.rs)
and [CPU fixture](../../crates/pert-ui/tests/features/layout_reference.rs)
run in workspace tests. See [visual review](../../docs/verification.md#default-layout-reference)
for the isolated command and the baseline update policy.

- **F01–F03.** The earlier focus and grid tests failed on the original
  implementation. Reserving clearance at rest preserved ink and geometry
  across both palettes, all densities and the sampled scales. An independent
  review exposed constrained links and missing leading clearance on removable
  chips at zero horizontal padding. Clip link captions and underlines together.
  Keep the remove target over its original trailing area when the icon moves.
  The original pointer and shared-height tests caught regressions in the first
  chip adjustment. MultiSelect now accounts for the chip's own padding and
  fractional line rounding. Compact breadcrumb measurements with a wider
  focus band initially gave a 97 × 28 segment for a 101 × 32 link. Reusing the
  link minimum during measurement and collapse fixed the discrepancy. A
  fresh read-only review rechecked the repair. The reviewers inspected code.
  The author ran the tests and reviewed the captures.
- **V01.** The identical short captions have zero vertical mask displacement
  in Row, Wrap and both Grid variants. Keep Form aligned at the top and
  reserve full-height hit surfaces with explicit stretch. Preserve keys
  and row height on alignment changes. The guide shows a page and grid.
- **S01–S02.** The toolbar, dashboard, property panel and compact panel use
  one page margin. The gallery page wrappers use the equivalent shorthand
  with their existing keys. The editor keeps a flush tab body. The toolbar hides
  trailing separators on each surface. The menu shows its keyboard
  highlight, inline leading icons and separator. The notification overlays the lower right of the plot, including
  axis content, while visible. This is the viewport overlay contract, so a
  page margin does not move it. Keep critical persistent content outside an
  overlay or use an in-flow banner. No page-specific pixel fixes were needed.
- **Regression checks.** Temporarily substituting GroupPadding for
  ContentMargin failed the distinct-role geometry test. A fixed inset of 13
  failed both geometry and image checks and produced the review artifacts.
  Both perturbations were reverted. A temporary Rust file in extras using
  `ColorRole::FocusRing` failed the structural gate. Replacing it with
  `painter.focus_ring(bounds, shape)` passed. The file was removed. A live
  ControlHeight change moves RangeSlider and Button together in every density.

Reproduce gallery samples with
`cargo run --locked -p pert-ui-gallery -- --screenshot --theme light chips window target/design-audit/chips.png`.
Compare the control matrix, forms, menus, toolbars, file browser and tool
windows with the isolated samples. The gallery also tests painting every
page at desktop and narrow fractional scale. These checks cover representative
states. They do not prove every intermediate animation frame, all application
data, native rendering or system font combinations.

The [font integration checks](#d8-font-integration) repeat the comparisons
with both sources after the switch to system fonts.

## Single focus outline follow-up

The gallery review found a residual dark stroke on selected segments,
checkboxes, pressed buttons and sliders. The first conditional treatment
left the common painter and pressed path unchanged. The shared painter,
combined frame borders, editable fields, links and chips now all use one
outline. Split handles and other thin focus marks already use one color.
The default focus blue differs from the pressed fill in both palettes.
Extra space around text and handles remains unpainted.

The expanded probe checks a selected segment, a checked checkbox, a held
button, both slider orientations and a fader in addition to the earlier
examples. At 75% in Compact, the vertical slider's outline touched the
last digit. Sliders now follow the interactive track bounds for focus
and validation, keeping separate readouts clear in both orientations.

Run the [gallery sweep](../../docs/verification.md#default-layout-reference)
alongside the probe. The sweep tags the optional contrast role and checks
each page for unexpected use during focus. It samples mounted instances
of virtual rows. It cannot cover every possible application state.

## D8 independent visual review

The review baseline was `eec3ca22`. Claude and agy received separate
read-only snapshots with the same review brief and CPU captures. The brief
covered default spacing, alignment, clipping, zoom, focus, hit regions and
coverage across built-in and optional controls. Reproduce the views with
`bash plans/design-system/run.sh` and `bash plans/design-system/review.sh`,
then open `target/design-audit/review.html`. Use both palettes and compare
small and zoom at actual size. The reviewers sampled the images and source.
The automated checks below are separate evidence.

Claude reported the following issues. A second Claude pass reviewed the
repairs in the diff and sampled the revised captures.

- The focused error field showed a mixed edge. The wrapper drew its own
  status border over the child's ring. The wrapper now leaves the outline
  to the focused control while keeping the message. Run
  `cargo test --locked -p pert-ui --test controls field_status` for warning,
  error, focus transfer and unchanged bounds. Compare the focused error
  dialog with the validation page, which also shows a focused warning and
  both unfocused states.
- The master list put bare labels against the upper left of fixed slots.
  A Row centers within its tallest child. The reference now measures its
  padded content with an estimated list. `Container::control` follows
  horizontal and vertical control padding independently. The probe checks
  that the Standard side inset exceeds the vertical one and the title
  remains centered, including at 125% zoom.
  The editor footer uses page margins. An icon toggle inside a Row keeps
  its square instead of stretching the initial of its name across a
  property column. These are composition choices. Raw list slots still
  accept edge-to-edge artwork and property editors can fill the value column.
- The compact panel dropped the parameter host before capture. Retaining
  it keeps the controls active. The probe now checks their semantics,
  the note insets and centering, the icon aspect ratio and the footer
  clearance at each application viewport, including the return frame.
- Keep the Link ink clearance and Checkbox control padding. Columns align
  outer boxes. Text and glyphs inside interactive boxes reserve their own
  focus and hit area. The file browser reserves sortable metadata
  columns until the name would fall below its minimum. Dropping Modified
  can expose more of a filename at higher zoom. See `Columns::across` and
  the narrow column tests in `collections/file_browser.rs`. Filter placement
  remains a separate A7 decision.
- Dialog action emphasis, plot overlays and the different handle artwork
  on a fader and a slider are presentation choices. The reference views
  exercise Standard density. The isolated comparisons cover all densities.
  The gallery sweep and interaction tests sample mounted controls and
  cannot establish every application's pointer routing or native output.

Agy independently confirmed the double status frame, stretched property
toggle, file column tradeoff and interactive text insets. Additional findings
and decisions follow.

- A collapsed toolbar left a separator after Save. A separator now needs
  a visible group on either side on the same surface. Both reviewers
  rechecked whether hiding a separator could leave a leading divider
  in an open overflow. The open-menu test found zero, one and zero
  dividers before, between and after its groups respectively. The strip
  and overflow now share the visibility rule. Leading, repeated and
  trailing separators are covered in the strip as well. Run
  `cargo test --locked -p pert-ui --test controls toolbar`.
- A segmented control clipped the whole group outline at internal edges.
  Each active segment now owns its full outline, with square interior
  corners. Check `the_middle_segment_owns_all_four_focus_edges`.
- A rejected drag face covered its value with the validation outline.
  Drag faces and sliders now share one outline path. The error color
  uses the control bounds. Claude's recheck found that using a single
  constant width would hide focus during an error. Field frames and
  numeric controls now keep the error color and change from BorderWidth
  to FocusWidth. The knob conflict test checks focus and blur on every
  face with a readout. Both reviewers checked the corrected behavior
  against the test evidence. A custom theme that assigns equal border
  and focus widths loses this distinction. Test the shared painter with
  `cargo test --locked -p pert-ui-runtime --lib invalid_fields_keep`.
- Endpoint thumbs reached the focus stroke at minimum and maximum.
  Keep pointer travel, picking radii and centers unchanged. Reserve space
  inside the visual thumb at rest and during focus. The first experiment
  shortened travel and failed grab-offset and narrow-track tests. The
  revised probe isolates the endpoint artwork and the ring, including
  both handles of a RangeSlider. It also shows the knob, whose outer marks
  now use the same clearance as the fader. Check knob artwork visually,
  since the mask comparison there only tests the readout.
- Menu leading icons belong to the label. The example has a group of
  recent items with icons and a separate plain command below the divider.
  Only check and radio marks reserve a shared mark column. The earlier
  description incorrectly called the inline icons a column. Dialog width
  still follows the offered space. The toast stays at the overlay edge.
- These samples do not cover every interaction combination, custom theme
  or native renderer. The automatic pixel fixture remains intentionally
  small. Resize restoration compares each application with itself, so the
  actual-size visual review still matters.

## D8 font integration

On Fedora 45 Linux, the integrated code at `1d34db40` includes the F5
system-font defaults from `68ef14ad`. For a repeatable CPU comparison run
these commands from the repository root with dependencies cached.

```sh
PERT_UI_FORBID_SYSTEM_FONTS=1 bash plans/design-system/run.sh
bash plans/design-system/review.sh
bash plans/design-system/run.sh system
bash plans/design-system/review.sh system
```

Open `target/design-audit/review.html` for fixed Noto and
`target/design-audit-system/review.html` for installed fonts. Each run
uses its own directory. System mode enables the facade's `system-fonts`
feature and resolves fonts lazily through `pert_ui::system_fonts()`.
The fixed run passed with discovery forbidden. SHA-256 checks of the
pre-integration PAM captures from `3e886021` matched every regenerated
counterpart byte for byte. No fixture was replaced.

With both sources the sampled Row, Wrap and Grid text masks stayed
vertically aligned. At Standard density and 125% display scale the test
row grew from 32 to 60 logical pixels as the viewport narrowed from 800
to 250. The button stayed centered, the next row stayed clear and disabling
text mask clips in the replay exposed no lost ink. Switching the body role
to the monospace family changed line breaks. Restoring the original family
restored the narrow image exactly. The installed fonts also rendered the
Chinese and Arabic fallback sample. The zoomed validation dialog and
master list retained the single outline and centered, inset titles.

Compare layout relationships across sources. The system font metrics
depend on the installed catalog, so the fixed reference alone is the
portable comparison for this Linux setup. These checks cover CPU layout
and painting. Native platform evidence is separate, including NATIVE-06
for Windows and macOS.
