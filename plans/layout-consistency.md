# Consistency by construction: audit and hardening plan

Status: **closed (2026-12-09):** two audits complete; verified defects fixed
(0.3.139); `ControlBox`, `RowHeight`, `Painter::fill_line`, `Painter::focus_ring`,
`ColorRole::Selection`/`Shadow`, contrast/narrow-width/wrapper guards and the
gallery Control matrix page implemented (0.3.140–0.3.154); public control,
activation, panel and baseline primitives, popup row height sizing, narrow menu/
stepper and divider-grip fixes, advisory `ValidationSeverity` checks and the
`ast-grep` consistency guard completed in 0.3.155. Explicitly deferred items
that belong in separate design plans are recorded below. Line numbers in the
audit section are as of main `46498e9`; paths without a prefix are under
`crates/pert-ui-runtime/src/`.

## Goal

An application built with only the defaults should look and behave as one
system. Today each component restates the shared conventions from raw
`MetricRole` and `ColorRole` reads, so consistency depends on every author
repeating them correctly. The plan moves the conventions into shared, public
primitives, so that a built-in or custom component inherits them and a design
change is made in one place.

## Evidence and its limits

- First audit: five read-only passes over control geometry, row geometry,
  state rendering, surfaces/containers/typography and interaction (themes 1
  to 9).
- Second audit: an independent pass by a model of another family. It checked
  the first audit's claims against the code and added themes 10 to 17. Its
  corrections are applied below; where it showed that a difference is a
  documented decision, the item says so.
- About forty claims across both audits were rechecked by hand and held,
  including every item under "Likely defects" marked *verified*. The rest is
  as reported. Contrast ratios are the second audit's arithmetic from the
  palette tables and were rechecked only for `Warning`.
- No audit ran the code. Items marked *plausible* follow from reading the
  code and need a failing test before they are treated as defects.
- An audit cannot tell an intended difference from an accidental one. Each
  difference is a question until the design rule is written.

## Findings by theme

### 1. Control box

Majority rule: height `max(ControlHeight, text + 2 * ControlPaddingY)`,
horizontal inset `ControlPaddingX` per side, text centered by line box,
`CornerRadius`, minimum width `ControlWidth` for framed anchors.

- The height rule is written out in about ten places, among them
  `controls.rs:860`, `choice_controls.rs:494`, `select.rs:1392`,
  `multi_select.rs:681`, `text_fields.rs:2675`, `menu_bar.rs:359`,
  `collapsible.rs:57`, `tool_windows/stripe.rs:452`. Tabs use the same shape
  with `TabHeight` as the floor (`tabs.rs:821`).
- The clamped inner box, the lead offset `PaddingX + IconSize + IconGap`, the
  icon square `IconSize.min(h)` and the centering arithmetic are each
  repeated in five to ten files; `layout::centered` exists but many files
  write the expression inline.
- Deviations from the majority:
  - fixed `ControlHeight` with no text term (inline segmented
    `choice_controls.rs:1402`, inline Select `select.rs:1385`, InlineText
    `text_fields/inline_text.rs:893`, InlineToggle `inline_controls.rs:376`,
    Breadcrumb `breadcrumb.rs:488`);
  - one `ControlPaddingY` in total (InlineField `text_fields/inline.rs:442`);
  - half padding (`PaddingX * 0.5` at `select.rs:1382`,
    `text_fields/inline.rs:427`, `text_fields/inline_text.rs:884`, and in
    effect the breadcrumb crumb, which adds one `PaddingX` around centered
    text; `PaddingY / 2` at `chip.rs:172`, `multi_select.rs:1085`);
  - no control padding (Link, `link.rs:218`);
  - minimum width: `ControlWidth`, `ControlHeight` or none, by component.
- Local literals: switch thumb and check insets
  (`choice_controls.rs:585-608`), tab indicator `3.0` (`tabs.rs:1762`), text
  field preferred widths (`text_fields.rs:2678`), slider length
  `ControlWidth * 3.0` and thumb `0.65` (`numeric_controls.rs:1018, 1515`).

### 2. Rows

Four row implementations exist: `OptionList` (Select, menus, context menus),
`ChoiceRow` (MultiSelect), `PickRow` (QuickPick, command palette, history)
and the `VirtualList` slot (Tree, Table, file browser).

- Height: OptionList and ChoiceRow use the control rule; PickRow has no
  padding term (`quick_pick.rs:1740`); Tree, Table and the file browser take
  a caller `f32`, so rows do not follow density, and
  `FileDialog::DEFAULT_ROW_HEIGHT` is 24, below `ControlHeight` in every
  density.
- Virtualization estimates are literals (`multi_select.rs:15` 28,
  `quick_pick.rs:1503` 32) that equal `ControlHeight` in one density each.
- Highlighted (keyboard or hover) row: `Primary`/`OnPrimary` in OptionList
  and ChoiceRow, where the chosen value is shown by a check mark; selected
  row: `TabSelected` in PickRow and VirtualList, with a separate
  `SurfaceHover` hover.
- Keyboard-active row: rounded ring (OptionList), rectangular ring
  (VirtualList, Table cell). ChoiceRow and PickRow draw none because focus
  stays in their search field.
- Mark column: reserved only when some row is marked (OptionList), always
  (ChoiceRow). Radio marks differ: ring plus `0.5 * side` dot in RadioGroup
  (`choice_controls.rs:1599`), bare `0.4 * side` dot in menus
  (`select.rs:351`).
