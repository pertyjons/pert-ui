# Tool windows: review findings and repair plan

Status: **closed (2026-12-08): all 12 slices implemented in 0.3.141–0.3.151 (`f868d3f`) and Linux native hand check recorded in [docs/verification.md](../docs/verification.md#native-evidence).** Windows and macOS native evidence stays tracked under NATIVE-03 in [TODO.md](../TODO.md). Draft 1
came from a read-only review of the gallery's Tool windows page and of
`ToolWindowLayout`. Draft 2 applies an independent static review by another
agent (`agy` 1.5.25, read-only, ran nothing); its corrections were
spot-checked against the code before they were adopted, and what it added
without execution is marked **read**. Draft 3 replaces the decision table
with the recommendations that reviewer and the author agreed on in two
rounds; the maintainer accepted all of them on 2026-12-07, so D1 to D24
are decided as written and no slice waits for a decision. Line references are to `main` at
`57b6e92` (0.3.140); paths without a prefix are under
`crates/pert-ui-runtime/src/tool_windows/`. Every type, method, role and
string named below that the code does not have is a **proposal**, not an
available API.

## Goal

A tool window layout built with only the defaults is usable without reading
the reference: every action is discoverable with the pointer, every state has a
visible boundary, and no sequence of public calls leaves the layout unable to
lay out. The gallery page teaches the component instead of only exercising it,
and the code that implements it is small enough to review a slice at a time.

## Evidence and its limits

- Read in full by the first review: `mod.rs`, `model.rs`, `panel.rs`,
  `stripe.rs`, `divider.rs`, `options.rs` and
  `apps/gallery/src/pages/layout/tool_windows.rs`.
- Rendered headlessly with the CPU renderer, dark built-in palette, scale 2:
  the gallery page through `--screenshot`, and the states the initial page
  does not show (all edges expanded, names on, overlay, options menu, floating
  frames, narrow layouts) through a throwaway driver outside the repository
  that used only the public facade. The driver and its images are not kept.
- **reproduced**: observed by running that driver. **read**: follows from the
  code, and for appearance from a still image; not exercised by input and not
  covered by a failing test yet.
- The second review verified the line references and the mechanisms by
  reading, including the runtime's flush order. It ran no build, test or
  render, so it confirms no reproduction and its own additions (T36 to T38)
  are **read**.
- Not done by anyone: the workspace gate, any test run, a native window,
  pointer hover and drag feel, the light palette, seeded palettes, Windows and
  macOS. No claim below rests on them.
- Every fixing slice starts by writing the failing test. A **read** finding
  whose test passes is deleted from this plan, not fixed.

## Findings

IDs are stable within this plan. "Kind" is **defect** (behavior contradicts
the documented contract or fails), **usability** (works as documented, hard to
use), **consistency**, **API**, **docs**, **gallery** or **structure**.

### Defects

- **T1, defect, reproduced. A controller change followed by a size change
  before the next flush fails every later flush.**
  `ToolWindowController::collapse("files")`, then `Runtime::set_viewport` to a
  different size, then `Runtime::flush`: the flush returns
  `LayoutError::InvalidChild`, and so does every flush after it. The same was
  reproduced when `expand` collapses a sibling of the same group and for
  `set_mode(.., Floating)` of a docked expanded tool window. It does not
  happen when a flush runs between the two calls, when the size is unchanged,
  or for an `expand` that hides nothing.
  Mechanism (read, both reviews): the controller's methods (`mod.rs:2358` to
  `mod.rs:2553`) call `model::check_writable`, which writes the unchanged
  revision and notifies nobody, and `Model::request` (`model.rs:571`), which
  queues a delivery. They do not call `model::touch`, as the stripe, the hide
  button and the options menu do (`stripe.rs:285`, `panel.rs:188`,
  `options.rs:46`). The layout is therefore not among the components pending
  an update, its child visibility is not refreshed, and when something else
  has made layout pending (`set_viewport`, `runtime/settings.rs:551`) the
  flush settles presentation before it dispatches notifications
  (`runtime.rs:6064` before `runtime.rs:6068`). `arrange` (`mod.rs:1273`)
  then places children from the new model while the runtime still lists the
  collapsed panel or the edge's divider as visible, and a visible child left
  unplaced is the container's failure (`runtime/tree.rs:2096`).
  Persistence (read): the failed layout does not commit, layout stays
  pending, and the flush returns before `dispatch_notifications`, so the
  delivery that would mark the revision never runs and the next flush repeats
  the failure. That order is the runtime's "after settling" contract, not a
  runtime defect.
  Scope not settled: the second review reads this as triggered by any layout
  pass that reaches the layout before the delivery, and by `set_overlay` and
  `move_to` as well. The driver reproduced it only with a viewport change; a
  relayout of a sibling that left the layout's own size unchanged did not
  fail. Slice 1's tests cover both. The controller documents calls "outside a
  flush" as supported (`mod.rs:2308`), so an application that applies its own
  settings after mounting and then receives the window's real size meets
  this.
