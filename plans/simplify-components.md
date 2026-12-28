# Simplify the components

Status: Active

Goal: go through every component in `crates/widgets` and `crates/extras`, and
replace special cases with one rule, a shared helper or a better type wherever
that makes the code simpler. Behavior stays, except where two components
answered the same case differently without a reason; the changelog names those.

Rules for each step:

- A shared helper needs at least two real users. A condition that states a real
  difference between components stays where it is.
- Prefer a type that cannot express the wrong state over a check for it.
- After each step: targeted tests, then a review by Codex and agy, which read
  `AGENTS.md` first and look for missed components. Fix what they find, commit,
  and go on. The full gates run once, after the last step.

## Steps

| Step | Components | State |
|---|---|---|
| 1. Shared layer and plain controls | Button, Link, Chip, ColorSwatch, Checkbox, Toggle, Badged, Label, Image, ProgressBar, Spinner, LevelMeter, Trace, SharedText | done |
| 2. Choices | RadioGroup, SegmentedControl, InlineChoice, InlineToggle, InlineReadout, Select, InlineSelect, SelectAnchor, OptionList, MultiSelect (Trigger, Panel, ChoiceRow), ColorPicker (ColorPart, ChannelFields) | done |
| 3. Numbers | NumericControl (Slider and its inline form), RangeSlider, Knob, Fader, Gauge, number inputs and their inline forms | done |
| 4. Text | TextInput, TextArea, SearchField, InlineText, DraftEditor, SelectableText, Field, Form | done |
| 5. Layout | Container, Row, Column, Wrap, Grid, SplitPane, RegionLayout, LoneRegion, Tabs, Toolbar, OverflowColumn, Collapsible, Accordion, ScrollArea, Group, Divider, View, ZoomView, Each, Dynamic, Show | done |
| 6. Collections | VirtualList, Tree, TreeRow, Table (TableRow, TableCell, CellContent, EditHost, EditEndReporter), PropertyGrid, CollectionFilter, FilterField | done |
| 7. Overlays | Menu, ContextMenu, MenuBranch, MenuBar, MenuTitle, Popover, Tooltip, Dialog, AlertDialog, DialogPanel, QuickPick (PickPanel, PickContent, PickRow), CommandPalette, Banner, ToastHost, ToastStack, OptionList, PartTooltip, DragTooltip | done |
| 8. Navigation and files | Breadcrumb, Crumb, HistoryNavigator, HistoryButtons, FileBrowser (EntryColumns, EntryRow, FolderRow, PathBar), FileDialog, Pass, Picker | done |
| 9. Windows | WindowLayer, WindowFrame, WindowTitle, ToolWindowLayout, Panel, HideButton, Stripe, EdgeDivider, Options, ContextOptions | done |
| 10. Extras and the facade | Document, Plot, and what is left of the extras; `Svg` | done |

Steps 1 and 2 are done together: choices and plain controls share the types for
permissions, bindings and presses.

## What each step found

**1 and 2.** Every pressable control kept its own `enabled`, `editable`,
`read_only`, `cancel_pending` and pressed part, and combined them in its own
way. They are now `Access` (one `Mode` instead of three flags), `Press` and
`Bound`, with `BooleanValue` for the three on/off controls. Reconciliation
compared and copied each field by hand; `adopt` and `adopt_source` do both, and
one trait replaces the optional comparisons written per type. The option list
ended its input in six places with small differences, now in one. The three
controls that take a fixed list, a signal's list or a parameter's share
`Options`, which also keeps the last valid list and access when a new list is
refused. Review by Codex and agy found one capture leak that was there before
(a multi-select row disabled under a press) and led to `Options`.

**3.** An inline row always edits in its own child editor, so every branch for a
row that edits in place was dead; whether a field is a row now follows from
having that editor. The sliders use `Access`, and what a parameter allows is
decided in one function for updates and one for events. The number inputs had a
parameter source per number type and share one. The slider's geometry was
written out per face and orientation, and the meter's bar, track and marker per
orientation; the meter's marker had drifted between them.
The reviews found that a control bound to something it could not read kept the
pointer of the edit it had ended: what an edit leaves behind is now released
before anything is read. Text mode and a held step button each had two fields
for one state, and arrows, pages, Home and End are read in one place.

**4.** Each editor kept its own set of fields for reporting to its host: the
modified state, a requested start, what a save completes and the queue of
deliveries. They are one `Reports`. The editor takes its permissions from
`Access` and handles Enter, Tab and Escape for a host's edit in one place, which
`Select` also uses. `SearchField` drew its own icon, placeholder and clear
button beside those the editor already had, and now uses them. The clipboard
menu existed in three versions around one internal type; `TextClipboardMenu`
serves them all. Selecting by repeated presses is shared by the editors and
`SelectableText`.