- Grouping: headings in Select, an inline prefix in MultiSelect.
- Row background painting, press/release activation and "pointer owns the
  highlight" tracking are each implemented per row kind.

### 3. State rendering

- Focus is drawn six ways: border replaced (`field_frame`, `control_frame`,
  Chip, Link), separate inward rounded stroke (most controls), rectangle
  (lists, table, swatch, picker, zoom view), `rounded_top` (tabs), line
  recolor (dividers), and `Primary` border for focus-within (Group, floating
  window, tool panel). There is no keyboard-only focus concept. A control
  that paints children under its ring needs two draw commands
  (`docs/rendering-platform.md`), so one helper cannot merge them all.
- Disabled is expressed five ways: dedicated frame plus outline (Button,
  Select, MultiSelect), muted content with an unchanged frame (text fields
  and most others), accent swapped to `Muted` (checkbox, radio, switch,
  slider, knob), muted border (swatch, picker), `Divider` (splits).
- Error is drawn four ways, at `FocusWidth` or `BorderWidth`; `Warning`
  exists only in `FieldStatus`.
- Pressed is missing on Select and MultiSelect anchors, checkbox, switch,
  radio, segmented, tabs, list rows and toast buttons. Hover is missing on
  radio rows and color picker parts.
- Read-only: text fields only hide the caret and stay focusable; choice and
  numeric controls render as disabled and lose focus. The text-field half is
  the documented contract ("Revoked editability keeps focus, selection and
  copying", `docs/contracts.md`); whether the other controls should follow is
  open.
- The state-to-role ladders are repeated: frame roles (`controls.rs:920`,
  `select.rs:1555`, `multi_select.rs:1263`), divider roles (`split.rs:890`,
  `tool_windows/divider.rs:342`, `property_grid.rs:802`), the
  `enabled ? OnSurface : Muted` ternary in about a dozen places.
- Role structure: text fields have no `PaintRole`, and disabled frames belong
  to no group. Both are documented ("Enabled Button, Select and MultiSelect
  frames share `ControlSurface`. Disabled frames have separate roles",
  `docs/contracts.md`), so a change is a contract change. `TabSelected`
  doubles as list selection; `SurfaceHover` serves hover, Link pressed and
  panel focus-within.

### 4. Transient surfaces

- The panel frame is built four ways: `transient_panel` (popover, select,
  menu, dialog, quick pick), `help_panel` with its own roles (tooltips),
  `ColorRole::Surface` (MultiSelect popup, toasts, floating windows), and
  painted by hand with the shared roles (toolbar overflow, `toolbar.rs:1178`).
- Panel padding uses four roles: `ControlPaddingX` on all sides, `GroupPadding`
  (dialog, banner), `ItemGap` (quick pick), none (floating window).
- Placement is inline branches in `runtime/tree.rs:2124-2211` plus
  `dialog.rs:514`, `quick_pick.rs:1315` and `place_help`; only tooltips have
  an anchor gap, only dialog and quick pick keep a window margin.
- There is no elevation or shadow role; separation is the panel border.
- Titles: `Heading` for Group and AlertDialog, `Body` for floating and
  tool-window headers.

### 5. Containers and composition defaults

- Group, Toolbar and Banner pad by default; nothing pads a window root, tab
  body, split pane or floating-window content. `ContentMargin` is documented
  as opt-in. The shipped examples disagree with each other: `live_mixer.rs:542`
  and `diagram_editor/app.rs:910` add it at the root, while `getting_started`,
  `inventory` and `log_explorer` leave the root flush. The gallery pads
  floating-window and tab content by hand
  (`apps/gallery/src/pages/surfaces.rs:548, 645`).
- Nested padding adds up: a Group in a Group or in a Dialog pads twice.
- `Align` has no baseline; a Row centers boxes, so text of two sizes sits on
  two baselines. The gallery lowers a caption with a padded container for
  this reason (`apps/gallery/src/shell.rs:552-564`). `Wrap` has no `align`.
- No container default uses `SectionGap`; gallery pages set it by hand
  (`apps/gallery/src/pages/start.rs:291`, `pages/data.rs:657`), and several
  pages pass literal paddings and gaps.
- `Form` arranges opaque elements in equal columns with labels above;
  `PropertyGrid` is the label-and-editor layout. This split is by design.
- `Dialog` supplies no title, button row or close affordance; an example
  builds its own button row (`diagram_editor/app.rs:834-886`).
- The gallery wrote its own components for needs a default could meet:
  readable-width page (`apps/gallery/src/card.rs` `Sheet`), two columns that
  stack when narrow (`Beside`), fixed header over a filling body
  (`shell.rs` `ExamplePage`), labeled setting rows
  (`pages/tools/appearance.rs:394`).

### 6. Typography

- Line height is the literal `size * 1.4` (`text.rs:1325`), documented as
  fixed, not a theme value.
- Tooltip help is `Micro`, as the contract specifies; Field help is
  `Caption`.
- Overflow policy varies: Label and PropertyGrid labels wrap by default with
  opt-in ellipsis; window, tool window, file rows and quick pick ellipsize;
  Button, Chip, tab, checkbox, radio and segmented labels are measured
  unconstrained and clipped. Button, checkbox and radio clip only at the
  component's outer bounds, so text can paint across padding and border.
- Vertical centering is by line box everywhere but written two ways; only
  the captioned Select and the inline controls align baselines.

### 7. Interaction

- Activation: `ActivationState` is the shared machine; Collapsible, the tool
  stripe and the menu-bar title re-implement it. By keyboard, the menu-bar
  title and VirtualList rows act on press and the rest on release. By
  pointer, rows in menus and popups activate on release while VirtualList
  selects on press.
- Navigation: no shared helper. Arrows wrap in Select, radio, tabs, menu
  bar, MultiSelect, QuickPick and toasts, and clamp in VirtualList, the tool
  stripe and Accordion. "Page" has four definitions. No type-ahead exists.
  MultiSelect and QuickPick have no Home/End because those keys move the
  caret in their search field.
- Stepping: the 0.01 / 0.001 / ×10 triple is defined in both
  `numeric_controls.rs` and `color_picker.rs`; the divider steps 8 and 32
  are bare literals in `split.rs:870`, `tool_windows/divider.rs:317` and
  `property_grid.rs:925`; Shift means fine on value controls, coarser on
  dividers, and resize instead of move on windows.
- Pointer: `DRAG_THRESHOLD` (`drag.rs:15`) and `ClickCounter::DEFAULT_DISTANCE`
  (`click.rs:86`) are separate definitions of 4.0 with different metrics, and
  callers compare with `>=`, `>` or one axis only. There is no minimum hit
  target. The autoscroll ramp is copied three times.
- Enablement: every handler tests its own cached flag, under differing names.
  The contract deliberately separates availability from editability and lets
  a partial permission disable one action, so a shared gate must keep those
  distinctions.
- Timing: tooltip delay, caret blink, stepper hold, toast lifetime and
  autoscroll interval are private constants or literals, not settings.
- Inspection: `Component::inspect` defaults to empty details and nothing
  requires a role for an interactive component.

### 8. Public reach

A custom component cannot use, and so must re-derive: `control_frame`,
`field_frame`, `focus_ring` and `Painter::focus_ring`, `ActivationState` and
its helpers, `Caption`, `transient_panel`, the scrollbar module,
`list_selection::Gesture`, and every row type. `TextLayout::first_baseline`
and `first_line_box` are `pub(crate)`, so baseline alignment is impossible
outside the crate. This conflicts with the rule that built-in widgets stay
reproducible through the public contract.

### 9. Development validation

Present: geometry validity, empty hit area, sibling overlap, unbounded
collection, parent escape, collapsed parent, fixed-slot overflow, shortcut
conflicts. Absent: unequal sibling heights or baselines in a row, clipped or
truncated text, content outside the window, hit area below a minimum,
doubled nested padding, an interactive component without a role or name.
Every `ValidationCode` is shown as an error today, so advisory checks need a
second severity; intentional ellipsis and centered rows must not be flagged.

### 10. Density, scale and pixel grid

- Body text has no slack in a control. `BodySize` is 14 in every density and
  the line height 19.6 rounds up to 20, so `20 + 2 * ControlPaddingY` equals
  `ControlHeight` exactly in all three densities
  (`runtime/theme.rs:275-292`). Anything that makes the line taller pushes a
  text-measured control above its fixed-height neighbours: a scale where the
  rounded line exceeds 20 logical pixels, or an inline icon in Comfortable,
  where `IconSize` 20 exceeds the 19.6 line. *Plausible.*
- The density table has irregular steps: `IconSize` 16/16/20, `TabGap`
  2/2/3 (half of it is used as an offset, `tabs.rs:1708`), `ContentMargin`
  8/12/20 beside `GroupPadding` 8/12/16.
- Layout is unsnapped. Rounded shapes snap their edges and keep borders at
  least one physical pixel (`shapes/prepare.rs:588`), but one-pixel lines
  drawn as plain rectangles do not: dividers (`views.rs:981`, `split.rs:907`),
  table and tab separators (`table.rs:2686`, `tabs.rs:1675`), menu-bar and
  property-grid dividers, link and composition underlines and the text caret
  (`text_selection.rs:206`). At fractional scales sibling lines can differ by
  a pixel, and below scale 1 a line can miss every pixel center.
  *Plausible.*
- Text is positioned at fractional origins in the default text mode, so a
  centered label can land on a half pixel (`layout.rs:344`). *Plausible.*
- Standalone icons and inline icons use two raster paths. `Painter::icon`
  rasterizes at the next power of two and scales down
  (`drawing.rs:1649-1670`); icons inside `RichText` rasterize at the exact
  size. The same chevron is drawn through both (inline in Breadcrumb and
  menus, standalone in Collapsible, Tree, Tabs and Table).
- The two renderers can differ on unsnapped rectangle edges that fall on a
  pixel center, and the GPU gradient shader and the CPU evaluator disagree in
  a narrow band at a hard stop whose first stop is not at zero
  (`crates/pert-ui-wgpu/src/gradients.wgsl:68-81` against `gradient.rs:469`).
  *Plausible.* The CPU and GPU pixel parity check needs a native session and
  does not run in CI.

### 11. Color and contrast

- `Warning` has the same value in the light and dark palettes
  (`runtime/theme.rs:789`), and `Field` paints warning text and outline in
  it (`field_status.rs:82`). On the light surface that is about 1.75:1.
- The focus ring is `FocusRing`, equal to `Primary`, drawn inward over the
  control's own fill. It has little contrast on button and selected fills
  and none on a `Primary` or pressed fill. `ColorRole::FocusRingContrast`
  exists for this and no component uses it.
- Reported low pairs: `Muted` placeholder on the MultiSelect trigger's
  button fill; match highlight on a selected quick-pick row; progress and
  meter fills on an `Outline` track; the light scrollbar thumb; light
  `SurfaceContainer` against `SurfaceHover`, which makes the floating-title
  hover invisible.
- Foreground roles used on a fill they are not paired with: floating window
  title in `OnButton` on a surface fill (`windows.rs:1515`); `OnSurface` on
  `ButtonHover` for clear and stepper buttons (`text_fields.rs:2864`);
  `OnSurface` on `TabSelected` in the tool stripe (`stripe.rs:736`);
  `Surface` used as a foreground for switch thumbs
  (`choice_controls.rs:594`). There is no `OnTabSelected`.
- Seeded palettes keep the built-in luminances, so they inherit these pairs.
- The palette contrast test covers the core pairs, not the pairs listed here.

### 12. Resilience to content and size

- `Editor::input_state` computes `x.clamp(ix, ix + iw - w)` with `w` capped
  to `iw` (`text_fields.rs:3225-3228`); if rounding makes the upper bound
  smaller than `ix`, `f32::clamp` panics. *Plausible.*
- `FloatingWindow::measure_limits` raises the minimum to the chrome floor
  without capping it by the caller's maximum (`windows.rs:1119-1138`), and
  `SizeLimits::new` then returns `InvertedBounds`. `size_limits` documents
  this; a density switch that raises the floor above a maximum that was
  compatible fails layout the same way.
- `Field::measure_limits` shapes its label and message unwrapped
  (`field_status.rs:865`) while measure and arrange wrap them, so the hard
  minimum height is too small when they wrap.
- `ScrollArea::arrange` gives the child the viewport width, or its hard
  minimum, unless the axes are horizontal only (`views.rs:685-693`), while
  the scroll extent uses the content width. Whether content that is wider
  than the viewport under both axes is arranged at its full width needs a
  test. *Plausible.*
- `Container::arrange` places the child at the padding offset even when the
  container is smaller than twice the padding (`containers.rs:407-412`).
- Narrow allocations: the Select chevron is part of the unclipped caption and
  leaves the control; MultiSelect placeholder text paints over its chevron;
  menu shortcuts overlap labels; inline steppers overlap the value.
- Wrappers that do not forward their child's hard minimum: Tooltip, Popover,
  Dialog, Menu, ContextMenu, Banner, RegionLayout, ColorPicker. A Button in
  a Tooltip loses its minimum width in a Row or Grid. Button is the only
  leaf control that implements `measure_limits`.
- Text wider than the raster limit fails layout in every control that
  shapes unwrapped text and does not handle `TextError::TooLarge`; Label,
  SelectableText and TextField handle it.
- Breadcrumb and Tabs shape every label several times per layout.

### 13. Public vocabulary

- Text arguments: `Group::titled` (`views.rs:174`) and
  `InlineText::placeholder` take `impl Into<String>`, unlike the other title
  and placeholder builders, which take a text source.
- Axis: `Orientation`, `MeterAxis`, `SplitAxis` and `Divider::vertical()`
  name the same choice four ways.
- Spacing: `gap` on Row, Column, Wrap and Grid; `spacing` on Divider;
  `RichText::gap()` appends a span. Padding is one value for all sides.
- Collection row heights are bare `f32`, not `Spacing`.
- Peers that differ: `label` on the inline family but `name` on InlineToggle;
  `value_style` on Slider and Knob but `style` on InlineSlider; `icon` on
  ToolWindow and InlineToggle but `leading_icon` elsewhere;
  `Choice::disabled()` without an argument but `PickItem::disabled(bool)`;
  `QuickPick::width` fallible but `TableColumn::width` not; `Container` has
  both `limits` and `size_limits`; Tabs has `reorderable` without the
  `reorder_permission` of the collections; Collapsible has `bind_expanded`
  without `on_change` and Accordion the reverse.
- Missing on comparable components: no tooltip builder on controls, so every
  icon button is wrapped in `Tooltip::command`; number inputs lack the text
  field's placeholder, clear and icon builders.
- Defaults that differ: ScrollArea scrolls vertically, a Tab body both ways;
  RegionLayout dividers start locked, the other dividers resizable; inline
  number fields are monospace, number inputs are body text.

### 14. Scrolling

- Scrollbars are overlay thumbs without a track. `OptionList` scrolls with
  no scrollbar at all (`select.rs:272-380`).
- A Table reserves the corner on its horizontal bar, but its body list passes
  no reservation (`virtual_list.rs:1929-1939`), so the vertical thumb runs
  into the corner.
- Only ZoomView maps Shift plus vertical wheel to horizontal movement.
  Over a Table body the list handles the vertical part and the horizontal
  part of a diagonal wheel is lost.
- `OptionList` and ZoomView always consume the wheel; the other scrollers
  let it pass at their limits.
- Focus moves scroll every enclosing scroller, but caret movement in a text
  field scrolls only the field. Selection drags in text fields do not
  autoscroll.

### 15. Icons and indicators

- Inline icons always take `IconSize`, whatever the text size beside them.
- Check, radio and switch marks are drawn from local literals; the `Icon`
  variants for checked and unchecked boxes and radios are unused.
- Close buttons differ: a round `SurfaceHover` pill on Chip, a rounded
  `ButtonHover` rectangle in text and search fields.
- Resize affordances have four styles; SplitPane aligns its grip to the
  pixel grid and the tool-window divider does not
  (`tool_windows/divider.rs:362-382`).

### 16. Tests as guards

Guarded: core palette contrast, the focus ring on a pressed button, disabled
framed controls, Group padding and scrollbar metrics across densities,
Button and Label centering at three scales, the split grip's symmetry, and a
gallery paint-and-validation run at a few sizes.

Not guarded: equal height and alignment of different controls in a row
across densities; rendered controls at fractional scales; a narrow-width and
long-text matrix over all controls; wheel behaviour in nested scrollers; a
state matrix across controls; the contrast of the pairs components actually
paint; CPU and GPU parity in CI.

### 17. Gallery

The gallery groups controls by category and its workbench shows one
component at a time. No page puts all controls on one row or shows them
across states and densities, so differences between components are not
visible in one view.

## Likely defects

Fixed in 0.3.139, each with a regression test unless noted:

- MultiSelect placeholder inset (`ControlPaddingY` where Select uses
  `ControlPaddingX`); chips keep their tighter lead.
- AlertDialog buttons left-aligned; they now end at the trailing edge.
- The MultiSelect popup bypassed `PaintRole::PopupBackground`.
- Toast buttons bypassed `PaintRole::ButtonFrame*` and showed no pressed
  state.
- `Warning` was unreadable on the light surfaces; the palette contrast test
  now covers warning text.
- `Field::measure_limits` shaped its texts unwrapped and failed on a long
  message.
- The Table body's vertical thumb ignored the corner reservation.
- `Group::titled` and `InlineText::placeholder` took a `String`.
- Without a dedicated test: the vertical tool-stripe button padded
  horizontally with `ControlPaddingY`; the Collapsible header had a square
  hover fill and a rounded focus ring (the ring is now square);
  `tabs.rs` spelled out `activation::alt_only`.

Verified but left open, because the fix is a design decision:

- MultiSelect and QuickPick size the popup as `ControlHeight * rows`
  (`multi_select.rs:846`, `quick_pick.rs:1487`) although their rows can
  measure taller. The list measures its rows during arrangement and keeps
  the extents to itself, so the popup cannot read them; this belongs to the
  row primitive.
- `ColorRole::FocusRingContrast` is unused while the inward ring loses
  contrast on filled controls. See the focus-ring decision below.

Not a defect: `FloatingWindow::measure_limits` returning `InvertedBounds`
for a maximum below the chrome floor is the documented and tested contract
of `FloatingWindow::size_limits`. That a density change can turn a
compatible maximum into an incompatible one remains a question for theme 12.

Plausible, to confirm with a test first: the `Editor::input_state` clamp
panic; one-pixel lines at fractional scales and below scale 1; the hard-stop
difference between the GPU and CPU gradients; `ScrollArea` child width under
both axes; a text-measured control growing above `ControlHeight`.

## Proposed primitives

Each is public, used by every built-in component of its kind, and replaces
the direct metric reads listed above.

1. Control box: height, padding, inner box with a content clip, minimum
   width reported through `measure_limits`, radius, baseline and icon slots,
   with named variants (framed, inline, compact) in place of the local
   `* 0.5` factors.
2. Row: height, inset, mark column, trailing column, heading and separator
   bands, selection/hover/active surface; one virtualization estimate derived
   from the same rule; a density-following default for collection rows.
3. Interaction state: one mapping from (hover, pressed, focused, disabled,
   read-only, selected, invalid) to frame, ring and text roles, with a small
   set of documented frame kinds, and one rule for which foreground role
   pairs with which fill.
4. Panel: one frame, padding rule, anchor gap and window margin for every
   transient surface; one placement helper.
5. Hairline and indicators: one way to draw a one-pixel line that snaps to
   the pixel grid, one icon raster path, and shared check, radio, close,
   chevron and grip marks.
6. Composition defaults: baseline alignment in `Row`, a standard dialog
   header and button row, a readable-width page container, a tooltip builder
   on controls.
7. Behaviour helpers: public activation, one list-navigation helper with one
   page definition and a stated wrap rule, one stepping definition, one drag
   threshold, wheel rules shared by every scroller, timings in one place.
8. Guards: an `ast-grep` rule that component modules do not read the control
   metrics directly or use geometry literals, with an explicit exception
   list; invariant tests over the primitives in the facade's `presentation`
   binary across densities and scales; a narrow-width and long-text matrix
   over every control; a contrast test over the pairs components paint; a
   control-matrix page in the gallery.
9. Development validation for application authors: the absent checks listed
   under theme 9, as advisories.

### Objections from the second audit

These came from checking the first draft of this list against the contracts
and are reasons to change or drop a proposal:

- Padding window roots and panes by default breaks edge-to-edge shells: menu
  bar, toolbar, tool windows, canvases and scroll areas whose scrollbar
  belongs at the pane edge. `ContentMargin` is documented as opt-in. A page
  container that pads (primitive 6) meets the need without changing roots.
- Context-aware nested padding conflicts with measurement being a cached
  function of the component, its children and its constraints
  (`docs/contracts.md`); there is no ancestor channel. Removing an inner
  Group's padding would also put text against its border. A validation
  advisory fits better than automatic suppression.
- A single enablement gate conflicts with the separation of availability,
  editability and partial permissions. A shared helper must stay
  component-scoped.
- Baseline alignment needs more than a new `Align` variant:
  `Component::measure` returns only a size, and the measurement cache stores
  only a size, so the layout contract has to carry a baseline.
- A label column in `Form` would duplicate `PropertyGrid`.
- Keyboard-only focus would add a global input-modality state that the focus
  contract does not have today.

## Decisions needed before design

- Which deviations in themes 1 to 3 are intended variants (inline, compact,
  pill) and which collapse into the majority rule.
- One highlight and selection color for rows and menus, or two with a
  stated rule.
- Whether the focus ring moves outside the control, uses the contrast role,
  or stays inward.
- Whether focus is keyboard-only.
- Whether read-only choice and numeric controls stay focusable like text
  fields.
- Arrow wrap or clamp, per kind of collection.
- What Shift means on dividers.
- Whether `ControlHeight` gets slack above the body line, and whether the
  density table is regularized.
- Whether collection rows follow density by default.
- Whether an elevation role is wanted.
- How far the vocabulary in theme 13 is unified while the library is
  unpublished.

### Settled 2026-12-07

Each decision was evaluated by a second agent (agy) and the outcome below is
the agreed one. Implemented items are recorded in `docs/contracts.md` and the
changelog.

- Control box: implemented as `ControlBox` with framed, inline and chip
  variants; inline toggles and segments take the inline padding.
- Selection color: implemented as `ColorRole::Selection`/`OnSelection`,
  separate from `TabSelected` and `Primary`.
- Focus ring: unchanged. An outer ring in `FocusRingContrast` was rejected
  because that role equals the canvas in the built-in palettes. A two-band
  ring drawn as one shape is the candidate; it needs a renderer design first.
- Keyboard-only focus: deferred with the focus ring.
- Read-only parameter controls: implemented; focusable, full contrast,
  `read_only` semantics. Open: `editable`/`read_only` builders for
  signal-bound choice controls, which need a reconciliation rule for a
  changed permission and a review of their own.
- Arrow wrap: implemented; one-dimensional strips of commands wrap, lists
  and trees clamp.
- Focus ring, 2026-12-08: implemented as two bands (0.3.152). The ring stays
  inward, `FocusWidth` wide in `FocusRing`, and a band one logical pixel
  wide in `FocusRingContrast` follows directly inside it, so one of the two
  differs from any fill. It needed no renderer design: the inner band is an
  ordinary border shape with `ShapeStyle::inset`, which both renderers
  prepare through `PreparedShape`. Thin focus marks (dividers, the property
  grid's row mark) keep one color.
- Keyboard-only focus, 2026-12-08: not done, and no longer tied to the ring.
  It needs an input-modality state in the focus contract, which is a design
  of its own; the two-band ring removes the contrast reason for it.
- `editable`/`read_only` for signal-bound choice controls, 2026-12-08:
  implemented for the boolean and single-choice controls (0.3.152); a
  same-key description replaces the permission, a fixed denial applies at
  reconciliation and a bound one at update. MultiSelect has it too and
  still opens for reading; Slider and Knob bind parameters only, whose
  specification already carries read-only.
- Divider steps: implemented; 8 px, Shift 1 px, PageUp/PageDown 32 px.
- Height slack and density table: implemented in `ControlBox`; `TabGap`
  regularized.
- Collection rows: implemented as `RowHeight`; a metric follows density, a
  number stays fixed. Only the file dialog changed its default.
- Elevation role: initially deferred; reopened on 2026-12-07 and implemented as
  `ColorRole::Shadow` with analytic box shadows ([shadow-spec.md](rendering/shadow-spec.md)).
- Vocabulary: `Orientation` for meters and dividers, `style` on Slider and
  Knob. `SplitAxis`, `InlineToggle::name`/`icon` and `ToolWindow::icon`
  kept; removing `Container::limits` was tried and rejected because every
  caller grew.

Plausible defects, tested: one-pixel lines vanished at scale 0.75 (fixed);
controls outgrew `ControlHeight` at fractional scales (fixed); the editor
caret clamp could not be made to fail, the guard stays; a ScrollArea
scrolling both axes measures as documented and tested, not a defect; GPU
and CPU gradient parity passed on Fedora 45 GNOME/Wayland (Vulkan) in
0.3.152 (`docs/verification.md`).

Independent review, 2026-12-07: two fresh-context runs of the second agent
over the uncommitted change, read-only. The confirmed findings are fixed in
the same version: line snapping to the physical pixel grid, the scroll
anchor and pending reveal across a row height change, read-only
presentation and inspection, Shift with the page keys on dividers, and
documentation errors.

Follow-up read-only review of `57b6e92`, 2026-12-09 (fresh context, same
non-Claude model family as the earlier review; `57b6e92` was authored by
Claude): verified five remaining findings on `HEAD` and repaired them with
regression tests — `Group::reconcile` now invalidates when its bound title
source changes so the accessible name updates and subscribes, `RadioGroup`
and `NumericControl` now report `enabled` and `read_only` in inspection
properties as documented in `docs/contracts.md`, `VirtualList::arrange`
schedules an update when `RowHeight::Metric` changes during a pending reveal
even if the mounted range is unchanged, read-only `NumericControl` returns
`InputOutcome::Ignored` on primary press like other read-only controls, and
`Painter::fill_line`'s rustdoc and `docs/rendering-platform.md` match the
implementation.

### Guards, contrast, narrow widths and gallery matrix (2026-12-08, 0.3.154)

Implemented to lock the existing primitives and close part of the concrete
theme 10, 11, 12, 16 and 17 gaps before later primitive slices:

- **Contrast and paired roles:** `FloatingWindow` titles now paint in
  `ColorRole::OnSurfaceContainer` (matching floating tool windows) instead of
  `OnButton`; hovered clear, password-reveal, search-clear and inline stepper
  icons paint in `OnButton` over `ButtonHover`; empty `MultiSelect` triggers
  paint their placeholder in the frame's paired foreground (`OnButton` on
  `Button` when focusable, `Muted` on `SurfaceContainer` when disabled, each
  ≥ 4.5:1 in both modes); and light-mode `ScrollbarThumb` /
  `ScrollbarThumbHover` are darkened so the resting thumb is legible on white
  surfaces and the hovered thumb clears 3:1 contrast. `tests/presentation/theme.rs`
  now guards `(SurfaceContainer, Muted)`, `(Tab, Muted)`, `(SecondaryContainer,
  Muted)`, composited scrollbar thumb contrast, and actual rendered component
  color pairings in both modes.
- **Hard minimums and narrow-width clipping:** `Popover`, `Dialog`,
  `AlertDialog`, `Menu`, `ContextMenu`, `ToastHost`, `Banner`, `QuickPick`,
  `CommandPalette`, `Select`, `InlineSelect`, `MultiSelect`, `Checkbox` and
  `Toggle` now report or forward `measure_limits`; `Button`, `Select`,
  `MultiSelect`, `Checkbox`, `Toggle` and `RadioGroup` clip captions
  horizontally within their padding without slicing glyphs vertically at
  under-height allocations, and both `Select` and `MultiSelect` keep their
  trailing chevron visible and clip narrow captions before it;
  `Container::arrange` clamps child placement when narrower than twice its
  padding; and IME composition underlines draw through `Painter::fill_line` so
  they stay at least one physical pixel tall at fractional scales including
  0.75.
- **Automated guard tests (`tests/presentation/consistency.rs`):** wrapper
  and leaf `measure_limits` squeeze tests, equal row height across all
  densities and scales (`0.75`–`2.0`), narrow-width padding/chevron clipping
  and under-height matrix, default/read-only/disabled state matrix across
  modes and densities, and fractional-scale IME underline visibility.
- **Gallery Control matrix page (`apps/gallery/src/pages/matrix.rs`, `--page
  matrix`):** compares controls on one row, across default/read-only/disabled
  states and in 108-pixel narrow slots, with live Dark/Light and density
  switchers.

Independent review, 2026-12-08: fresh-context read-only review by Claude Code
over the uncommitted change. Every confirmed finding was repaired in the same
version: forwarding `measure_limits` in `boolean_widget!` (`Checkbox`/`Toggle`),
keeping parameter hosts alive on the gallery matrix page, strengthening narrow
padding/chevron/wrapper/hover/contrast test assertions, preserving full
vertical clip height at under-height allocations, preparing `Select`'s narrow
chevron in `arrange`, and tightening the plan's scope wording below.

### Public primitives, popup row heights, advisory validation and structural guard (2026-12-09, 0.3.155)

Completed to close the remaining practical scope of this plan:

- **Remaining narrow, divider and wheel fixes:** `OptionList` clips narrow menu
  row labels before the shortcut column with `IconGap` separation;
  `InlineField` lays out narrow minus/plus stepper buttons disjointly inside
  horizontal padding without overlapping each other or the value; docked
  tool-window dividers share `SplitPane`'s physical-pixel-aligned grip helper;
  and `tests/presentation/consistency.rs` guards menu shortcut clipping, narrow
  inline steppers, tool-window divider grip symmetry across scales
  (`0.75`–`2.0`), nested `ScrollArea` wheel pass-through at limits, and
  `ProgressBar`/`LevelMeter` gap separation from the `Outline` track.
- **Public reach (`pert_ui::component` & crate root):** exposed `ControlState`
  (with `button_paint_role`, `button_foreground`, `surface_foreground`),
  `Painter::control_frame`, `Painter::field_frame`, `ActivationState` (with
  `set_hovered`, `set_focused`, `cancel`, `reset`, `pointer`, `keyboard`),
  `TextLayout::first_line_box`, `TextLayout::first_baseline`,
  `BoxShadow::POPUP`, `BoxShadow::DIALOG`, `Container::transient_panel` and
  `Container::help_panel`, and unified the continuous keyboard step constants
  between `numeric_controls.rs` and `color_picker.rs`. `Container::transient_panel`
  / `help_panel` and `BoxShadow::POPUP` / `DIALOG` make raw multi-builder
  `Container` assembly the advanced path for custom popup styling.
- **Popup row heights:** removed literal `ROW_ESTIMATE` constants in
  `MultiSelect` and `QuickPick` in favor of `MetricRole::ControlHeight`,
  migrated `PickRow::measure` to `ControlBox`, and sized both popups' visible
  list heights from `ControlBox::height` of body text so larger `BodySize`
  metrics do not clip popup rows.
- **Advisory development validation (Schema 24):** added `ValidationSeverity`
  (`Advisory`, `Error`), `ValidationCode::severity`, `ValidationIssue::severity`,
  `ValidationReport::errors`/`advisories`/`has_errors`, amber overlay markers
  and `ADVISORY` log lines, plus `ValidationCode::MissingSemanticRole` and
  `ValidationCode::SmallHitArea`.
- **Structural guard and docs:** added `scripts/consistency-guard.sh` using
  `ast-grep` to enforce fail-closed allowlists (matching both unqualified and
  `crate::`-qualified paths) for raw `ControlPaddingY` height arithmetic,
  direct `ColorRole::FocusRing`, `ColorRole::OnButton` pairing and
  `BoxShadow::new` literals, and updated `docs/contracts.md` and
  `docs/verification.md`.

Independent review, 2026-12-09: fresh-context read-only review by Claude Code
over the uncommitted 0.3.155 change. Every confirmed finding was repaired in
the same version: constant `SmallHitArea` message to prevent resize log spam
plus visible-rect guard, `ValidationSeverity` ordered `Advisory < Error` with
`#[non_exhaustive]`, `EdgeDivider` docked line matched to `SplitPane`'s
`fill_rect` with tightened vertical and horizontal symmetry tests,
`ActivationState` parity (`set_hovered`, `cancel`, non-`Copy`, `#[must_use]`
on `keyboard`, active doctest), fail-closed `scripts/consistency-guard.sh` with
`crate::`-qualified patterns, accurate `Container::transient_panel` /
`ControlState` / `Painter::control_frame` / `docs/contracts.md` / `CHANGELOG.md`
wording, `MultiSelect` empty-state row height through `ControlBox`, and honest
dispositioning of deferred items below.

### Explicitly deferred (out of scope for this plan)

The following items from the original audit require separate architectural
decisions, external CI hardware or consumer-driven design and are intentionally
not folded into this plan:

- **Migrating remaining per-control state ladders to `ControlState`:**
  `Button` and `field_frame` use `ControlState`; migrating the remaining
  per-control ladders (`chip.rs`, `inline_controls.rs`, `notifications.rs`,
  `text_fields/inline.rs`, `select.rs`, `multi_select.rs`) is deferred until
  touched by component work.
- **Shared popup placement helper:** unifying the placement branches in
  `runtime/tree.rs`, `dialog.rs`, `quick_pick.rs` and `place_help` is deferred
  (each surface kind has distinct anchor/modal geometry rules).
- **Switch thumb `Surface` role (`choice_controls.rs`):** kept as the
  intentional "hole on outline" / inverted thumb visual on `Outline` and
  `OnSurface`, verified readable in both modes.
- **Baseline alignment in `Row`:** requires extending `Component::measure` and
  the runtime measurement cache to carry baselines across the layout engine;
  `TextLayout::first_line_box` and `TextLayout::first_baseline` now unblock
  baseline alignment inside custom components.
- **Keyboard-only focus visibility:** requires a global input-modality state in
  the focus contract; the two-band focus ring (0.3.152) already resolved the
  contrast motivation.
- **Unified `Row` / list-navigation widget and icon rasterization path:**
  `OptionList`, `ChoiceRow`, `PickRow` and `VirtualList` have distinct search,
  focus and grouping contracts, while `RowHeight` and `ControlBox` now align
  their heights; `Painter::icon` power-of-two caching vs exact-size inline
  icons is a separate sharpness/cache trade-off; and menu radio dots vs
  standalone `RadioGroup` rings are an intentional platform distinction.
- **Additional composition defaults & minor vocabulary tweaks:** readable-width
  `Sheet`, standard `Dialog` header/button chrome, per-control `.tooltip()`
  builders and remaining minor builder-name differences (`Choice::disabled()`,
  `Tabs::reorder_permission`, etc.) are deferred until concrete consumer
  demand warrants them.
- **`FloatingWindow` limit inversion on density change:** returning
  `InvertedBounds` when a caller's maximum falls below the chrome floor is the
  documented contract of `FloatingWindow::size_limits`.
- **CPU/GPU pixel parity in CI:** requires a hardware GPU runner; parity
  continues to be checked natively via `pert-ui-native-checks`.
- **Layout-heuristic validation advisories (`UnequalRowHeights`,
  `DoubledPadding`):** deferred because cards, wrapped groups and mixed-height
  tool strips legitimately nest borders/padding and vary row heights.

## Suggested order (completed / dispositioned)

1. Write tests for the plausible defects and fix those that fail. *(Done, 0.3.139–0.3.140.)*
2. Write the design rules from the decisions above in `docs/`. *(Done in `docs/contracts.md` and `docs/rendering-platform.md`.)*
3. Control box and interaction state, then migrate controls. *(Primitives `ControlBox`, `ControlState`, `Painter::control_frame`/`field_frame`, `ActivationState` public and used by `Button`/`field_frame`; remaining per-control state-ladder migrations deferred above.)*
4. Row and list navigation, then migrate collections and popups. *(Done for `RowHeight`, `ControlBox` row height rule and `MultiSelect`/`QuickPick` estimates/heights; full widget unification deferred above.)*
5. Panel and placement; hairline and indicators. *(Done for `Container::transient_panel`/`help_panel`, `BoxShadow::POPUP`/`DIALOG`, `Painter::fill_line`, shared divider grip; shared placement helper and unified icon rasterization deferred above.)*
6. Composition defaults and vocabulary. *(Settled decisions implemented in 0.3.140–0.3.155; `Row` baseline alignment and opt-in page/dialog helpers deferred above.)*
7. Guards, the gallery matrix page and development validation. *(Done: theme/consistency/narrow/wrapper/wheel guards, gallery Control matrix page, `scripts/consistency-guard.sh`, and `ValidationSeverity` advisory checks in 0.3.154–0.3.155.)*