- **T36, withdrawn.** The second review read a failed detach request as
  able to leave the same inconsistency. Slice 1 wrote the test (a refused
  detach that docks a tool window over its group's expanded sibling, with
  another layout pass before the flush); it passed before any repair, because
  every path to that request has already marked the presentation changed. By
  this plan's rule the finding is deleted, not fixed.
- **T37, defect, read. A redescription that changes permissions does not
  reach the divider or the panel.** `EdgeDivider::reconcile`
  (`divider.rs:151`) returns `None` while the edge is unchanged and
  `Panel::reconcile` (`panel.rs:281`) returns `None` while icon and title are
  unchanged. `ToolWindowLayout::reconcile` replaces the model's permissions
  (`mod.rs:1120`) without marking the revision, so, unlike the stripe
  (`stripe.rs:495`) and the options menu (`options.rs:303`), neither runs its
  update: describing a mounted layout again with `locked()`, `resizable(false)`
  or another permission binding would leave the divider enabled and would not
  cancel a held resize or frame move, against the permission contract
  (`docs/contracts.md`, permissions and cancellation on revocation). No test
  for it was found.
- **T38, defect, read. Stacking ignores overlays.** `stacks_children`
  (`mod.rs:1189`) is true only while a tool window is expanded in a mode other
  than docked, and the runtime consults `child_stacking_priority` only then
  (`runtime/tree.rs:1540`). With only overlays open, the overlay's priority
  (`mod.rs:1203`) is unused: dividers and stripes, which come later among the
  children (`mod.rs:2076`), would be ordered above an overlay, and that order
  would change when a floating frame opens.
- **T3, defect, reproduced. A narrow panel's header draws its icon under its
  controls.** At about 90 logical pixels of panel width the options button is
  drawn over the header icon and the hide button touches it. The icon's
  rectangle is fixed at the leading padding (`panel.rs:627`) whatever the
  trailing controls take, and `PANEL_MINIMUM` is 64 (`mod.rs:514`), narrower
  than a header with two controls. The comment at `panel.rs:601` states the
  opposite intent.

### Usability

- **T2, reproduced. The options menu hides its last rows with no sign that it
  scrolls.** With three edges holding panels the menu has eleven rows; a menu
  list shows eight (`select.rs:706`) and paints no scroll indicator, so Dock,
  Float and Open in window are not visible without wheel or keyboard, at any
  window height. The eight-row limit is documented (`select.rs:1676`,
  `menu.rs:671`), which is why this is usability and not a defect. The
  gallery's interaction check reaches Float with End and ArrowUp
  (`apps/gallery/src/interaction_check.rs:763`), not by pointer.
- **T4, read. Stripe buttons have no tooltip.** Stripes are icon-only by
  default and paint their buttons themselves (`stripe.rs:705`); nothing shows
  a tool window's title on hover or focus. The panel's hide button is a bare
  `Button::icon` (`panel.rs:141`) and has none either, while the options
  trigger gets one from `Menu::icon` (`menu.rs:905`).
- **T5, reproduced. An overlay panel has no visible boundary and cannot be
  resized.** Only a floating frame strokes a border (`panel.rs:657`); an
  overlay is a `Surface` fill over the center. Where the center is also
  `Surface`, as on the gallery page, only the header rule separates them.
  There is no divider for an overlay (`mod.rs:1392`), so its extent is fixed
  at the described or default value.
- **T6, reproduced. Two expanded groups on one edge have no separator and a
  fixed equal share.** `mod.rs:1357` splits the edge evenly; nothing is drawn
  between the first panel's content and the second panel's header, and the
  share cannot be changed.
- **T7, reproduced. Floating frames open exactly on top of each other.** The
  default frame is always centered (`mod.rs:531`), so a second floating tool
  window hides the first completely.
- **T8, read. A collapsed tool window cannot be moved from a menu.** The
  options menu lives in the panel header, so moving, floating or detaching a
  collapsed tool window needs it expanded first, or a drag. A stripe button
  has no context menu.
- **T9, read. The options menu's wording assumes the model.** "Move to start
  group", "Move to end group", "Move earlier" and "Move later"
  (`strings.rs:414`) name `StripeGroup` and list order rather than what the
  user sees; capitalization differs between "Move to Left" and "Open in
  window".
- **T10, read. Tab order does not follow the picture.** Center, panels,
  dividers, then stripes (`mod.rs:636`), while a left or top stripe is first
  visually. This is documented, so it is a design question, not a defect.

### Consistency

- **T11, reproduced. With names shown, the buttons of a vertical stripe have
  different widths.** Each button is as wide as its own caption
  (`stripe.rs:402`) and centered (`stripe.rs:673`), so the expanded fill and
  the hover fill differ from button to button in one stripe.
- **T12, reproduced. Vertical stripes set names in `Caption`, horizontal ones
  in `Body`** (`stripe.rs:389`, `stripe.rs:394`).