**5.** Everything that works along one direction had each rule written for width
and again for height. `Axis` states it once for the split, the rows and columns,
the dividers, the scroll bars and the canvas grid, and the three dividers share
their key handling and line. Rows, grids and toolbars each distributed space
over weights and limits in a loop of their own, now in `shares::distribute`. The
grid's equal and uneven columns were two layouts and are one. `Tabs` kept five
tables by key beside its order and keeps one entry per tab; `Collapsible` and
`Accordion` use the `Press` and `Access` of the plain controls. Reporting
changes one delivery at a time is `ChangeQueue`, and children presented by their
labels are checked and read in `labeled`.

**6.** Dragging a scroll bar's thumb was written once per scrolling component,
with its own hover and capture, and is `ThumbDrag`; scrolling near an edge
during a drag is `DragScroll`, with one state where the list kept one per kind of
drag. Who is outlined, and what the pointer rests on, are `active_outline` and
`hover`. The table held a gesture, the
width to restore and a flag for resizing beside each other; the gesture now
carries what its cancellation needs, and permissions end a gesture by what they
say rather than by what changed. Where a cell is drawn was computed in five
places and is `Shared::cell`. The list, table and tree filters each worked out
which row a change hid, now `Hidden`. The property grid fitted its labels twice,
once to measure and once to draw.

**7.** A menu row was described by five fields that could contradict each other,
and is an action, a submenu or a separator. The menu bar kept its own signal for
the open menu, beside the one each submenu level has, and both are `LevelState`;
its titles are pressed and enabled like any button. A context menu opened by a
gesture and by its controller in two ways, and has one. Toasts kept hover, focus
and press apart from the rest of the library, and wrote the layout of one and of
two buttons separately; they use `Press` and lay out a list of buttons. The quick
pick read its texts in two components and described itself again for each new
one, and now hands their sources to the parts that show them. Which component
presents a controller is `Owner`, for dialogs, toasts, pickers and drafts. The
keys that move within a few choices were listed in six components and are
`SetKey`. A closed banner answered "not shown" in five methods and now hides its
content.

**8.** The file dialog's session was four values that excluded each other: a
question, a folder being named, a request the host has, or none of them. It is
one `Step`. Its search for a remembered folder and its showing of a created one
each waited for the answer to the dialog's own request, now `Awaited`. The
browser built the rows of its two lists from eight shared parts, passed one by
one, and named its parts again for each string table; the parts are one value
and the texts follow the table. An application callback that is taken out while
it runs had been written in nine places, some of which put back one that had
been removed meanwhile, and is `HandlerSlot`. The breadcrumb described each
segment twice, and the history navigator's two buttons had each rule once per
direction.

**9.** The floating windows of a layer and the floating panels of a tool window
layout each had their own drag, key steps, reachable origin, frame painting and a
`bool` for which of the title and the grip was meant; they share `windows/frame`
with one `FramePart`. The tool window layout wrote each edge, and the stripe each
orientation, out separately; both now work along an `Axis`, and the panels of
every edge are placed by one function. Each permission had methods
of its own on the model, and all go through one by `Capability`. A change by the user, which had to
read the permission, check that writing is possible, change the model and announce
it, was written out in the menu, the stripe and the panel, and is `model::act`.
The menu's rows are described by what they check and what they change. The edge
divider kept a state per kind of divider, and has one. The arrangement a tool
window is described with is one value, which re-description and restoring a
workspace compare and apply as such. A window reports its placement through
`GeometryReport`, as a split pane and a scroll area do.

**10.** The document control kept a composition, a gesture and a selection as
several fields each, whose combinations were checked where they were used; they
are `Composition`, `Gesture` and `Selection`. The viewport answered where a row,
a paragraph or the scroll limit is in several places, and has one method for
each. A plot looked up a series, a run, a band's upper edge, a legend entry and
the series that are not hidden wherever it needed one. It drew each kind of mark
and its shadow separately, and placed its tick labels in two passes depending on
the gutters. Those are methods of the series and the plot now, and one of three
placements chosen in one place. The gauge kept its two readings as parallel
fields, and has two needles. The knob's arcs and pointer are drawn by one closure
each, and the muted role of a mark is shared with the fader. The extras build on
the public facade only, so they do not use `shared/`. `Svg` kept its pixels and
the reason it had none in two fields, and has one; what it shared with `Image`,
the size of content that keeps its aspect ratio, is `Constraints::fit`.
The reviews found that a drag that selects was extended in one way by the pointer
and in others by the wheel and the timer at an edge, now in one, and that the
document and the plot read their new binding before they let go of a drag. The
plot's two clipping functions share an `Edge`, and what looks for the samples in
a window shares one iterator.
