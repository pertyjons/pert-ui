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
| 3. Numbers | NumericControl (Slider and its inline form), RangeSlider, Knob, Fader, Gauge, number inputs and their inline forms | open |
| 4. Text | TextInput, TextArea, SearchField, InlineText, DraftEditor, SelectableText, Field, Form | open |
| 5. Layout | Container, Row, Column, Wrap, Grid, SplitPane, RegionLayout, LoneRegion, Tabs, Toolbar, OverflowColumn, Collapsible, Accordion, ScrollArea, Group, Divider, View, ZoomView, Each, Dynamic, Show | open |
| 6. Collections | VirtualList, Tree, TreeRow, Table (TableRow, TableCell, CellContent, EditHost, EditEndReporter), PropertyGrid, CollectionFilter, FilterField | open |
| 7. Overlays | Menu, ContextMenu, MenuBranch, MenuBar, MenuTitle, Popover, Tooltip, Dialog, AlertDialog, DialogPanel, QuickPick (PickPanel, PickContent, PickRow), CommandPalette, Banner, ToastHost, ToastStack | open |
| 8. Navigation and files | Breadcrumb, Crumb, HistoryNavigator, HistoryButtons, FileBrowser (EntryColumns, EntryRow, FolderRow, PathBar), FileDialog, Pass, Picker | open |
| 9. Windows | WindowLayer, WindowFrame, WindowTitle, ToolWindowLayout, Panel, HideButton, Stripe, EdgeDivider, Options, ContextOptions | open |
| 10. Extras | Document, Plot, and what is left of the extras | open |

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