- **T13, reproduced. Where two stripes meet, their buttons read as one row.**
  The left stripe paints a rule along its inner side (`stripe.rs:713`), but
  the expanded and hover fills are painted after it over the button's whole
  cell (`stripe.rs:733`), without an inset, so an expanded button of the left
  stripe's end group and one of the bottom stripe's start group form one
  shape up to the layout's edge.
- **T14, reproduced. Header controls are 40 logical pixels wide.** The options
  and hide buttons keep a framed control's horizontal padding (16 + 2 × 12),
  so a 175-pixel panel ellipsizes "Properties" to "Pro…" beside visibly empty
  space.
- **T15, read. A floating tool window and a `FloatingWindow` look unrelated.**
  The frame has square corners, a one-pixel border, the options and a minus
  hide button in a `SurfaceHover` header and one resize grip (`panel.rs:657`,
  `panel.rs:210`); `FloatingWindow` has rounded corners, its own title paint
  roles and a close button (`windows.rs:1218`, `windows.rs:1225`,
  `windows.rs:614`). Neither has elevation; shadows are phase 3, candidate D,
  of [rendering-capabilities.md](rendering-capabilities.md), which has no
  committed specification on this branch.

### API

- **T16. Sixteen permission builders.** Eight capabilities on the layout and
  the same eight on each tool window, plus `locked` (`mod.rs:392`,
  `mod.rs:846`). `docs/contracts.md` names this adjective-builder form as the
  convention, with `ToolWindowLayout::reorderable` as its example, so changing
  it is a change of convention, not a cleanup (D10).
- **T17. `edge` means two things.** `ToolWindowLayout::edge(edge, mode)` sets
  what an edge holds; `ToolWindow::edge(edge)` places a tool window. A tool
  window on an undeclared edge is `LayoutError::UnavailableEdge`, so the
  common case writes one declaration per edge it already names.
- **T18. Names are spelled two ways.** `show_names`/`bind_show_names` on the
  layout, `set_names`/`names` on the controller.
- **T19. The controller cannot set geometry.** `on_change` reports
  `Geometry` and a workspace restore applies it, but the application has no
  call for a panel's extent or a floating frame, and none to read them.
- **T20. Three error sections are wrong.** `ToolWindowController::placement`
  and `is_overlay` say "As `expand`" (`mod.rs:2500`, `mod.rs:2517`) but write
  nothing and cannot return a write-phase error; `move_to` (`mod.rs:2417`)
  calls `check_writable` and omits the write-phase errors it can return.

### Documentation

- **T21. No guide chapter.** `crates/pert-ui/src/guide/layout.md` has chapters
  for splits, tabs, native windows and floating windows and mentions tool
  windows in three sentences. The only description is the type's rustdoc
  (`mod.rs:551`, about 190 lines), whose paragraphs mix topics and have
  broken line flow (`mod.rs:570`, `mod.rs:656`, `mod.rs:697`, `mod.rs:705`).
- **T22. The screenshot description does not match the page.**
  `docs/screenshots/README.md:23` names "a file tree"; the page has buttons.

### Gallery page

- **T23.** Panel and center content has no padding and does not line up with
  the header title. Panels are edge to edge by decision
  (`plans/layout-consistency.md`, objections from the second audit), so the
  page pads its own content.
- **T24.** The sample content is placeholder buttons and labels, not a
  recognizable tool (a tree, a list, a property form).
- **T25.** Two stages of 440 and 340 logical pixels are stacked; the first is
  cut by the fold of a 1280 × 800 window. All four instruction texts are
  longer than the card's 180-character limit (`apps/gallery/src/card.rs:256`)
  and so sit in four collapsed "How it works" sections, two of them above the
  first stage.
- **T26.** Outline uses `Icon::MoreVertical`, the options menu's own glyph
  (`tool_windows.rs:238`).
- **T27.** The nested stage is a fixed 640 × 280 and its center is one button
  filling the area.
- **T28.** Not shown: the top edge, `EdgeMode::Panels`, `ToolWindow::actions`,
  `ToolWindow::extent`, a single permission (only all or nothing), a bound
  title.
