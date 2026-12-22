# Design system and default layout consistency

Status: Done (2026-12-22). Planning baseline `8e03fd1c`. See the
[results and reproduction steps](../design-system/README.md), the
[independent review](../design-system/README.md#d8-independent-visual-review)
and the [Linux font integration checks](../design-system/README.md#d8-font-integration).
Native system-font coverage on Windows and macOS remains tracked separately
under NATIVE-06.

## Goal

An application author should be able to compose a polished desktop interface
from public defaults. Related controls should read as a group, unrelated
sections should be easy to distinguish, and labels, values and actions should
line up without hand-tuned offsets. A dense editor and a spacious settings
dialog should still look like parts of the same application.

**Consistency is a release criterion for this work.** The same visual
relationship must follow the same rule across component families. Compare
equivalent compositions side by side, including those built from different
containers. A difference needs a reason tied to the content or interaction,
a documented rule and a regression test. A local adjustment that makes one
reference look better while leaving its peers inconsistent fails review.

Start on Linux with fixed reference fonts. Font discovery, fallback and
typography implementation stay in the [font plan](fonts-and-typography.md).
Track integration separately in D8. No change to public defaults is assumed.

## D1. Recover the rules and establish coverage

Read the previous audit with `git show 321c58c:plans/layout-consistency.md`,
the [gallery review](gallery-presentation.md), the
[deferred layout decisions](../follow-ups.md#layout-and-rendering) and the
[control geometry contract](../../docs/contracts/composition.md#control-geometry).
Use the current [theme table](../../crates/pert-ui-runtime/src/runtime/theme.rs)
as the source of values. Record the revision actually audited.

Map each family below to its implementation, documented defaults, existing
tests and missing evidence. Include optional controls, public custom-widget
primitives and the layout wrappers used by examples. Start with the
[presentation tests](../../crates/pert-ui/tests/presentation/consistency.rs),
[layout tests](../../crates/pert-ui/tests/foundation/composite_layout.rs) and
[structural guard](../../scripts/consistency-guard.sh). The original guard checked selected patterns in scene, runtime
and widgets. D7 extends this to extras.

Run the existing baseline before making changes.

```sh
ast-grep --version
scripts/gate.sh consistency
cargo test --locked -p pert-ui --test presentation
cargo test --locked -p pert-ui --test foundation composite_layout
```

## D2. Audit the current implementation without fixing it

Build the inventory from the public components and layout containers at the
audited revision, including feature-gated families. The tables and reported
examples are starting points. Account for components absent from the gallery.
For each family record which variants share geometry and which take a
different layout or paint path. Cover each distinct path or record the
missing evidence. Reconcile the inventory with changes made during the audit.

| Area | Inspect |
| --- | --- |
| A1 Dimensions | Literals, local constants, density tables and repeated metric arithmetic in measurement, layout, paint and hit testing |
| A2 Controls | Framed, inline, chip, tab and icon-only variants, minimums, text and icon insets |
| A3 Layout | Row, Column, Grid, Wrap, gallery Sheet and Container defaults, wrapping, growth and minimum propagation |
| A4 Edges | Window content, groups, panels, scroll views, dialogs and nested padding |
| A5 Alignment | Text baselines, optical centering, shared columns, dividers and trailing actions |
| A6 Hierarchy | Titles, labels, supporting text, validation messages and separation between sections |
| A7 Collections | List, tree, table and menu row heights, indentation, selection and headers |
| A8 Composites | Forms, PropertyGrid, FileBrowser, tool windows, tabs and popups |
| A9 Interaction | Resting, hovered, focused, pressed, selected, disabled, read-only and error states, including hit areas |
| A10 Constraints | Long content, empty states, narrow windows, zoom, clipping, scrolling and resizing back |
| A11 Extras | Knob, Fader, RangeSlider, Plot and Document alongside ordinary controls |
| A12 Applications | Manual corrections in the gallery and examples, including wrappers that supply missing defaults |

Use `ast-grep` for structural Rust searches. Inspect each candidate in context.
Classify shared spacing, component-specific geometry, application sizing,
mathematical factors and physical-pixel rendering separately. Compare the
measured box with painted content and the actual pointer target. A literal
alone establishes no defect. Keep documented differences such as inline
padding and square icon buttons unless a reviewed design decision changes them.

For each finding record an ID, family, source location, expected rule, observed
result, reproduction, impact, evidence and disposition. Distinguish contract
violations, design questions, intentional differences and missing coverage.
Obtain a fresh review of disputed or high-impact findings. Finish this pass
with a coverage table and prioritized findings before editing production code.

## D3. Render ordinary applications with defaults

Build small deterministic headless scenes through the public facade and
optional extras. Start with the detail checks below, then a settings dialog,
a toolbar and a master/detail view. Compare the same content at the window
root, inside a group and inside a scroll view. Show the effect of the
gallery's explicit content margin separately. Record every workaround the
author would need.

| Reference | Visual question |
| --- | --- |
| Settings dialog | Do field columns, help text, groups and the action row read clearly? |
| Toolbar | Do icons, labels, buttons, fields and selectors share a visual center? |
| Master/detail view | Which pane owns each outer edge and the space beside the divider? |
| File browser | Do filters, headers and rows align as the split moves? |
| Property panel | Are dense labels and inline values readable and easy to target? |
| Dashboard | Can the reader distinguish groups without excessive nesting or whitespace? |
| Text editor | Do menus, tabs, document and status strip meet cleanly? |
| Compact control panel | Do numeric controls and extras share alignment and readable value spacing? |

Allow meaningful application constraints such as a preferred document width.
Keep corrective gaps, spacer elements and compensating offsets out of the
default scenes. Capture proposed corrections separately for comparison.

- For visual review, render each reference in light and dark at Standard,
  100% scale, 1280 × 800 and 640 × 480 logical units. Add a wide view for
  expanding layouts. Include empty, populated and error cases where relevant.
- For geometry tests, cover Compact, Standard and Comfortable at display
  scales 0.75, 1, 1.25, 1.5 and 2. Vary UI zoom independently. Exercise long
  labels, focus, selection and disabled states on representative controls.
  Add focused combinations for failures instead of multiplying every axis.
- Use fixed Noto, deterministic data, time and interaction state. Record
  viewport, scale, zoom, theme, density, font source, renderer and revision.
  Check repeatability before using CPU captures for regression comparisons.

### Visual review across all families

Review each family in isolation, beside peers and inside a realistic parent.
First look at the unmarked rendering without the issue list. Record anything
that looks crowded, disconnected, uneven or hard to read or operate. Then
trace the cause with geometry and state overlays. Follow a keyboard and
pointer interaction through opening, focusing, editing, dismissing and
resizing where applicable. Watch for transient shifts and clipping that a
resting screenshot misses.

Inspect every boundary in the reference scenes, including the first and
last child, adjoining surfaces, nested containers, overlays and scroll
edges. Compare icon and text alignment, separators, corner joins, focus
clearance, whitespace and perceived emphasis across families. Apply the
spacing, state and alignment questions below wherever they arise. When a
problem appears, check other users of the same primitive and independent
implementations of the same pattern. Add newly discovered cases to the
inventory and regression suite.

### Initial reproductions

Treat the reported crowded edges and frame over text as reproduction targets.
Capture the smallest example through the public API, then show the same
detail in context. Keep an unmarked image at actual size beside an enlarged
crop with bounds, padding, baselines and painted edges marked. Record both
the allocated gap and the visible distance to the first line or control.

**Automatic margins and padding.** Put the same label, form, list and editor
below a `Toolbar`, below an ordinary `Row` in a `Column`, and inside a selected
tab. Also try a wrapped toolbar and a row directly above tabs. Compare
defaults with a parent gap, an inset on the content side and a flush join.
Use existing theme roles for the trials. Inspect top, side and bottom edges.

- Trace the source of each gap. A `Column` already defaults to `ItemGap`
  between siblings. Check the actual parent before adding space to a row.
- Preserve the visual connection between the selected tab and its page.
  Compare padding inside the page with a gap outside the strip. Check where
  the inset goes when the first row scrolls away.
- Aim for one owner per intended separation. A form should have breathing
  room without a spacer. A full-width table header or editor surface may
  meet a divider directly while its text remains inset. Check nested groups,
  explicit zero spacing, hidden siblings and the last child for doubled
  or trailing space.

**Frame over active text.** Use a plain `Label` as a reference. Try a label
inside a focusable parent, `SelectableText`, `Link`, `InlineText` and tab
titles. Compare pointer press, release, keyboard focus, text selection,
editing and blur. Identify which element draws the rectangle and whether it
is a focus stroke, selection fill, edit border or parent decoration.

- Test tight and generous bounds, wrapped lines, ellipses, accents and
  descenders such as “Ångström gjy”. Check the first and last glyphs and
  the edges of a clipped viewport at fractional scales.
- A frame must leave visible clearance around the text. Selection must
  preserve legibility. Keyboard focus must remain obvious. Check for clipped
  rings, double outlines, obscured carets and movement of neighboring items
  when focus changes. Compare reserving room at rest with drawing outside
  the text box where clipping and adjacent controls permit it.

**Vertical alignment.** Compare a single line in a tall row with a button,
input, icon, checkbox and numeric readout. Try centering the line box in
the available content area. Check the optical result alongside baseline
alignment for mixed sizes and label/value pairs. Include an empty field's
placeholder and its edited value. Changing the string should not move the
baseline as accents or descenders appear.

For wrapped descriptions, multiline editors and document content, start
with top or first-baseline alignment. Check transitions from one to two
lines and resizing into extra height. Record which alignment best preserves
the reading order and the relationship to adjacent controls.

## D4. Decide the visual rules

Review the original captures together at actual size and as an overview.
Compare alternatives for weak hierarchy, crowded edges and excessive padding.
Start with the current values. Change one relationship at a time.

Write down who owns space at each boundary, including when edge-to-edge
content is intentional. Decide how item gaps, section gaps, group padding and
content margins combine. Specify alignment, content growth, overflow and
state changes for each family. Check whether ordinary authors need an easier
way to obtain page margins without changing full-bleed editors and lists.

For each detail above, record the default, the component or container
responsible, the theme role or alignment rule, intentional exceptions and
the public way to override it. Include a minimal application example that
needs no corrective styling. Carry each decision into D7 with a focused
geometry or rendering test and a reviewed image.

Record accepted examples, rejected alternatives and reasons. Agree on the
target appearance before changing defaults or approving reference images.
Prioritize inaccessible content and incorrect hit areas, then recurring
composition problems, then isolated polish.

## D5–D6. Repair shared causes and migrate families

- [x] **D5.** Add a failing behavioral test for each confirmed defect.
  Fix the smallest shared owner first. Prefer existing metrics, `ControlBox`,
  `RowHeight` and public drawing primitives. Introduce a new role only for a
  demonstrated independent design choice. Check custom controls too.
- [x] **D6.** Migrate one family at a time. Compare before and after in the
  affected references, gallery and examples. Remove redundant compensation
  only after confirming equivalent intent. Check saved layouts, focus and
  hit testing when geometry changes. Document intentional behavior changes
  and public migration steps with the corresponding code.

Follow the [repository gates](../../AGENTS.md#verification-and-review) for each
slice. Keep unrelated fixes and font work separate.

## D7. Make regressions visible

- [x] Turn the decisions into cross-family tests. Swap equivalent controls
  in the same layout and compare shared edges, insets, baselines and focus
  clearance. Verify that changing a shared theme role preserves the agreed
  relationships in every density, including optional components.
- [x] Perturb one metric at a time and assert which bounds, text origins
  and gaps should change and which should stay put. Also try a combined
  theme with distinct values for roles that normally coincide, for example
  item gap 11, section gap 19, group padding 17 and content margin 23.
  Compare live theme changes with a fresh mount and restore the defaults.
- [x] Assert relationships from the approved rules, including aligned
  columns, intended edge insets, containment, pointer targets and stable
  geometry across paint-only state changes. Account for documented snapping.
- [x] Extend the structural guard to relevant extras code. Add narrowly
  tested rules for recurring violations, with examples that must pass and
  fail. Document justified exceptions. Avoid blanket bans on literals.
- [x] Select a small stable set of approved CPU images for automated
  comparison. Produce before, after and difference images with geometry and
  reproduction details. Establish tolerances from repeated runs. Require
  explicit visual review for baseline updates. Keep the larger overview
  available for manual review.
- [x] Document the design rules, reference workflow and new-component
  checklist in the appropriate contracts, guide and repository instructions.
  Wire proven checks into the shared gate and CI. Demonstrate detection of
  a deliberately misplaced inset and a wrong metric role, then revert both.

## D8. Independent review and completion

Have a fresh reviewer inspect defaults and representative applications without
authoring fixes. Recheck repaired risks. Record remaining issues, decisions,
missing evidence and the commands to reproduce the review.

After the font branch merges, rerun the fixed-font references and separately
exercise available system fonts for baseline alignment, wrapping, clipping
and row growth. Keep platform-specific evidence separate from headless results.

Close when the inventory covers all families and distinct visual paths,
every audit area has a disposition, the approved compositions work
without unexplained corrections, confirmed in-scope defects have regression
coverage, and the independent review and font integration results are recorded.
Move lasting rules into the contracts and archive this plan.