- **T29.** The change line prints `Debug` output ("moved to Left Start
  (User)").

### Structure

- **T30.** "Collapse the other expanded tool window of the group" is written
  three times (`model.rs:339`, `model.rs:457`, `model.rs:534`).
- **T31.** Eight builder bodies are identical (`mod.rs:846` to `mod.rs:930`),
  and `Window` and `Model` each carry eight `Permission` fields addressed by
  name; AGENTS.md asks for per-variant data keyed by its typed role.
- **T32.** `restore_workspace_state` is about 370 lines (`mod.rs:1591`) with
  repeated linear searches.
- **T33.** `mod.rs` is 2561 lines holding the public types, the layout, the
  workspace schema and the controller.
- **T34.** `ButtonDrag` identifies its layout by a raw pointer
  (`stripe.rs:44`). It is only compared, never dereferenced, so no `unsafe` is
  involved, but a `Weak` compared with `Weak::ptr_eq` cannot alias a later
  allocation.
- **T35.** `arrange` finds each child by formatting its key and scanning
  (`mod.rs:1275`). A stripe builds its button list twice in update
  (`stripe.rs:549`, `stripe.rs:552`) and its button list and text layouts in
  both measure and arrange (`stripe.rs:581`, `stripe.rs:603`). No measurement
  shows this matters; it is listed so that a slice touching the code can tidy
  it, not as a performance claim.

### Open questions, not findings

- **Q1, confirmed and fixed in 0.3.151.** Escape in a panel shown in its own
  native window was handled, left focus where it was and queued a focus move
  in the main window. The panel now leaves the key unhandled there.
- **Q2, not a defect.** The tooltip seen over a floating frame is the options
  button's help: Escape returns focus to the button, which shows help while
  it has keyboard focus, and the help follows the button when the tool window
  floats. A test holds this.

## Decisions (slice 0, taken 2026-12-07)

No code. The plan's author and the second reviewer each assessed every
question from the code and the contracts, the reviewer without being bound by
the author's first recommendations, and settled their differences in a second
round. The tables give the recommendation both hold; "Changed" says what the
exchange altered. The maintainer accepted every recommendation below on
2026-12-07; each is the decision its slice implements. A slice that finds a
decision unworkable stops and returns the question here instead of choosing
differently on its own.

### Menus

| # | Question | Decision | Changed by the exchange | Slice |
|---|---|---|---|---|
| D1 | How does a long menu show that it scrolls? | Draw the shared overlay scrollbar (`crates/pert-ui-runtime/src/scrollbar.rs`) in the shared choice list, with a draggable thumb and hover feedback as in every other scroller, and no reserved lane: the lane fits inside the row's trailing padding at every density. A drag invalidates layout, since an open submenu is positioned from the list's offset, and the bar covers the rows only, not a description footer. Serves `Select` too. | Was display-only. The shared thumb's hover color means "can be dragged" (`scrollbar.rs:9`), and a display-only thumb would activate the row under it. | 2 |
| D2 | Options menu: flat, or a submenu? | A "Move" submenu holding edges, group and order in three separated sections; the top level keeps Overlay, Dock, Float and Open in window. The submenu row is enabled from its children's permissions, so a revoked binding cannot leave an openable submenu of disabled rows. One new `StringRole`. | Title "Move", not "Move to"; the enabled binding. | 2, 6 |
| D3 | Wording, and the four group and order roles. | Sentence case. Edges: "Left edge", "Right edge", "Top edge", "Bottom edge"; the existing edge roles keep their names and the current edge stays listed, disabled, as today. Group: "Top of stripe"/"Bottom of stripe" on a vertical stripe, "Left end of stripe"/"Right end of stripe" on a horizontal one. Order: "Up"/"Down" or "Left"/"Right". New roles `ToolWindowGroupTop`, `…Bottom`, `…Left`, `…Right`, `ToolWindowReorderUp`, `…Down`, `…Left`, `…Right`; remove `ToolWindowMoveStartGroup`, `ToolWindowMoveEndGroup`, `ToolWindowMoveEarlier`, `ToolWindowMoveLater` (breaking). | The first wording put "left" in three rows of one menu on a horizontal stripe and repeated the submenu's verb. | 6 |
| D8 | Context menu on a stripe button? | Yes, with the same rows as the header's menu from one item builder; opened by a secondary press on a button or the context-menu key for the keyboard-current button, never on empty stripe space, and not at all when every capability is fixed-denied. | Mechanism, see D16. | 6 |
| D21 | Marks for Dock, Float and Open in window. | The exclusive mark (`MenuItem::selected_signal`); Overlay keeps the check mark. Today all four use the check mark (`options.rs:152`). | New question. | 2 |

### Stripes and panel headers

| # | Question | Decision | Changed by the exchange | Slice |
|---|---|---|---|---|
| D4 | Tooltips on stripe buttons: always? | Only while the button shows no name or shows it ellipsized, the rule `Label` already follows. The hide button always has one. | None. | 4 |
| D16 | How does one painted stripe show help beside one button and open a menu for one button? | The stripe stays one component and one Tab stop. A wrapped child per button cannot work: `Tooltip` shows on focus within itself (`popover.rs:549`), and the stripe holds focus itself. Instead, a *public* method on `ArrangeContext` lets the owner of a tooltip-help surface give the anchor rectangle inside its bounds; `SegmentedControl` adopts it, and a custom component can do the same, so no built-in gets a private path. The stripe owns its menu panel as a context-menu surface (as `selectable_text.rs:435` does) instead of wrapping itself in `ContextMenu`, which opens on any secondary press over its content. | New question. The author first proposed an internal hook; AGENTS.md forbids a privileged path. | 4, 6 |
| D14 | Smallest panel. | Keep `PANEL_MINIMUM`. The header drops parts in the order title, icon, application actions, options, and keeps hide. A dropped child is placed at its measured size with an empty clip. | None. | 3 |
| D17 | Square icon buttons: header only, or every icon button? | Every pure icon `Button` (an icon, no leading or trailing adornment) measures `ControlHeight` square, in `controls.rs`: `minimum_width` already states that intent and `measure` defeats it with framed padding. No production caller depends on the wider box; toolbar and gallery width tests change. | New question. | 3 |
| D18 | A header control that holds focus when it is clipped out. | It keeps focus until the user moves it, as in `ScrollArea`; traversal already skips a fully clipped control and lets focus leave one. No focus transfer from arrangement. | New question. | 3 |
| D9 | Tab order. | Leave as documented (content before chrome, as `Panel` orders its own children); slice 11 records the reason in `docs/contracts.md`. | None. | none |

### Overlays and the split inside an edge

| # | Question | Decision | Changed by the exchange | Slice |
|---|---|---|---|---|
| D5 | Overlay boundary. | One `PanelBorder` line on the center-facing side that is also the resize handle of D6: flush with the overlay, handle colors on hover, drag and focus. Elevation waits for a shadow primitive. | Was a border plus a separate divider, which would draw two lines with center content between them. | 5 |
| D6 | Resize an overlay, and the split between two groups? | Yes to both under the existing resize permission; no new permission. The split is a new optional workspace field; a document without it restores the equal split. | None. | 5 |
| D19 | Two expanded overlays on one edge; minimum sizes; child keys. | They share one extent and one handle, as docked panels do (today each overlay keeps its own, `mod.rs:1412`). One split per edge serves the docked pair or the overlay pair; both cannot exist at once, so one split child does, at the pair's stacking priority. Each split panel is at least `PANEL_MINIMUM` across, measured after the divider's thickness, and the split is equal when the edge is shorter than two minimums. An overlay may cover the whole center. New reserved child keys `overlay-divider-<edge>` and `split-<edge>` (a breaking validation rule). | New question. | 5 |
| D15 | How is a changed split reported? | `ToolWindowChange::group_split: Option<NormalizedValue>`, the start group's share, `None` for the equal default, on the `Geometry` change of both tool windows; `with_group_split` beside `with_geometry`, whose signature stays. | The type: `NormalizedValue`, as `SplitRule::Ratio`, not a bare number. | 5 |
| D20 | A split changed by a restore or the controller while fewer than two are expanded. | Reported on the tool windows expanded on that edge, docked or overlay; none expanded, no notification. Documented. | New question. | 5 |

### Floating frames

| # | Question | Decision | Changed by the exchange | Slice |
|---|---|---|---|---|
| D7 | Align with `FloatingWindow`? | Rounded corners with the border stroked in the foreground pass, default frames cascaded, the header in `PaintRole::FloatingTitle`/`FloatingTitleHover` with `OnSurfaceContainer` content, the grip's hover fill as `WindowFrame` paints it, and the minus hide button kept (it collapses; it does not close). Resize from every edge is not in this plan. | Header paint settled on the floating title roles; grip hover added. | 7 |

### API

| # | Question | Decision | Changed by the exchange | Slice |
|---|---|---|---|---|
| D10 | Sixteen permission builders, or a value type? | Keep the builders, the documented convention every restricting component follows; do T31 internally. | None. | 8 |
| D11 | Must an edge be declared? | An edge the layout did not set is `EdgeMode::Stripe` while a described tool window names it and `None` otherwise; an explicit `EdgeMode::None` still rejects. Breaking in behavior. Document that an implicitly available edge goes away when a redescription removes the last tool window described on it, and that an explicit `Stripe` keeps it. | The redescription case. | 8 |
| D12 | Names spelling. | `ToolWindowController::set_show_names` and `shows_names`. Breaking rename. | None. | 8 |
| D13 | Controller geometry. | `set_extent(key, Length)`, `reset_extent(key)`, `extent(key)`, `set_floating_frame(key, Rect)`, `reset_floating_frame(key)`, `floating_frame(key)`; the getters return `Option`, `None` for the described default. An extent of zero is accepted, as `ToolWindow::extent` and a restore accept it. A frame with a zero side is `GeometryError::Empty`: a restore rejects it and a native window cannot be opened with it. Reported as `Geometry` with `ChangeOrigin::Application`. | Reset methods, getters and the error variant. | 8 |
| D22 | A geometry call during a held resize or frame move. | The call cancels the gesture without restoring the gesture's starting size, and wins, as `FloatingWindow` documents and as the controller's mode changes already behave; a workspace restore stays `Busy`. | New question. | 5, 8 |
| D23 | `set_extent` and the sibling that shares the edge. | When the named tool window is expanded, the call also writes the expanded sibling of the same layer (docked, or overlay), as the divider does, and reports both; a collapsed, floating or own-window tool window changes and reports only itself. | New question. | 8 |
| D24 | Split on the controller. | `set_group_split(edge, NormalizedValue)`, `reset_group_split(edge)`, `group_split(edge)`, with `UnavailableEdge` as `move_to`, D22's cancellation and D20's reporting. | New question. | 8 |

Not a decision: the light palette's `SurfaceHover` and `SurfaceContainer` are
nearly the same color, so `FloatingTitleHover` will barely show there after
D7. That is a palette finding for every component using the pair, recorded as
THEME-01 in [TODO.md](../TODO.md), and not fixed by this plan.

## Slices

Each slice is one reviewable change with its own tests, documentation and
CHANGELOG line, and a workspace patch bump when it changes a packaged crate.
A slice that resolves a `TOOLWIN` entry of [TODO.md](../TODO.md) removes that
entry in the same change. Order is by risk to users, not by size.

### Slice 1: the model and the presented children never disagree (T1, T37) — done in 0.3.141

1. Failing tests in `crates/pert-ui/tests/surfaces/tool_window_consistency.rs`: for each
   of `collapse`, `expand` that collapses a sibling, `set_mode` to and from
   `Floating`, `set_overlay`, `move_to` and `reorder`, call it outside a
   flush, then (a) change the viewport size and (b) invalidate layout without
   changing the layout's size, flush twice and assert both flushes succeed and
   inspection shows the new state.
2. The same matrix for the other entries that change the model outside the
   stripe and menu paths: `Runtime::reveal`, `Runtime::restore_workspace`, a
   redescription through `Runtime::reconcile_children`, and the close of a
   detached native window. The second review reads these as safe because each
   refreshes visibility or invalidates the layout; the tests record it.
3. Repair T1 at the controller: each writing method calls `model::touch` when
   its mutation changed something, as the stripe and the menu do. The
   revision exists by then, since the controller attaches in the layout's
   update after the revision is created (`mod.rs:2184`, `mod.rs:2272`).
   Do **not** move the touch into `Model::request` or another shared helper:
   `request`, `set_mode` and `set_expanded` are also called from the update
   phase (`mod.rs:2200` to `mod.rs:2265`, `panel.rs:327`), from `reconcile`
   (`mod.rs:1135`), from infallible callbacks (`stripe.rs:487`,
   `mod.rs:1227`) and from a restore, where a signal write is refused or
   forbidden (AGENTS.md: never publish signals from reconciliation).
   Do **not** place a no-longer-shown child at an empty rectangle instead: it
   hides the inconsistency, arranges the child at zero size, leaves it
   reachable by focus until the delivery and raises the development
   validation's empty hit area.
4. T36: withdrawn, see the finding; its test stays as the recovery test of
   step 6.
5. T37: a failing test that redescribes a mounted layout with `resizable(false)`
   during a held resize and with `floatable(false)` during a frame move, and
   asserts the divider is disabled and the gesture cancelled with the size
   from before it. Then let `EdgeDivider::reconcile` and `Panel::reconcile`
   ask for the update that rereads permissions, without publishing a signal.
6. A test that a layout whose flush failed once succeeds when its state is
   valid again, so a future inconsistency cannot be permanent unnoticed.
7. Review `ToolWindowController`'s documentation against the result
   ("take effect at once … presented at the next flush").

Gate: public behavior, scheduling. Workspace gate, API listing gate (no
listing change expected), focused contract tests. High risk by AGENTS.md's
definition: independent review before merge. Resolves TOOLWIN-01.

### Slice 2: every options row is reachable by pointer (T2; D1, D2, D21) — done in 0.3.142

1. Test first: mount a three-edge layout at 800 × 600, open the options menu
   by pointer and assert that every top-level row has bounds; and, for the
   shared list, that a list longer than eight rows reports and paints its
   scroll position.
2. Implement D1 in the shared list (`select.rs`), with tests for `Select` and
   `Menu` including a thumb drag, and D2 and D21 in `options.rs`.
3. Update what the menu's shape breaks: the option-menu tests in
   `crates/pert-ui/tests/surfaces/tool_window_moves.rs` and
   `tool_window_modes.rs`, the three tool-window tests in
   `apps/gallery/src/tests/layout.rs` (the third uses End and ArrowUp), and
   `apps/gallery/src/interaction_check.rs:763`, which gets a pointer path so
   the check would have caught T2.

Gate: public API, since D2 adds a `StringRole`. Workspace gate, API listing
gate with the `api/` diff, CHANGELOG. Resolves TOOLWIN-02.

### Slice 3: narrow headers (T3, T14; D14, D17, D18) — done in 0.3.143

1. Test: for panel widths from `PANEL_MINIMUM` to 200 in steps, assert that
   the *clipped* rectangles of the header's parts (icon, title room, actions,
   options, hide) do not intersect, and that development validation is clean.
   Border boxes are not compared: a dropped part keeps one.
2. Arrange the header by D14 and D18, with a test that a focused control
   that is clipped out keeps focus and that Tab leaves it.
3. D17 in `controls.rs`, guarded so an icon button with a leading or trailing
   adornment keeps its width; update the toolbar width tests
   (`crates/pert-ui/tests/controls/toolbar.rs`) and the gallery's control
   tests, and the control-box paragraph of `docs/contracts.md`.
4. Update the header paragraph of the type's rustdoc.

Gate: cross-package behavior because of D17: the workspace gate and the
gallery tests. Resolves TOOLWIN-03.

### Slice 4: stripe buttons (T4, T11, T12, T13; D4, D16) — done in 0.3.144

The control with per-segment help is `InlineChoice` (the inline form of the
segmented control), which adopts the anchor. Help takes the side the tooltip
contract chooses from the pointer, so from the middle of a button in a
vertical stripe it goes north of the button.


1. Tooltips per D4 through D16's anchor. The internal help path for painted
   multi-part controls (`HelpTimer`, `help_panel`, `arrange_help` in
   `popover.rs`) stays; what changes is that the runtime, which today anchors
   help to the owner's whole bounds (`runtime/tree.rs:2166`), takes the
   anchor rectangle the owner gives during arrangement. The method is public
   and documented in `docs/contracts.md` "Tooltip help" and the surfaces
   guide, with a test of a custom owner, and `SegmentedControl` uses it for
   its segments. The hide button is wrapped as `named_tooltip` does in
   `windows.rs:1548`.
2. One width for all buttons of a vertical stripe (the widest), one text style
   for both orientations, an inset expanded and hover fill that leaves the
   stripe's rule visible.
3. Tests: equal button widths with names on; a tooltip appears on hover and on
   keyboard focus and not when the name is fully shown; item bounds stay
   inside the stripe; the existing stripe audits
   (`crates/pert-ui/tests/audit/audit_tool_stripe.rs`) still pass.

Gate: public API (the anchor method). Workspace gate, API listing gate,
CHANGELOG.

### Slice 5: boundaries, stacking and sizes inside an edge (T5, T6, T38; D5, D6, D15, D19, D20, D22) — done in 0.3.145

The overlay handle reuses the edge's resize name (`ToolWindowResize<Edge>`),
since it resizes the same edge's tool windows; only the split got new
`StringRole`s. T38 had no visible symptom to fail on, because an overlay
never shares pixels with a stripe or a docked divider; the stacking fix is
covered by the test of an overlay that covers the center with a floating
frame open. D22's controller half belongs to slice 8, which adds the calls.


1. T38 first, with a failing test of the paint and hit order of an overlay
   against a divider and a stripe, with and without a floating frame open.
2. Overlay: one line that is border and handle (D5), as its own child
   `overlay-divider-<edge>` at the overlay's stacking priority, since one
   edge can hold a docked panel and an overlay at once; two overlays share
   one extent (D19).
   Its permission is computed over the edge's overlays (`resize_permission`
   covers only docked panels, `model.rs:317`). Focus on that divider, and a
   resize in progress, must not hide the overlay: `hide_left_overlays`
   (`model.rs:481`) exempts only stripe focus today.
3. Group split: a rule and a divider `split-<edge>` between the two panels of
   an edge, docked or overlay, with the keyboard and cancellation behavior of
   the edge divider and D19's minimums. Reject the new reserved keys in
   `validate` and document them.
4. Persistence: a new optional workspace field for the split; a document
   without it restores the equal split. Round-trip and rejection tests
   (non-finite, out of range, unknown key). A restore is `Busy` during a
   resize of either new divider (`mod.rs:1812`). Update the Workspace
   paragraph and `docs/contracts.md`.
5. New `StringRole`s for the two dividers' names, as `strings.rs:423`.
6. Report the split as D15 and D20 say and document the delivery.

Gate: persistence and public API. Workspace gate, API listing gate, contract
tests.

### Slice 6: menu wording and stripe context menu (T8, T9; D3, D8) — done in 0.3.146

The group and order labels are bound to the tool window's edge, so the
header's menu is not built again when it moves.


New `StringRole`s and English texts with the `UiStrings` completeness tests;
removal of the four old roles per D3. The options menu must follow the tool
window's orientation: `Options` rebuilds only when edges, strings or title
change (`options.rs:318`), so its key gains the orientation or the labels are
bound. The context menu on a stripe button uses the existing `ContextMenu`
with the context-menu key, and both menus are built from one item builder so
they cannot drift. The stripe owns the menu surface as D16 says, with tests
that a secondary press on empty stripe space and on a fully locked layout
opens nothing.

Gate: public API (roles added and removed). Workspace gate, API listing gate,
CHANGELOG with the replacement for each removed role.

### Slice 7: floating frames (T7, T15; D7) — done in 0.3.147

A default frame takes the lowest cascade step free when it appears and keeps
it while it floats, so a frame does not jump when another goes away.


Cascade default frames by a fixed offset per already-floating tool window,
kept reachable by the existing clamp; corner radius, header paint with hover
tracking, and the grip's hover fill per D7. Elevation is not part of this
plan.

Gate: package-local; the workspace gate if a paint role or a public default
changes.

### Slice 8: API (T17 to T20; D10 to D13, D22 to D24) — done in 0.3.148

`reset_extent` shares and reports as `set_extent` does, so an edge's expanded
panels keep one extent. `group_split` returns `UnavailableEdge` as the two
writers do. A call that names the value a held gesture already reached still
ends the gesture and reports it, since the gesture never will. The slice also
fixed a split drag that did not settle when the arranged length rounded away
from the pointer.


D11 to D13 and D22 to D24 as decided. Each breaking change names
its one-line replacement in the CHANGELOG and migrates the gallery, the
examples, the tests and the rustdoc in the same change, without aliases, as
AGENTS.md's unpublished-compatibility rule allows. T20 is a documentation fix
and needs no decision.

Gate: public API. Workspace gate, API listing gate with the `api/` diff
reviewed, diagnostics snapshots if a compiler message changes. T20 resolves
TOOLWIN-04.

### Slice 9: structure, no behavior change (T30 to T35) — done in 0.3.149

The workspace capture stays with the layout component in `layout.rs`;
`workspace.rs` holds the restore. T35 was not touched: no slice needed it.


One refactor per commit, each with the existing tests green before and after
and no public change: the group-exclusivity helper; permissions keyed by a
capability enum with an exhaustive match; `restore_workspace_state` split
into parse, validate and apply; `mod.rs` split into `layout.rs`,
`workspace.rs` and `controller.rs` with the public types staying where the
facade re-exports them; `Weak` identity for `ButtonDrag`. T35 only where a
slice already touches the code.

Gate: package-local, plus the API listing gate to show the listing is
unchanged.

### Slice 10: gallery page (T22 to T29) — done

One layout whose permissions follow the page's switches replaces the open
and the locked stage; Locked denies them all. Under a permission bound to a
signal a panel keeps its options button.


After slices 2 to 7, so the page shows the repaired component.

- One primary stage that fits above the fold at 1280 × 800, with a workbench
  beside it as the other reworked pages have: switches for names, locked and
  each permission, and the source listing.
- Instruction texts within the card's short limit, so none is collapsed.
- Real sample content through the page's existing sample data: a small tree
  for Files, a result list for Search, a property form for Properties, a log
  list for Log; padded with the gallery's content container.
- A top edge with `ToolWindow::actions`, an `EdgeMode::Panels` edge opened
  only by a button, an `extent`, and a bound title.
- The change line written as a sentence from the change's fields.
- Icons that say what the tool is; none reused from the chrome.
- The nested stage sized by the page and with editor-like content.
- Update the three tool-window tests in `apps/gallery/src/tests/layout.rs`,
  `apps/gallery/src/interaction_check.rs` and `apps/gallery/README.md`
  (its screenshot example names `key:open-stage`).
- Regenerate `docs/screenshots/tool-windows.png` and its WebP copy, and
  correct the description (T22).

Gate: gallery tests, `--interaction-check` headless and native on Linux, the
`--screenshot` commands the README documents.

### Slice 11: documentation (T21; D9) — done in 0.3.150

The type's rustdoc was already contract text; it was reflowed and kept.


A "Tool windows" chapter in `guide/layout.md` with a complete doctest for the
common case (stripes on two edges, a controller command, a locked variant) and
short sections for overlay, floating, own window, permissions and workspace.
The type's rustdoc keeps the contract and loses the tutorial; fix its line
flow. Record D9's tab-order reason in `docs/contracts.md`.

Gate: rustdoc/public examples row.

### Slice 12: open questions (Q1, Q2) — done in 0.3.151

Reproduce each with a test. A confirmed defect gets a TODO.md entry and its
own fix; an unconfirmed one is deleted from this plan.

Gate: none beyond the tests written.

## Verification

- Every slice: `cargo fmt --all --check`, targeted Clippy and the package's
  tests. Slices 1, 2, 5, 6 and 8: the full workspace gate and the API listing
  gate. Slices 3, 4 and 7: the workspace gate when they leave their package or
  change a shared control, as each slice's gate line says.
- Native: after slices 4, 5 and 7, a hand check on Fedora GNOME/Wayland of
  hover tooltips, the new dividers and floating frames, recorded in
  `docs/verification.md`. Windows and macOS remain open under NATIVE-03.
- Independent review: slice 1 before merge (scheduling and failure behavior);
  the `api/` diffs of slices 2, 5, 6 and 8.
- Screenshots are evidence of appearance only; no slice claims interaction
  from one.

## Out of scope

- Resizing a floating frame from every edge, drag of a panel header to dock or
  float, badges or counters on stripe buttons, a configurable corner owner
  (bottom spanning the full width). Each is a feature with its own design;
  none is needed to repair what the review found.
- Shadows, and the primitives of `plans/layout-consistency.md` that are not
  built yet (row, interaction state, panel, hairline and indicators,
  composition defaults, behavior helpers). `ControlBox` exists and is used.
- Windows and macOS evidence.
