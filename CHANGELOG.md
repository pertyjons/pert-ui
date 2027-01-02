# Changelog

Entries are condensed per milestone and name what a user of the library
needs: additions, behavior changes, breaking changes with their replacement,
and notable fixes. The detailed per-version entries up to 0.3.101 are in Git
history (this file at commit f5fde76). 0.3.220 is the first version
on crates.io.

## 0.4.10 (2027-01-02): The MCP adapter as a package

- New package on crates.io, `pert-ui-mcp`: an AI client can look at a running
  application and operate it. Add it beside `pert-ui` at the same version. See its
  [README](crates/mcp/README.md).
- `VectorGeometry::content_key` now hashes `VectorStyle` (`FillRule` or `StrokeStyle`)
  alongside the path elements, reducing cache-bucket collisions when one path is both
  filled and stroked.
- Expanded `PaintPart` attribution across built-in controls (`Checkbox`, `RadioGroup`,
  `ScrollbarGeometry`, `SplitPane` and tool-window dividers, `Tabs`, `MenuBar`,
  `Toolbar`, `QuickPick`, `ToastHost`, `FloatingWindow`, `ToolWindow`, `LevelMeter`,
  `ColorPicker`, `ColorSwatch`, `Chip`, `InlineToggle`, and refused/error field
  outlines) and `pert-ui-extras` (`Fader`, `RangeSlider`, `Knob`, `Gauge`, `Plot`,
  `PlotAnnotation` and `Document`).

## 0.4.9 (2027-01-01): Go to a typed path

- `FileDialog`, and `FileBrowser` with `actions`, let the user type a path, with a
  button beside the path or Ctrl+L (Cmd+L on macOS). Folders that continue the text
  are suggested. A file is made active in its folder. A path that cannot be opened
  gives a message, and the browser stays where it is.
- `FileBrowserController::set_home` and `FileDialogController::set_home` say which
  folder `~` is. A path that is not valid gives `FileBrowserError::InvalidHome`.
- A host may be asked for a folder the user has typed, also outside the roots.
- New texts: `StringRole::FileBrowserTypePath`, `FileBrowserPathMissing` and
  `FileBrowserPathLeftOut`.

## 0.4.8 (2027-01-01): Find a row by typing

- `VirtualList::find_by_typing` and `Tree::find_by_typing` let the user type the
  start of a row's text to move to it. Off by default.
- `FileBrowser` and `FileDialog` use it for their entries and folders. Space
  selects as before, except within a second of a typed character.

## 0.4.7 (2027-01-01): Hidden files in the file dialog

- **Changed:** `FileDialog` leaves out the hidden files and folders that
  `list_directory` reports. The user shows them with a switch beside the path or
  Ctrl+H (Cmd+Shift+. on macOS). To start with them shown, use
  `FileDialogRequest::show_hidden(true)`.
- `DirectoryEntry::with_hidden` and `is_hidden`. `list_directory` marks names that
  start with a dot on Unix, entries with the hidden attribute on Windows, and on macOS
  also those with the hidden flag. A host that makes its own entries marks them itself.
- `FileBrowserController::show_hidden` and `set_show_hidden`. A browser shows hidden
  entries unless told otherwise, as before; `FileBrowser::actions` adds the same switch
  and key. New texts: `StringRole::FileBrowserShowHidden` and `FileBrowserOnlyHidden`.
- `FileDialogMemory` remembers the choice (`last_show_hidden`). Its documents have
  schema version 3; versions 1 and 2 are still read.

## 0.4.6 (2027-01-01): Refresh a file dialog

- `FileBrowser::actions` offers a button beside the path, and F5 (Cmd+R on macOS),
  that lists the current folder again. `FileDialog` always has both; the key works
  anywhere in the dialog. The button's name is `StringRole::FileBrowserRefresh`.

## 0.4.5 (2027-01-01): Overlays that stay until focus leaves them

- A tool window that becomes an overlay while focus is elsewhere stays open, also when
  focus has been in it before. It hid at once. This holds for
  `ToolWindowController::set_overlay` and `set_mode`, a restored workspace and a new
  description.
- When a pointer event fails after an operation has replaced the whole `Runtime`, the
  component that held the pointer is no longer mistaken for one in the new runtime.
- Gallery: the color roles on the Themes page show their names whole in a small window,
  and a source listing keeps the `;` of a constant whose value has braces.

## 0.4.4 (2027-01-01): Scenes that say where their drawing comes from

- `Runtime::paint_attributed` returns the scene of `Runtime::paint` and a
  `PaintOrigins`, for a host that does more with it than draw it flat. It has the
  component, the part and the pass behind each drawing command (`OriginRun`), the
  whole rectangle of each fill that a clip cut, and the visible components with
  their bounds, presentation parent, role and surface kind (`PresentedComponent`).
  `DisplayList` is unchanged, and ordinary painting records none of it.
- `PaintPart` and `Painter::with_part`: a component says that what it draws is a
  `Frame`, `Track`, `Fill` or `Handle`. `Slider`, `InlineSlider`, `Toggle`,
  `ProgressBar`, `Button`, the text and number fields, `Select`, `MultiSelect`,
  `SegmentedControl`, `Container` and `Group` do.

## 0.4.3 (2027-01-01): Simpler code inside

- No public item changed. Every package, the gallery and the examples were simplified
  function by function, and behave as before except for the following.
- A number input calls its normalizer once when a draft is committed, not twice.
- A plot without a legend, cursor or labels no longer repaints when only the text
  color changes, nor does the header of an unsorted `Table` when only the icon size
  changes.
- The rustdoc of `FileBrowserController::new` and `FileDialogController::new` names
  the `InvalidRoot` error they return.

## 0.4.2 (2026-12-31): Tool windows that fill their layout

- `ToolWindow::maximizable(true)` adds a button to a tool window's header that lets it
  fill the whole `ToolWindowLayout`, and then returns it to its place and size with
  its state. Off by default. The rest of the layout is hidden meanwhile and does no
  work. `ToolWindowController::set_maximized` and `is_maximized` do the same from a
  command. A workspace does not store it.
- `ToolWindowChange::maximized`, `ToolWindowChange::with_maximized` and
  `ToolWindowChangeKind::Maximization` report it, and inspection has the property
  `maximized`.
- `Icon::Maximize`, `Icon::Restore`, `StringRole::ToolWindowMaximize` and
  `StringRole::ToolWindowRestore`, with their `UiMessage`s.
- The content of a tool window cannot have the key `maximize`: the header uses it, as
  it uses `actions`, `options` and `hide`.

## 0.4.1 (2026-12-30): Focus that stays, and text that does not fit

- A control bound to a `remote_parameter` keeps the focus while the authority has yet
  to answer, so the next key works. Until then it is read-only and no longer
  disabled: `Semantics::read_only` is true, and `disabled` is false. It lost the
  focus after every change before. An authority that is unknown or disconnected
  still disables it. Number inputs were read-only in all these cases already, and
  still are.
- A `Label` has the property `text_overflows` in inspection: its text is larger than
  its box, so a part of it is cut off or outside.
- `pert-ui-mcp`: `ui_check` also reports what does not fit: a control that is cut off
  where nothing scrolls (`cut_off`), a label's text that is larger than its box
  (`text_overflows`) and, with `advisories`, texts that end in an ellipsis
  (`shortened_text`). It does so in a release build too, where `status` can now be
  `issues` or `gone` and not only `unavailable`.

## 0.4.0 (2026-12-30): Shortened captions, meant decimals and tools for AI clients

The first release since 0.3.220. The sections 0.3.221 to 0.3.232 below were not
published on their own and describe everything that is new in it. To upgrade,
write `pert-ui = "0.4"` and check the breaking changes of the published packages:

- **Breaking:** `decimal_places` is `decimals` on `Slider`, `InlineSlider`,
  `DragControl`, `Knob`, `Fader`, `DecimalInput` and `InlineDecimal`: replace
  `.decimal_places(1)` with `.decimals(1)`.
- **Breaking:** `Viewport::with_scale` and `Viewport::with_physical` return a
  `Result`: write `viewport.with_scale(scale)?`.
- **Breaking:** a drag on a `Knob`, `Fader` or `DragControl` that never changed the
  value ends as `Cancelled`, not as a commit. Drags, keys and wheel steps leave out
  digits they cannot tell apart, so the same gesture can give a slightly other value.
- **Breaking:** `testing::TestError::NotRevealed` holds a `testing::RefusedReveal`
  with inspection IDs: compare with `ui.inspection_id(&id)?`. Import `RevealRefusal`
  from the crate root, not from `testing`.
- **Breaking (inspection schema 28):** `WindowInspection::title` is an `Option`, and an
  `f32` is reported as the decimal it is shown as (`0.8`); convert with `as f32` to
  compare.

## 0.3.232 (2026-12-29): Numbers and driver errors for an application's own tools

- `InspectValue::decimal` and `From<f32> for InspectValue` give the number that the
  built-in controls report for an `f32`, 0.8 and not 0.800000011920929, for the
  inspection of an application's own components.
- `testing::TestError` is `Send + Sync`, so `ApplicationError::new` takes it, and
  the message of `TestError::NotRevealed` says in words what stopped the reveal.
- **Breaking:** `TestError::NotRevealed` holds a `testing::RefusedReveal`, with the same
  variants as `RevealRefusal` but inspection IDs in place of `WidgetId`s; compare with
  `ui.inspection_id(&id)?`. `RevealRefusal` is no longer in `testing`; import it from
  the crate root.

## 0.3.231 (2026-12-29): No more decimals than were meant

- `ParameterSpec::with_decimals(2)` sets the decimals of what people enter. Every control
  bound to the parameter saves drags, steps and typed numbers with them and shows as
  many. Values the application writes, the bounds and the default are never rounded.
  `ParameterSpec::decimals`, `round`, `value_at` and `offset` give custom controls the
  same rule, and `ParameterError::InvalidDecimals` refuses more than
  `ParameterSpec::MAX_DECIMALS`.
- Without it, a drag, key or wheel step on a slider, knob, fader or color picker, and
  on a continuous `RangeSlider`, leaves out the digits it cannot tell apart, as do steps
  and drags in `DecimalInput` and `InlineDecimal` bound to a parameter: an arrow key
  on `-100..100` gives 2, not 1.9999981. **Programs get slightly other values from
  the same gestures than before.**
- **Breaking:** the setting that was called `decimal_places` on `Slider`, `InlineSlider`,
  `DragControl`, `Knob`, `Fader`, `DecimalInput` and `InlineDecimal` is `decimals`; replace
  `.decimal_places(1)` with `.decimals(1)`.
- **Breaking:** a drag on a `Knob`, `Fader` or `DragControl` that never changed the value
  is cancelled, not committed, for continuous parameters as for stepped ones. The host sees
  `Cancelled`.
- A slider's indicator and its `normalized` property stand at the value, not at the pointer.
- With the `serde` feature a continuous specification has the field `decimals`. JSON that an
  earlier version wrote still reads; bytes in a format without field names do not.

## 0.3.230 (2026-12-29): Clearer answers from the MCP tools

- The `Tooltip` widget has its text as its name in inspection while the help shows,
  so `ui_wait` with the role `Tooltip` tells what it says.
- `target_changed` of `ui_input` is true also when only the items of a component
  changed, such as a tool window that a stripe collapses.
- **Breaking** in `pert-ui-mcp`: `set_value` on a component that is hidden, such as one in
  a tab that is not open, answers `hidden` (`InputRefusal::Hidden`), not
  `not_in_view`; `reveal` it first.

## 0.3.229 (2026-12-29): What a first application asked of its tools

- `Runtime::find_inspected` finds the component that inspection reports with a
  number, the reverse of `Runtime::inspection_id`.
- `HostIntegration::text_input_if_focused` sends text to one component only while it
  has the focus.
- The text of the help that a truncated `Label`, an inline choice or toggle, a
  tool-window stripe, `PartTooltip` and `DragTooltip` show has the role
  `SemanticRole::Tooltip` in inspection, with the text as its name.
- `name_contains` of the MCP tools also finds a component by the name of an item it
  draws, such as a tab or a tool-window button, and reports `matching_items`.
- **Breaking** in the MCP tools: a component that conceals its content does not tell of
  its items, and `item` and `item_name` answer `no_such_item`; aim at the component.
- `Runtime::set_number` and `Component::set_number` set the number of a slider, knob,
  fader or number field as one edit and answer with `SetNumberOutcome`. The `ui_input`
  tool has it as the step `set_value`. `Runtime::blocking_dialog` names the modal
  dialog that keeps input from a component.
- `ui_input` says that the interface's clock stands still (`too_soon`) when a second
  click has to wait for it, instead of running out of time. **Breaking**:
  `InputRefusal::TooSoon` has `paused`; match `TooSoon { wait, .. }`.
- `InputRefusal` has `NoNumber`, `BeingEdited`, `NumberRefused` and `NothingFocused`.
- `text` of `ui_input` goes to what has the focus when it has no `id`.
- `pert-ui-mcp`: `ToolHost::INSTRUCTIONS`, `ToolHost::MAX_WAIT` and
  `ToolSession::is_closed`, for a transport of your own.
- `pert-ui-mcp`: `ApplicationTool::with_work` runs the long part of a tool as
  `ToolWork` on the thread of the call, not on the UI thread, and `ToolFailure` gives
  an error a code of the application's own, which clients get as `reason`
  (`ToolError::reason`). `WorkStatus` tells work that its call was cancelled.
- **Breaking (inspection schema 28):** `WindowInspection::title` has the title that
  was last asked for, and `ui_info` reports it. Write `title: None`, or `null` in
  JSON, where there is none.
- **Breaking** in the answers of the MCP tools: a whole number has no fraction (`4`,
  not `4.0`).
- **Breaking** in inspection: an `f32` in values and properties is the decimal it is shown as
  (`0.8`), not the nearest `f64` (`0.800000011920929`); convert with `as f32`
  to compare.
- **Breaking** in the answers of `ui_inspect`, `ui_diff`, `ui_wait` and `ui_input`:
  each component has its `key`, and `path` only when `ui_inspect` is asked for
  `paths`. A page ends at about 24 KB unless one component has more.
- **Breaking** in `pert-ui-mcp`: `ToolHost::attach` takes no root, and tools reveal
  components wherever they are mounted, also after the application has replaced its
  interface: replace `ToolHost::attach(ui, &root, options)` with
  `ToolHost::attach(ui, options)`. `InputRefusal::OutsideRoot` is gone.
- `pert-ui-mcp`: `text` of `ui_input` fills in concealed text fields, and starts
  the editor of a focused inline number as typing does. The answer says
  `handled: false` when the control has no use for text.

## 0.3.228 (2026-12-29): An application's own tools

- System font discovery counts each face from a shared memory buffer only once
  toward the family limits.
- `FrameImage::required_bytes` checks the RGBA8 frame budget before allocation.
  Both `pert_ui::testing` and `pert_ui_runtime::testing` re-export `LimitError`
  and `ResourceKind`.
- **Breaking** `Viewport::with_scale` and `Viewport::with_physical` now return
  `Result<Self, GeometryError>`. Use `viewport.with_scale(scale)?` and
  `viewport.with_physical(extent)?` to propagate invalid scales and mismatched
  zero dimensions.
- `pert-ui-mcp`: `ToolHost::add_tool` offers an `ApplicationTool`, a function of
  the application's own that runs on the UI thread. One that may change something
  needs a session with input. Added `ToolDefinitionError`,
  `ToolError::Application`, whose code is `application`, and
  `ToolDescription::open_world`. The README describes how to use the crate.
- **Breaking** in `pert-ui-mcp`: `ToolDescription::name` and `description` are now
  `String`: replace `tool.name` with `tool.name.as_str()`, or with
  `tool.name.clone()` to keep it. `completed` of
  `ToolError::OutcomeUnknown` is now an `Option`, `None` for tools without steps:
  replace `completed: 0` with `completed: Some(0)` for `ui_input`.
- The gallery offers MCP clients `gallery_pages` and `gallery_open_page`.

## 0.3.227 (2026-12-29): Safer tools for AI clients

- `Row`, `Column` and `Wrap` gain `child` and `extend_children` for appending
  children in order before keying the container.
- `ParameterSnapshot::preview_or_base` borrows the editor value independently
  of any effective overlay.
- Added `HostIntegration::button_presses`, the pointer buttons that are down, each
  with the number of its press. A host that sends input of its own can tell its press from a
  person's.
- Content search finds a component by its label or default name also when its own
  name is blank, as inspection does.
- `pert-ui-mcp`: `ToolHost::attach` takes the runtime mutably: replace
  `ToolHost::attach(&ui, …)` with `ToolHost::attach(&mut ui, …)`. Its sessions
  close with the runtime. `run_headless` refuses a host of another runtime.
- `ui_input` lets go of the button after any failing gesture, presses modifiers
  before their key, and sends no keys past an application dialog. A hold that is
  lost stops no other session. A step that is cut short, such as a double click
  whose first click takes the control away or a drop that would reach another
  target, fails with the new `ToolError::InputStopped`, whose code is
  `input_stopped` and which has a `reason`.
- Dropping a `ToolHost` lets go of what a session holds.
- `ui_inspect` and `ui_diff` answers have a size limit in bytes besides the
  number of components. A path that is too long is left out and reported as
  `path_too_long`. `ui_diff` leaves out descendants of `ignore_ids`.
  `ui_check` has the status `gone` for a part that is no longer there.
- `run_headless` returns when the interface fails while it closes, and the
  receipt of the request to close has then failed.
- `pert-ui-gallery-mcp` refuses a repeated or empty `--page` or `--size`.

## 0.3.226 (2026-12-28): Labels name every component

- `Element::with_label` names `Breadcrumb`, `CollectionFilter`, `ColorPicker`,
  `ColorSwatch`, `CommandPalette`, `FileBrowser`, `HistoryNavigator`, `QuickPick`
  and `SplitPane` in inspection. They ignored it and kept names such as "Color
  picker". A `Field` around one names it too. Their own `name`, where they have
  one, still comes first.
- Added `Semantics::default_name`: a component's own name for itself, used when
  neither the application nor a label names it.
- `pert-ui-mcp` has `ui_wait`, which waits for components to appear, change
  value, disappear or come to rest, and `ui_hit_test`, which tells what a press
  would reach. `ToolError` has `Unreachable`.
- `ui_input` can hold a button or a key over several calls, with `press`, `move`,
  `release`, `key_down`, `key_up` and `cancel`. `ToolOptions::hold_timeout` says
  for how long. `InputRefusal` has `NothingHeld` and `Interrupted`.
- `ui_diff` tells what has changed since an earlier `ui_inspect` answer, and
  `ui_check` what is new or resolved since an earlier check, in one part of the
  interface if wanted. `ui_capture` can frame the controls and label them with
  their ids. Without a window, `ui_clock` stops the clock or moves it on and
  `ui_resize` changes size and scale; `run_headless` therefore takes the
  `ToolHost`: replace `run_headless(&mut ui)` with
  `run_headless(&mut ui, &host)`. `InputRefusal` has `TooSoon`. `ToolError` has
  `ExpiredObservation`, `IncompleteObservation` and `Unsupported`.

## 0.3.225 (2026-12-28): Tools for AI clients

No public item of the published packages is added, removed or renamed.

- The new package `pert-ui-mcp`, which is not published, lets an MCP client that
  starts an application inspect, capture, check and operate its interface over
  stdio. Images and input each need a grant from the application.
  Applications can serve the same tools over a transport of their own.
- The gallery has an `mcp` feature: `pert-ui-gallery --mcp` opens a window and
  `pert-ui-gallery-mcp` runs without one.
- Inspection names a `Plot` by its element's label, as other controls. It was
  always "Interactive plot"; a plot without a label now has no name.

## 0.3.224 (2026-12-28): Fixes to controls, lists and palettes

No public item is added, removed or renamed.

- A caption, title or list row too large to prepare as one text, such as
  thousands of letters in a `Button`, is shortened. It failed the flush with
  `TextLimit::RasterSide`. Styled content that large shows its first line plain.
  `fitted_text` with an ellipsis mode truncates such a line at any width, and so
  does a `Label`, instead of refusing it.
- An estimated `VirtualList` settles in one flush also when its estimate is many
  times the real heights. Without overscan it could fail with `UpdateLimit`.
- A control that becomes enabled under a resting pointer shows its hover at once,
  and so does one that a drag from elsewhere ends over. The refresh that tells
  it, `PointerEvent::is_refresh`, now also follows the end of a capture.
- A component that is hidden under the pointer gets
  `Component::hover_changed(false)` before `cancel_input`.
- In a theme with `BorderWidth` 0, slider tracks, the rings of radio buttons and
  checkboxes, the underline of a `Link`, the outline of a `ColorPicker`'s thumbs,
  and the marks of `Gauge` and `LevelMeter` stay one pixel thick.
- The built-in palettes have new values for `Error`, `TextSelection` and, in the
  dark one, `SurfaceHover`, `Selection` and `SelectionFocused`: error text is
  readable on hovered and selected rows, and selected text shows in a hovered
  field. `Color::SURFACE_HOVER` has the new dark value.
- A framed `Select` draws the group of its value in its text color, no longer in
  `Muted`, and shortens a long one with an ellipsis.

## 0.3.223 (2026-12-28): A simpler runtime

Inside `pert-ui-runtime`, shared rules replace special cases and long source
files are split. No public item is removed or renamed.

- `ReceiptStatus` implements `PartialEq` and `Eq`, by the receipt it observes.
  `ReceiptStatus::binding` and `ReceiptStatus::same` no longer require the
  status to be `Clone + PartialEq`.
- `ReceiptStatus::set` with a status equal to the current one changes neither
  `get` nor the binding; `get` gave the new one.
- The provider of `InspectionService::set_application` may install another one
  while it runs.
- Children described for a component that manages its own are refused before
  anything is mounted, and a hidden component is not asked for
  `Component::child_visible`.
- A parameter that is released while its sink fails shows the failure in both of
  its views, and a sink that panicked stays registered.
- Focus that a view had asked for no longer keeps the opener of a surface from
  getting focus back once the view is gone.
- The frame of an enabled control no longer repaints when the theme's
  `BorderWidth` changes; only a disabled one uses it.
- A color toned from a base role, and the position of a line or a mask, may differ
  in the last bits.
- An invalid text scale, width or gap is reported before other errors, and a
  paragraph on an exact half pixel rounds as other text does.
- With the `serde` feature, a float is no longer a newtype to formats that mark
  them, such as RON; JSON has the same form. Of several invalid values in a
  workspace document, another one may be reported.
- A `Driver` drag no longer fails when the window that the test had selected
  beside it was closed during a step.

## 0.3.222 (2026-12-28): Simpler components

- A `MultiSelect` row that is disabled while the pointer is pressed on it lets go
  of the pointer.
- A `Chip::remove_name` binding that reads empty gives the default name of the
  string table instead of no name, as an empty fixed name does.
- A vertical `LevelMeter` draws the held peak at the start of its scale, which
  fell below the meter.
- A slider, `RangeSlider` or number input that is bound to another source, or
  loses its step buttons, while the pointer is pressed on it lets go of the
  pointer and its timer. A step button that went away kept stepping.
- A slider whose parameter's delivery failed since the last update takes no edit
  instead of beginning one that is refused.
- Enter and F2 held with a modifier no longer open a resting `InlineText`; they
  reach the application's commands, as they do in an inline number row.
- The clear button of a `SearchField` hides while an input method composes, as
  that of a `TextField` does.
- A number input whose editing is revoked while a step button is held takes no
  more steps, and a text field described again during a selection drag lets go of
  the pointer.
- A text field's counter makes room for a new limit at once.
- A disabled text field or number input reports `read_only` false in inspection,
  as other disabled controls do, and opening the clipboard menu of a field that
  takes no paste does not read the clipboard. The menu itself is built in the
  field's first update.
- A narrow text field keeps more of its width for the text, and its clear and
  reveal buttons drop their highlight when something opens over them.
- A `PropertyGrid` keeps other keys to itself while its divider is dragged, as
  `SplitPane` does.
- A `SplitPane`, `ScrollArea` or `PropertyGrid` that is described again so that a
  drag in it ends lets go of the pointer at once.
- A press on a tab that is replaced under the same key no longer moves the new
  tab, and a tab whose detach permission is withdrawn loses it although another
  tab's cannot be read.
- A held arrow key whose release arrives after focus moved to an `Accordion` no
  longer moves its active header.
- With focus in a filtered collection, a row that is made active just after the
  source was replaced stays active; the filter moved the active row to the one
  nearest to the hidden row.
- A `CollectionFilter` over a tree that was empty at first counts the nodes it
  gets later.
- A double click on a tree's scroll bar no longer expands or collapses the row
  under it.
- A `PropertyGrid` ends a `RichText` label without formatting in "…" as it does a
  plain one.
- A pressed scroll bar thumb is highlighted at once, not at its first move.
- `QuickPick::placeholder` and `QuickPick::empty_text` show the styling and
  icons of a `RichText`. A bound placeholder is read while the picker is open.
- An open submenu closes when its row is no longer available, and stays closed
  when the row becomes available again.
- A menu row described again without its shortcut no longer shows it.
- An element labelled with `UiSettings::library_text` has that text before its
  first update, so content search finds it in a part that is not shown yet.
- A folder with an unreadable entry can be listed again in a `FileBrowser` whose
  string table is not the default one, which failed with
  `LayoutError::InvalidChild`.
- `FileBrowserController::path_of` takes only the row keys the browser gave out,
  not other spellings of their numbers.
- The open overflow menu of a `Breadcrumb` stays open when the string table
  changes.
- A `FloatingWindow` whose move or resize permission is withdrawn takes no press
  or key for it from then on, instead of from its next update.
- A `FloatingWindow` placement that is changed and changed back before
  `on_frame` is called is not reported.
- A minimized `FloatingWindow` no longer lists a resize action in its semantics.
- A `Document`, `Plot` or `RangeSlider` that follows something it cannot read while the
  pointer is pressed on it lets go of the pointer and its timer.
- The wheel scrolls a `Document` in a `ZoomView` by the distance scrolled. It
  applied the zoom twice.
- A `Document` selection by words or lines keeps to whole ones while the view
  scrolls at an edge, and follows the wheel during a drag.
- The legend of a `Plot` leaves no room for a focus ring in a theme without one.
- Added `KeyTransition::is_down`, true for a press and a repeat.
- Added `Constraints::fit`, the size that content which keeps its aspect ratio
  takes in the available space.

## 0.3.221 (2026-12-28): Shortened captions, hidden content and dialog fixes

- Controls with a one-line caption end it in "…" where they are too narrow
  instead of cutting a letter: buttons, links, chips, toggles, checkboxes, radio
  and segmented choices, dropdowns and their rows, breadcrumbs, table titles and
  inline fields. The name keeps the full text, and inspection reports `truncated`
  and `shown`, and `label_truncated` for the label of an inline field. Placeholders,
  units, and the texts of `Plot` and `Gauge` end the same way. Such a control
  measures no wider than its parent offers, as in a `Wrap` or a `ScrollArea` that
  scrolls both ways, unless its minimum width is.
- Added `Painter::fitted_text`, which fits a text to a width while painting, as
  `MeasureContext::fitted_text` does during layout.
- Content with nothing to show leaves no gap in `Column`, `Row`, `Wrap`, `Grid`,
  `Form` and `Toolbar`, and no divider in `SplitPane` and `RegionLayout`: a `View`
  or `Banner` hidden by its signal, a `Show` without its child, an empty
  container, and a `Breadcrumb` or choice group without entries. A hidden control takes its `Field` or `PropertyGrid` row with it. A
  hidden region gives its space to the center and gets its extent back. Added
  `Component::presence`, `MeasureContext::presence` and `Presence`, with which
  custom components and containers take part.
- An inline decimal field between whole bounds, such as 0 to 1, reserves room
  for the decimals of its step, and a longer value takes the free space of its
  row. It showed 0.51 as "0.".
- Added `FileDialogRequest::replace_existing(false)` for a save that never
  overwrites: the dialog says that the name is taken and stays open. Added
  `StringRole::FileDialogNameTaken`.
- A list, table or tree shows an active item that was set before its row
  existed as soon as the row arrives, so a file dialog's folder tree opens at
  the current folder.
- The search fields of `CommandPalette`, `QuickPick` and `MultiSelect`, the
  option list of `MultiSelect` and the column titles of `FileBrowser` have names.
  So have the open lists of `Select` and of menus, the stack of toasts, and the
  editor of an inline field in text mode, which takes the name and the error of a
  `Field` around it. Content search finds a dropdown by the name of its `Field`. Added
  `StringRole::SelectOptions`, `StringRole::MenuItems` and
  `StringRole::Notifications`.

## 0.3.220 (2026-12-27): First release on crates.io

- Published the library packages on crates.io, with a homepage, docs.rs builds
  with the optional features of `pert-ui-core`, `pert-ui-scene`,
  `pert-ui-runtime` and `pert-ui-extras`, and a license expression for
  `pert-ui-runtime` that names its bundled Apache-2.0 icons.

## 0.3.127–0.3.219 (2026-11-23 to 2026-12-26): Embedding, documents, plots, themes and the browser

- Fixed `Trace` on 32-bit targets, where a full window of the largest capacity
  on a wide display overflowed its column arithmetic.
- Added `RegionLayout::center_pass_through(bool)`, which opens the center to the
  pointer and to what is drawn below, while edges and dividers still claim. The
  divider of a `SplitPane` marked with `Element::with_pass_through` now takes
  presses too.
- `Plot` reports each series' kind, level, size and at most 64 of its exact
  samples in the `series` property of inspection, spikes included.
- Added `ScaleGradient`, theme colors that follow a scale, for
  `LevelMeter::gradient`, `Trace::gradient` and `Gauge::gradient`. Added
  `LevelMeter::fall`, which lets the bar sink steadily, and `Gauge::glide` and
  `Gauge::readout`, which move the pointer smoothly and show the value and the
  ends of the scale as text. All are off by default.
- Added optional looks for live readings: `Trace::line_width` and `Trace::fill`,
  `LevelMeter::bands`, `LevelMeter::segments` and `LevelMeter::thickness`, and
  `Gauge::style` with `GaugeStyle::Dial`. The defaults look as before.
- Added `Plot::fit_gutters(bool)`, which reserves room beside the data only for
  the labels, titles, legend and readout a plot shows, and
  `Plot::readout(bool)`, which hides the line with the cursor's values. A plot
  with all of them off is data from edge to edge. The default keeps the fixed
  gutters. `PlotAxisStyle`'s `Debug` output names its gutter `fixed_gutter`.
- `ToastHost`, `Dialog`, `AlertDialog`, `FileDialog`, `Popover`, `Tooltip`,
  `ContextMenu`, `QuickPick` and `CommandPalette` marked with
  `Element::with_pass_through` let the pointer through where their content does.
  Around such content an unmarked owner is now itself the pressed component,
  in `Runtime::press_target` and for keeping focus inside it, instead of a
  generated child.
- Added `SceneRenderer::referenced_external_textures` in `pert-ui-wgpu` (both
  `wgpu` 31 and `v30`), returning the external texture IDs the prepared scene
  needs bound before `encode`.
- Added `Runtime::press_target`, `PressTarget` (`Component`, `Captured`,
  `Drag`, `Dismisses`, `Blocked`, `Nothing`, also re-exported with `ModalScope`
  in `inspection`), and `Component::modal_backdrop` / `ModalBackdrop` (`Blocks`,
  `Dismisses`) for side-effect-free point hit and modal/surface-interception
  queries on any open native window (including blocking dialog scrims and
  dismissing modal `QuickPick` backdrops).
- Added `ToolGroup::shrink_to(Length)` so shrinkable toolbar groups shorten
  toward their effective floor (automatically applying `with_grow(1)` to a
  single control and requiring explicit `with_grow` on multi-control groups)
  before other groups collapse into the overflow surface or wrap under
  `ToolbarOverflow::Wrap`, and widen again when space returns.
- Resting editable `InlineInteger`, `InlineDecimal` and `InlineSlider` controls
  now open text mode directly on unclaimed typed numeric input (digits, signs,
  decimal separators and localized `NumberLocale` separators), replacing the
  resting value as an undoable edit while preserving command-binding priority
  at rest and Escape cancellation.
- **Breaking (inspection schema 27):** added `ComponentInspection::help_owner`,
  `Semantics::provides_help`, and `RichText::has_icons` so inspection snapshots
  and `Runtime::query` report which `Tooltip` or embedded help control explains
  a component (stopping at surface and native window boundaries) without
  relying on internal child keys; advanced `InspectionSnapshot::SCHEMA_VERSION`
  from 26 to 27.
- Added `Label::reserve_line(bool)` to keep one line of the label's text format
  height while its content is empty without adding an accessible name.
- Added `Constraints::{with_stretched_width, stretched_width}` so containers
  that stretch children horizontally (`PropertyGrid`, `Grid`, `Form`,
  `Column::align(Align::Stretch)`, `SplitPane`, `Container`, `ScrollArea`,
  `Collapsible`, `Tabs`, `ToolWindowLayout` panels, and window roots) advertise the stretched width during measurement;
  `Field::measure` now wraps its label and help/status text at the stretched
  width instead of a narrower control's width.
- Added `ToolWindowOptionIcons` and `ToolWindowLayout::option_icons` so hosts
  can supply leading icons for the built-in Move submenu, edge destinations,
  Overlay, Dock, Float and Open in window rows in both the panel header menu
  and the stripe context menu.
- Added backend-independent host-owned external textures: `ExternalTextureId`,
  `ExternalTextureAlpha` (`Premultiplied` and `Opaque`),
  `DrawCommand::DrawExternalTexture` (with `DrawCommand::draw_external_texture`),
  `SceneError::UnresolvedExternalTexture` (propagated as a recoverable
  component failure in `AppError::Drawing`), `ExternalTextureOptions`, and
  `Painter::draw_external_texture`; added `ExternalTextureBinding` and
  `SceneRenderer::{set_external_texture, remove_external_texture,
  clear_external_textures}` with encode-time missing-ID and target-aliasing
  preflight in `pert-ui-wgpu` (both `wgpu` 31 and `v30`); and added borrowed
  `ExternalTextureSnapshot`, `ExternalTextureResolver`, and
  `CpuRenderer::{render_with_external_textures,
  render_opaque_with_external_textures, serve_captures_with_external_textures}`
  in `pert-ui-cpu` while keeping `CpuRenderer: Send + Sync`.
- Split `pert-ui-wgpu` into explicit `wgpu31`, `surface` (default
  `["wgpu31", "surface"]`), and additive `wgpu30` Cargo features: embedded
  `wgpu` 31 hosts can disable `surface`, and `wgpu` 30 hosts can enable
  `wgpu30` (exposing `pert_ui_wgpu::v30::{SceneShared, SceneRenderer}` plus
  re-exports of the shared crate-root target/error types without pulling
  `wgpu` 31 when default features are disabled, while unifying cleanly
  alongside `default`).
- Added surface-free, `Send + Sync` (on native) `pert_ui_wgpu::{SceneShared,
  SceneRenderer, TargetSpec, TargetLoad, EncodedFrame}` and
  `RenderError::NotPrepared` for embedding `pert-ui` GPU rendering into
  host-owned `wgpu::Device`/`wgpu::Queue`/`wgpu::TextureView` pipelines, with
  device-wide shared texture pools, format-keyed pipelines, full-attachment and
  signed sub-viewport placement, scissored local clear vs full `LoadOp::Clear`,
  `SceneRenderer::prepare_arc` O(1) `Arc::ptr_eq` skipping, and
  generation-checked `mark_submitted(EncodedFrame)`; `pert_ui_wgpu::Renderer`
  now delegates scene preparation and encoding to `SceneRenderer` and is
  `Send + Sync` on native targets.
- Added `host::paint_settled`, `host::paint_flushed`, and
  `host::DEFAULT_SETTLE_FLUSHES` for bounded flush-and-paint settlement shared
  by the native `App` host and `pert-ui-web`.
- Added `TextEditError::{check_single_line, check_multiline}`,
  `TextPreedit::empty`, and backend-free host IME helpers
  `host::{HostImeSession, NativeImeEvent, sanitize_preedit, sanitize_commit}`
  shared by the native `App` host and `pert-ui-web`.
- Added `Element::{with_pass_through, pass_through}` (refreshing stationary
  hover on redescription without forcing layout) and
  `HostIntegration::{dispatch_pointer, pointer_hits_ui, interaction_state}`
  with `PointerDispatch`, `InteractionState`, and `ModalScope` for embedded
  host pointer arbitration across panels, popovers, captures, drags, and modal
  dialogs.
- Added `HostIntegration::{set_scene_background, scene_background}` and
  re-exported `Color` in `pert_ui::host` / `pert_ui_runtime::host` for
  per-window scene backgrounds independent of theme styling, and documented
  `Send + Sync` as a guarantee for `DisplayList`, `DisplayListParts`, and
  `VectorRasterizer`.
- Renamed crate directories under `crates/` without the `pert-ui-` prefix
  (`crates/pert-ui` → `crates/ui`, `crates/pert-ui-core` → `crates/core`, etc.);
  package names are unchanged.
- Added `core::str::FromStr` for `ChoiceId` alongside `TryFrom<&str>`.
- Raised the pinned toolchain and MSRV to Rust 1.101.0 (enabling
  `trim-paths = "object"` in release profiles), updated `swash` to 0.2.11
  (deduplicating `skrifa`/`read-fonts`), `thiserror` to 2.0.24, `trybuild` to
  1.0.128, and the WebAssembly `wasm-bindgen` family to 0.2.131 / `js-sys` &
  `web-sys` 0.3.108.

- **Breaking:** removed the optional `pert-ui-material-icons` and
  `pert-ui-material-symbols` crates; register an icon or symbol font directly
  with `FontManager::register` and resolve glyphs via `FontManager::icon_glyph`
  (or use SVG icons), while standard `Icon` roles continue to use the minimal
  built-in subset in `pert-ui-runtime`.

- The focused, selected row of a single-selection list, tree or file browser gets
  the `OnSelection` band that multiple selections already had, a focused table
  marks its active row until a column is active, and an `InlineToggle` that is
  on shows hover and press.
- The gallery's Dracula, VS Code Light Modern and Classic Aqua themes keep
  supporting, matched and status text readable on hovered and selected rows,
  show the segments that are not chosen and the focus ring on pressed buttons,
  and keep the same readability rules as the built-in palettes.
- Added `Palette::from_base`, which makes a palette from an application's own
  background, text and accent with guaranteed text contrasts, or returns
  `PaletteError::LowContrast` below `Palette::MINIMUM_BASE_CONTRAST`. The gallery's
  new Nord theme uses it. `Palette::mode` tells which mode a palette is for.
- Added `Theme`, one value with both palettes, the surface recipes and every
  density's measurements, and `ThemeManager::{theme, set_theme, update_theme,
  theme_binding}` to read, replace, change and follow it in one step. The mode,
  density and existing setters are unchanged. `Palette::with_color` and
  `Palette::with_default_color` are now `const`.
- Added `Theme::with_metric_in_all_densities`, which sets a measurement such as the
  corner radius or a text size in every density at once.
  The gallery's measurements page can copy one density's style to the others.

- Made the look and API of the controls more consistent:
  - A read-only `MultiSelect`, and a read-only or disabled `SegmentedControl` or
    `InlineChoice`, take the outlined frame of an inactive `Select`.
  - The chevron of a wide `Select` stays at the trailing edge, the remove mark of
    a `Chip` is centered, a unit no longer touches the step buttons of a number
    field, `ColorSwatch` has rounded corners, and the margin of `QuickPick` and
    `CommandPalette` matches other popups.
  - Expanded `Collapsible` and `Accordion` content starts a `MetricRole::ItemGap`
    below its header; remove a gap the content added itself.
  - Added `RangeSlider::editable`, `RangeSlider::read_only` and
    `HistoryButtons::disabled`. `RangeSlider::new` takes its name as a
    `TextSource` and its signal by value or reference.
  - **Breaking:** `RangeSlider::new` no longer takes every `Into<String>` name;
    pass a `Cow<str>` as `name.into_owned()`.
  - **Breaking:** `LevelMeter::color` and `Trace::color` → `color_role`.

- Added optional presentation icons across pickers, commands, history lists,
  document completions, property grids, toasts and inline readouts:
  `Runtime::set_command_icon`, `Runtime::command_icon`, `CommandEntry::icon`,
  `PickItem::icon`, `NavigationHistory::visit_with_icon`, `HistoryEntry::icon`,
  `DocumentCompletion::icon`, `Property::leading_icon`, `Toast::leading_icon`,
  `InlineReadout::leading_icon`, and `RichText::{leading_icon_plain, first_line,
  check_limits}`. `Button::command`, `MenuItem::command` and `CommandPalette`
  adopt a command's icon without duplicating it on `Button::command_icon`;
  `PropertyGrid` and `Toast` now draw icons and spans from `RichText` labels and
  messages; `InlineField` reserves space for icon-only captions; and
  `IconSource` is now also exported in `prelude` and `commands`. Built-in
  matching, deduplication, semantic names and copied text exclude icons.
  **Breaking changes:**
  - `PickItem` gained public field `icon: Option<IconSource>`; construct items
    with `PickItem::new` and `.icon(...)` instead of struct literals.
  - `PickItem`, `HistoryEntry<T>`, `HistorySnapshot<T>` and `DocumentCompletion`
    are now UI-thread-only (`!Send`, `!Sync`) because they can hold
    runtime-registered `IconGlyph`s; return plain data from worker threads and
    construct these values on the UI thread.

- Added `RevealAlignment` and `reveal_aligned` on `ListController`,
  `TableController` and `VirtualAxis` for start, center, end or nearest
  placement. Existing `reveal` calls keep minimal scrolling.

- Fixed long jumps in `VirtualList::estimated` that could leave the target
  outside the viewport: `reveal`, a newly set active item and the End key now
  finish with measured line sizes.

- Fixed work left behind by a flush: text commands requested while it refreshes
  hover are delivered by the same flush, a command invoked by a timer no longer
  makes the native window report a component failure, and requests that wait
  for a shown window no longer keep `application_deadline` due while every
  window is hidden. `flush_windows` then also finishes queued commands.

- Fixed native input after a component failure or a focus change: held
  modifiers, the IME state, the pointer position and a focus gain survive the
  retry delay, a popup's dismissing press no longer swallows a later release,
  and reactivating a window skips a control disabled meanwhile.

- Added `HostIntegration::text_input_to` and `text_preedit_to`. The native and web
  hosts use them, so composed text no longer reaches a field that takes focus
  while it is delivered.

- Fixed browser input in `pert-ui-web`: buttons pressed together, repeated
  Command shortcuts on macOS and Ctrl+Shift+digit shortcuts all work; a shortcut
  that focuses a field no longer types into it; pasting an item without text
  no longer inserts earlier text; and focus returns to its widget with the page.
  A page control keeps its focus when the application moves its own, a failing
  update or paint is retried with pauses, and a canvas side stays within the
  device's limit. Added `pert_ui_wgpu::Renderer::max_surface_side`.

- Fixed drawing in isolated layers: a shaped clip larger than its component no
  longer cuts an outer shadow at the component's box, a layer keeps the whole
  soft edge of a strongly magnified fill, and the GPU keeps very faint colors as
  the CPU does. The GPU renderer now also refuses invalid shapes, shadows and
  strokes in layers that show nothing.
- Added `PreparedLayer` and `LayerPrepareError` to `pert-ui-scene`: the nesting, visible
  area and clip of a scene's isolated layers, which both renderers now use.
- Added `FontDiscoveryRequest::required_chars`: the characters whose ink a fallback
  font must provide.
- Fixed bound child labels after a failed update: labels the update had already
  replaced get their text back also when a later label cannot be read.

- Fixed state left behind between windows: detaching a view with an open popover
  no longer sends typing in the source window to the view, a dialog can open
  in the turn another window's closed, a dialog closed while its window is hidden
  no longer blocks the others, and `Runtime::reparent` clears focus in the window
  that shows the moved component.
- Fixed windows that are hidden or closed: a dialog open while its window was hidden
  has focus again when it is shown, a failing window request no longer cancels the
  ones queued after it, and a refused close of a detached window goes to
  `App::on_window_error` instead of `App::on_error`. Custom hosts use the added
  `HostIntegration::forget_suspended_focus` and `HostIntegration::detached_close_refusal`.
- Changed redocking to focus what was focused last in the detached window instead of
  what was focused when it was detached.

- Fixed typing where characters join: the next character lands after the one just
  typed also inside a joined cluster, such as Devanagari conjuncts and emoji
  joined by a zero-width joiner, in text fields and `Document`.
- Fixed a possible panic when a concealed field is edited after its text was too large
  to reveal.
- Fixed missing-glyph boxes that stayed although an installed font has the
  character: an unfinished font search continues on later flushes and
  `Runtime::next_deadline` includes it. A font family over the limits no longer
  ends the search, and one large family no longer exceeds the search budget.
- Fixed application work in `pert-ui-web`: `UiSender::send` from a promise or a
  JavaScript callback wakes the page, and intervals, mailboxes and deferred tasks
  go on while the page is hidden.
- Fixed smaller faults: a component whose update fails keeps the live data of its
  series until the retry, a refused remote commit reports its `commit_sequence`,
  and timers and live data follow the time of a flush made by a task or tick.
- Fixed fallback fonts: a character the first font draws blank finds its font also
  when many others are loaded, and the line-number margin of `Document` follows a
  digit's font that is found later.
- Changed `DocumentLayout::place` to return `false` between `replace_selection` and
  the next arrangement.
- Added `HostIntegration::is_closed`; `HostIntegration::close_detached_window` returns
  `PresentationStatus::Failed` when the cleanup before it hides the destination.
- Breaking: `WebSession::shutdown` returns the errors of the components' cleanup;
  use `drop(session)` to have them logged in the console.
- Changed an unreadable fallback font file from an error of every flush to a
  skipped font, listed by the added `FontManager::unreadable_fallback_fonts`. A
  `FontDiscovery` provider reports one with `FallbackDiscovery::with_unreadable`.

- Added an animated tube scroller with a rippling reflection to the gallery
  Welcome page and a static title for reduced motion.

- Added experimental WebAssembly browser support:
  - Added `pert_ui_wgpu::Renderer::new_web` (`wasm32` only) targeting WebGPU
    with sRGB `view_formats` over linear browser canvas swapchains and
    matching sRGB isolated-layer atlases.
  - Guarded `pert-ui-runtime` against `wasm32-unknown-unknown` runtime panics:
    `Profiler` spans record call counts and nesting with zero elapsed duration
    on `wasm32`, and `Pending::wait` / `Pending::wait_timeout` check
    immediately without blocking on `wasm32`.
  - Exposed `pert-ui-gallery` as a library (`MountedGallery`,
    `fonts_from_bytes`, optional `native` and `noto` features) with OS-window
    detachment disabled and single-threaded live/timer/PNG demos on `wasm32`.
  - Added the reusable `crates/pert-ui-web` browser host (WebGPU with
    automatic `pert-ui-cpu` Canvas 2D fallback including WebGPU device-loss
    fallback, hidden-textarea IME, DOM `paste` support, macOS `Cmd` shortcut
    mapping and `devicePixelRatio` tracking), the `apps/web-gallery`
    GitHub Pages showcase (hosting the component gallery and all workspace
    example applications behind a top-bar selector and `?app=<id>` URLs),
    `scripts/gate.sh web` (wired into CI), `.github/workflows/pages.yml`, and
    [docs/web-guide.md](docs/web-guide.md).

- Added `RangeSlider::on_change` to report changed intervals on release
  and keyboard steps. Menu captions align across rows with and without
  `MenuItem::leading_icon`. A `FileBrowser` mounted with `folder_filter`
  places each search above its pane. Look up the entry field under
  `files/filter` instead of `bar/filter` in that configuration.

- Added `Gradient::sample_opaque_srgba8` and `sample_opaque_srgba8_row` for
  direct, dithered sRGB output. The CPU renderer fills padded opaque diagonal
  ramps several times faster when it cannot reuse an earlier frame.
  The CPU renderer skips hidden fills under opaque borders, repeats encoded
  rows or columns for axis-aligned ramps and reuses up to 8 MiB of opaque
  linear gradient pixels between frames.

- Added `Container::control` for custom content with themed control padding.
  `Container` and `Group` gain `padding_x` and `padding_y` for independent
  axis overrides. Existing constructors keep their spacing.

- Built-in controls and `Painter::focus_ring` use a single focus outline,
  including on pressed and selected controls. Default focus colors now
  differ from pressed fills. Slider outlines leave numeric readouts clear.
  Focused fields retain validation messages without a second outline.
  Invalid `Painter::field_frame` and numeric controls use `BorderWidth` at
  rest and `FocusWidth` on focus for their error stroke.
  Segments show all four focus edges. Slider handles and dial marks leave
  room for focus. Drag errors keep readouts clear. Toolbars show separators
  only between visible groups on the same surface.
  Added `Painter::focus_contrast_on` for custom
  artwork that explicitly requests an adaptive inner stroke.

- **Breaking layout change.** Grid centers shorter children vertically.
  Use the new `Grid::align(Align::Stretch)` for the previous full-height cells.
- Added `Container::page` for themed page margins. Selectable text, links
  and removable chips reserve focus clearance even at rest. In tight layouts
  this can change wrapping or the width needed for a row.

- Switched `App::new()` (including `.headless()`) and the default native
  `pert-ui-gallery` session to use `pert_ui::system_fonts()`, moved
  `pert-ui-noto` from `pert-ui-runtime`'s runtime dependencies to
  `dev-dependencies` so default native applications no longer bundle Noto text
  fonts (keeping `pert-ui-runtime` OS-service-free), and re-exported
  `FontSource` and `FontData` in `pert_ui_runtime::prelude` (reaching
  `pert_ui::prelude`, alongside `system_fonts` under `system-fonts`).
  **Breaking:**
  - `App::new()` / `App::headless()` now resolves operating-system fonts by
    default (glyph metrics follow host fonts and fontless environments fail
    with `TextError::NoFont`); for deterministic tests or fixed typography, add
    `pert-ui-noto` and call
    `App::new(..).fonts(FontSource::fixed(FontData::from_static(pert_ui_noto::SANS), FontData::from_static(pert_ui_noto::SANS_MONO))?)`.
  - Removed `Runtime::new()`, `Default for Runtime`, `Default for FontSource`,
    and `FontData::bundled` — construct runtimes explicitly with
    `Runtime::with_fonts(FontSource::none())`,
    `Runtime::with_fonts(pert_ui::system_fonts())`, or
    `Runtime::with_fonts(FontSource::fixed(FontData::from_static(pert_ui_noto::SANS), FontData::from_static(pert_ui_noto::SANS_MONO))?)`.

- Added opt-in operating-system font discovery through a new standalone
  `pert-ui-system-fonts` crate (`pert_ui_system_fonts::system_fonts()`,
  re-exported by `pert-ui` as `pert_ui::system_fonts()` under the new
  `system-fonts` feature, implied by `native` while keeping
  `pert-ui --no-default-features`, headless `cpu` and `pert-ui-runtime` free of
  OS font-service dependencies). Added the OS-free `pert_ui_runtime::host`
  discovery contract (`FontDiscovery`, `DiscoveredFamily`, `FallbackDiscovery`,
  `FontDiscoveryRequest`, `FontDiscoveryError`, `FontError::Discovery`,
  `FontSource::with_discovery`, `FontData::as_bytes`, and
  `FontSource::MAX_DISCOVERED_*` limits), seek-based `.ttc`/`.otc` SFNT face
  extraction with in-memory pinning, cluster-level drawable-glyph fallback
  (`.notdef` and covered-blank overrides across `TextLayout` and
  `ParagraphLayout`), and `--fonts noto|system` in `apps/gallery`.

- The gallery now shares a soundtrack selection between a list and a table
  sortable by game or composer. Other examples feature Amiga and C64 games,
  music and programming. Tracker pattern shows four channels of note data
  with keyboard navigation and range selection.

- Added standalone optional icon packs `pert-ui-material-symbols`
  (`MaterialSymbols::{register, icon, font, names, codepoint}`, static
  subsetted Material Symbols Outlined at `opsz=24`, `wght=400`, `GRAD=0`,
  `FILL=0`, 778 KB) and `pert-ui-material-icons`
  (`MaterialIcons::{register, icon, font, names, codepoint}`, complete
  unmodified Material Icons Outlined, 339 KB), both depending only on
  `pert-ui-runtime`. Subsetted `pert-ui-runtime`'s built-in icon font to only
  the glyphs of standard `Icon` roles (6,080 bytes instead of 378 KB) with
  byte-for-byte identical measured size, bounds and raster coverage for every
  role, and updated `FontError::UnknownIcon`'s display text to
  ``no icon is named `{name}` ``.
  **Breaking:** removed `FontManager::material_icon`; register
  `pert_ui_material_icons::MaterialIcons::register(&ui.fonts())?` once at
  startup and call `icons.icon(name)?` on the retained handle.

- Added `FontStyle` (`Normal`, `Italic`, `Oblique`) and underline /
  strikethrough text decorations across `TextFormat`, `TextSpan`, `Label`,
  `SelectableText`, `TextLayout` and `ParagraphLayout`. True italic and
  variable `ital`/`slnt` axes are used when available; upright fonts without a
  matching italic face or slant axis apply a 14° clockwise synthetic oblique
  shear across both `TextLayout` and `ParagraphLayout` without double-skewing.
  Underline and strikethrough decorations support three-state per-span
  inheritance (inherit, disable, or enable with inherited, role, or literal
  color), recolor on palette changes without reshaping, exclude hanging
  whitespace, leave icons and gaps undecorated, and do not cast shadows in
  `TextLayout::paint_shadow`. Added `DocumentDecoration::Strikethrough` in
  `pert-ui-extras`.
  **Breaking** for exhaustive matches on `DocumentDecoration`: add a
  `Strikethrough(range, role)` arm.

- Added `editable` and `read_only` to `Slider`, `InlineSlider`, `DragControl`,
  `Knob` and `Fader` for focusable monitors sharing an editable parameter.
- Added `ListController::mounted_count` for observing retained rows,
  `FileBrowser::sizing` for the preferred folder split,
  `ZoomView::grid_opacity` for local grid contrast and
  `Document::fixed_decorations` for immutable marks without a signal.
- Clicking a tool stripe button inside a scrolled container now keeps the
  button under the pointer until release.

- Added `FontWeight`, `TextFormat` and `TextError::InvalidWeight` for validated
  font weights (`1.0..=1000.0`, variable `wght` axes and multi-face static
  families; no synthetic faux bold) and whole-text typography formatting across
  `TextSpan::weight`, `Label::{format, weight}`,
  `SelectableText::{format, weight}`,
  `MeasureContext::{text, rich_text, fitted_text, paragraph}`,
  `Painter::{text, rich_text}` and `EventContext::{text, paragraph}` (all
  preparation entry points accept `impl Into<TextFormat>`, preserving explicitly
  typed `TextStyle` callers; calls relying on parameter-type inference such as
  `Default::default()` should pass `TextStyle::default()` or
  `TextFormat::default()`; `TextFormat::with_style`, `Label::style` and
  `SelectableText::style` replace the base `TextStyle` while keeping explicit
  overrides).

- Fixed a 1/255 tile-boundary seam in `ParagraphLayout` outline rasterization
  (`Outline::render`) by accumulating scanline winding in exact fixed-point
  integers, making cropped tiles bit-for-bit identical to full renders across
  all fonts and phases. Pinned `pert-ui-noto` explicitly in reference tests,
  pixel captures, screenshots, native checks, headless example sessions and
  font-dependent doctests, and added a non-Noto verification pass.

- Added `FontFamilyId`, `FontManager::register_family`,
  `FontSource::fixed_families`, `TextSpan::font_family`,
  `FontManager::MAX_CUSTOM_FAMILIES`, `FontManager::MAX_CUSTOM_FACES`,
  `FontError::EmptyFamily` and `FontError::DuplicateFace` for atomic multi-face
  font families and separate family, face and unique-byte resource accounting
  (counting shared `FontData` backing buffers once). `FontId` retains exact-face
  semantics for `FontManager::icon_glyph` and `TextSpan::font` and converts into
  a single-face `FontFamilyId` via `From`; `FontManager::set_default` accepts
  `impl Into<FontFamilyId>`.
  **Breaking:** `FontManager::default_font` and `MeasureContext::font` now
  return `FontFamilyId` instead of `FontId` (use `TextSpan::font_family` for
  family identities and `FontFamilyId::from` when comparing against a
  single-face `FontId`), `FontManager::default_font_binding` now returns
  `Result<ReadSignal<Option<FontFamilyId>>, RuntimeError>` (`None` represents an
  unavailable role; e.g.
  `assert_eq!(binding.get()?, Some(FontFamilyId::from(font)))`), and
  `FontManager::MAX_CUSTOM_FONTS` was replaced by
  `FontManager::MAX_CUSTOM_FAMILIES` and `FontManager::MAX_CUSTOM_FACES`.

- `Runtime::paint` now reports pending updates when a derived binding
  invalidates a reader before a flush. Unchanged results reuse cached drawing.
- Wrapped right-to-left text in `Document` keeps the caret visible in
  spaces hanging past the left edge. Tool window stripe buttons now start
  dragging at the same threshold as other drag sources.

- Added `FontSource` (`FontSource::fixed`, `FontSource::none`, `Default`),
  `Runtime::with_fonts`, `App::fonts` and `TextError::NoFont` for configuring a
  runtime's font source before initialization and handling unavailable text
  roles cleanly. `App::run` and `App::headless` require both `FontRole::Body`
  and `FontRole::Monospace` after the initializer returns, shutting down the
  runtime before dropping state on failure. Icon-only `RichText`,
  `Painter::icon` and explicit-font spans work without default text roles.
  (See the `FontManager::default_font_binding` breaking change above for the
  final `Option<FontFamilyId>` binding type.)

- Added the standalone `pert-ui-noto` asset crate exporting `SANS` and
  `SANS_MONO` (unmodified Noto Sans and Noto Sans Mono variable font bytes
  with their SIL OFL 1.1 notices). `pert-ui-runtime` now depends on
  `pert-ui-noto` for its default text fonts without changing runtime behavior.

- Added `DocumentDecoration::LineBackground` to shade a logical line across
  wrapped rows. **Breaking** for exhaustive matches on `DocumentDecoration`.
  Add a `LineBackground(index, role)` arm.

- The gallery opens with illustrated cards. Vector graphics starts with an
  interactive waveform. Keys 1 and 2 still select the wireframe and rubber
  mesh, and 3 returns to the waveform. In narrow windows the gallery points
  to the page-list button and wraps Tool windows settings to keep Search in view.
  Zoom stays visible when the status hint moves into the overflow menu.
  Navigation and window examples show the latest outcome beside the controls.
  Fonts & icons compares the same text in body and monospaced fonts.
  Source listings use numbered, selectable `Document` views. The introductory
  lessons mark changed lines, compare state APIs and explain the live rating.
  Layout examples mark gaps, spare space, pane limits and clipped edges.
  Physical keys highlights held keys and reports repeats and releases.
  Property grid edits a live channel preview. Toolbar can demonstrate
  overflow at any window width. Control matrix shows the same values
  across editable, read-only and disabled controls. The gallery compares
  multi-select commit modes, button styles and shared choices. Text input
  groups examples by task. Knobs & sliders shows base, preview and
  effective values on a common scale. The View menu changes a landscape,
  compass tiles reposition help as you move between them and a document shows which
  controls a view dialog blocks. Floating windows includes a source listing.
  Collections shares a selected sample across views. Virtual list shows
  the mounted row count. The browser uses the available width and the
  file dialog example previews a multi-file selection. Shape & measurements
  shows live diagrams for the active density. Typeface & glyphs lets you
  search the bundled Material icons and preview a replacement for each role.
  Images compares fitting across frame shapes and shows a larger SVG dial.
  Shadow editor improves preset contrast in both themes, marks matching
  presets and rounds the readouts to match the preview and generated code.
  Workspace opens with the full layout in a numbered editor. Profiler
  compares self times in a table. Static & live shows paint counts for the
  waveform, meter and checkboxes on request. The scope pairs a smooth
  gradient trace with a segmented level meter.

- The diagram editor example adds `--properties` to demonstrate editing
  mixed selections while preserving locked shapes.

- Added `Document::completion_provider`, `CompletionTrigger`,
  `DocumentCompletion` and `CompletionError` for caret-anchored suggestions
  with trigger characters, separate labels and checked replacement ranges.
  The editor keeps focus and builds the document change on acceptance.
  `Document::completion_limit` sets the candidate limit (default eight).
  `Document::completion_visible_rows` optionally caps the rows that fit.
  Backspace refreshes an open list when it exposes a trigger character.
  **Breaking:** replaced `.completions(lookup)` with
  `.completion_provider("", word_completions(lookup))` for word suffixes.

- Added the optional `plot` feature in `pert-ui-extras` with `PlotSeriesId`,
  `PlotSeries`, `PlotData` and `PlotError` to project shared records into
  validated line series with explicit gaps. Added `PlotAxis`, `PlotScale`,
  `PlotMapping`, `PlotLink` and `PlotSeries::reduced_lines` for linked navigation
  and stroke reduction by physical pixel column.
  Added `Plot`, `PlotX`, `PlotStyle`, `PlotAnnotation`, `PlotPlacement` and
  `PlotSeries::{label, style, annotate}` for interactive lines, gradients,
  shadows and persistent point labels.
  Added `PlotSeries::{points, bars, band, area, horizontal, vertical}` for
  mixed layers on the same axes.
  Added `PlotEvent`, `Plot::on_event`, `Plot::legend`, `PlotAxisStyle`,
  `Plot::{x_style, y_style}`, `PlotMarker` and `PlotStyle::marker` for point
  selection, keyboard legend controls and axis and marker presentation.

- Added `Document::decorations` and `DocumentLayout::set_decorations` for
  revision-checked text colors, diagnostic underlines and gutter marks.
  Build a batch of `DocumentDecoration` values with `DocumentDecorations::new`,
  which rejects invalid or conflicting marks with `DecorationError`.

- Added `ParagraphLayout::cluster_boxes` for inspecting visible text ranges
  and their visual positions in one pass.

- Added `Table::cell_ranges`, `TableController::cell_range`, `TableCellRange`
  and `TableCellPosition` for rectangular selection by drag or Shift navigation
  with edge scrolling across virtualized rows and frozen columns.

- Added `Table::frozen_columns` to hold leading column positions in place
  while the rest of the table scrolls horizontally.

- Added `Component::reveal_through` to distinguish overlapping children
  during scroll reveal. Existing `Component::reveal` implementations still run
  through its default.

- Added `Table::enter_advance` and `EnterAdvance` to continue editing in
  the same column or in Tab order after Enter. Staying in place is the default.
- Added `set_row_markers` on `ListController`, `TableController` and
  `TreeController` for theme-colored stripes keyed independently of selection.

- Added `scroll_position` and `set_follow_end` to `ListController`,
  `TableController` and `TreeController`. `ListScroll` reports the viewport,
  range, offset and `ListFollow` state. Following pauses when you scroll away
  and resumes when you return to the end.

- Added `on_row_press` to `VirtualList`, `Tree` and `Table` for repeated primary
  presses on a row, independent of selection changes and Enter.
- Added `Icon::MatchCase` and `Icon::WholeWord` for search options.
- Added `on_range_request` to `IntegerInput`, `DecimalInput`, `InlineInteger`
  and `InlineDecimal`. A parameter host can widen the specification for
  typed input. Local signals return `NumberInputError::ParameterRequired`.

- Added `NumberFormat::display_text` to reuse a numeric control's display
  text and dynamic unit in application text.

- Added a gallery comparison of wheel steps per event and per 40 logical pixels.

- Added `Gauge` in extras for latest samples, colored bands, reference marks,
  a second series and optional quiet deadlines.

- `DragTooltip::new` and `RangeSlider::new` accept any `StateOwner`, including
  update and event contexts.

- Added `RangeSlider` and `SliderRange` in extras for two handles and
  whole-interval dragging on continuous and stepped scales.
  `RangeSlider::format` customizes preview and semantic text.
  `SliderRange::with_endpoints` validates a new pair on the existing scale.

- Added `Knob::working_range` to highlight a preferred interval on the full dial.

- Added `Badged` for bound status dots in a reserved margin around a control.

- Added `DragFaceState::effective_position`, `Knob::show_effective` and
  `Fader::show_effective` for optional read-only indicators.

- Added `Knob::markers` for fixed reference ticks on each dial variant.

- Added `DragTooltip` for immediate values at a fixed point or beside a
  captured pointer. Try **Fixed tip** in the gallery's Direct manipulation page.

- Added `DataSource` for sharing records across lists, grids, tables, trees,
  choices, quick picks and properties. Views support sorting, filtering,
  text search, grouping and key lookup. `DataTreeError` reports invalid trees.
  **Breaking** for users of the earlier adapters. Replace `ListRows::new`
  and `TableRows::new` with `DataSource::new(items).list_rows(key, build)`
  and `.table_rows(key, build)`. These return the source directly.
  Use `DataSource::from_owner` for shared documents and configure
  `search_text` for lists and trees or `cell_text` for tables before projection.
- Added `SortDirection::sorted_by`, `SortDirection::apply` and
  `SortDirection::reversed` for ordering data across views. `TableSort::apply`
  applies the column direction to a comparison.

- Added `CursorIcon::ResizeAntiDiagonal` and `ResizeHandle::cursor_icon`.
  The gallery and diagram editor now show the matching resize cursor at
  every corner and edge.

- The new tone curve example shows draggable control points, snapping
  and a live readout. The diagram editor now supports resizing, centre
  alignment with Alt, group alignment and scrolling at the canvas edges.
  The interval editor adds selection across rows, rulers with selection
  marks and draggable time overviews. Try the gallery’s Direct manipulation
  page for floating drag values, alignment, spacing and overview navigation.

- Added `ResizeHandle` for picking and resizing rectangles, `SnapGuides`
  for aligning points and `EdgeScroll` for scrolling during captured drags.

- Added `DragTracker` and `DragStep` to distinguish a click from a captured
  drag using the window-space threshold even inside a zoomed component.

- Added `Rect::intersects` and `contains_rect` for selection, and
  `Point::project_onto_segment` and `project_onto_polyline` returning a
  `Projection` for picking links and measuring distance along a line.

- Added `InlineToggle::controlled` for toolbar toggles whose value the
  application owns. Each activation proposes a change. Only a new description
  changes the displayed value.

- Added `Driver::pointer`, `click_at`, `drag` and `begin_drag` for pointer
  input at window points in a headless test. `begin_drag` returns a
  `testing::PointerDrag` with `move_to`, `release` and `cancel`; dropping it
  leaves no button held. They replace pairs of `Runtime::pointer_input` and
  `flush`, which remain for input that must not settle.
- Added `Rect::center`, `inset`, `offset`, `from_corners` and `union`, and
  `Point::offset` and `distance`.

- The diagram editor, live mixer, log explorer and inventory examples moved
  from the `pert-ui` package to their own packages in `examples/`, beside the
  text and interval editors, and no longer ship with the library. They open
  their window by default: replace `cargo run -p pert-ui --example live_mixer
  -- --window` with `cargo run -p pert-ui-example-live-mixer`, and add
  `-- --headless` for the session that used to be the default.

- Added `DocumentController` and `Document::controller`, which select and
  reveal a byte range in a mounted document, for Find Next and Go to Line. A
  request for a replaced document is refused.
- Added `line_numbers` and `highlight_caret_line` to `Document` and
  `DocumentLayout`, both off by default. The text editor example shows line
  numbers and has Find and Go to line.
- Added `MeasureContext::font`, the font a text style resolves to, for
  components that keep measurements of their own across layout passes.
- `Document` and `DocumentLayout` discard the heights of rows outside the view
  on every change of the default font, and line numbers and text counters have
  room for the widest digit in fonts whose digits differ in width.
- A `Document` near its end keeps its place when the width or the font changes,
  and dragging its scrollbar thumb to the end of the track reaches the end of
  the document and loses its highlight on release. In a narrow view the line
  number margin is left out where the numbers do not fit.

- Added the `layout_checks` example and a testing guide section on what is in
  view and which component receives a press, with helpers an application's
  tests can copy for cancelled drags, alignment, painted parts, cut-off text,
  comparing inspections and images, and replaying input.

- Added `PartTooltip<K>` for individual parts painted by one component.
  `Tooltip` and `PartTooltip` accept optional `shadow` and `shadow_role`
  builders. Outer shadows can extend up to the anchor.

- Added the `examples/interval-editor` application: a custom component that
  arranges patterns on lanes and edits the notes inside them, with playback,
  velocity, help for painted parts, and depth and light mixed from the theme,
  which a host can copy. Lanes and zoomed notes scroll smoothly together
  at independent scales during playback. Lane buttons select matching patterns
  and scroll with the grid. `ScrollArea::show_scrollbars(false)` hides the duplicate
  overlay on a synchronized viewport.
- The text editor example is drawn by the GPU instead of the CPU renderer.
- `ToolWindow::actions` now uses `Element::workspace_collision_slot` to
  distinguish header controls from body controls at the same workspace
  path. Existing unique revision-2 addresses stay unchanged.
- Tool window inspection now exposes a `panels` object keyed by the exact
  tool keys, including commas and colons. Repeated layout and visibility
  checks reuse static edge keys.
- The headless log explorer bounds its follow workload so a slow flush
  can finish while retaining a separate full-mailbox check.

- Pointer, drag and key input now observe pending derived permissions before dispatch.
- Added `ScrollArea::{horizontal_position, vertical_position}` for application
  scrolling and shared axes, plus `ScrollbarMetrics`, `ScrollbarGeometry`
  and `ScrollbarGrab` for custom viewports with double-precision offsets.
- Added `AxisMapping::{tick_step_from, ticks_from}` for custom ruler steps,
  `Icon::{First, Previous, Next, Last}`, and `Transition` with `Easing`
  for scalar animation that respects reduced motion.
- Added `Painter::inner_shadow_shape`, `ShadowCaster::InnerShape` and
  `ShadowCaster::inner_shape`, with `PreparedShadow::{inner, receiver}` for
  renderers. The gallery shadow editor previews inner rims and shows the
  corresponding paint code. The wgpu shadow record grows from 96 to 128 bytes.

- The gallery's Animation pages let you steer Amiga-inspired pixel effects,
  wireframes, scrolling text and particles with the keyboard and mouse.

- Tabs are joined to their content. The strip paints no background or cards:
  the selected title has a `Divider` outline that the baseline leaves open
  beneath it and a `Primary` accent along its upper edge, and the other
  titles are plain text with a hover fill. `Tab` and `TabSelected` no longer
  color a tab strip; they remain the fills of segments, inline toggles and
  tool window stripe buttons.
- Added `ColorRole::SelectionFocused`. Lists, trees, tables and file browsers
  fill their selected rows with it while they have keyboard focus and with
  `Selection` otherwise, and a quick pick's highlighted row uses it. A
  selected active row no longer gets the focus ring; an active row that is
  not selected still does. The new role does not follow `Selection`: a custom
  palette that overrides `Selection` overrides it too.
- The highlighted row of a menu or a choice popup no longer gets a focus
  ring inside its `Primary` fill.
- One `OnSelection` band marks a selected active row in a multiple
  selection and a table's active cell on a selected row, in place of the
  two-band focus ring.
- A double click on an expandable `Tree` row, outside its expander and
  without modifiers, toggles the node when its second press is released in
  place; the first press still selects the row.
- Added `SubmenuOpening` with `Menu::submenu_opening`,
  `ContextMenu::submenu_opening` and `MenuBar::submenu_opening`. Submenus now
  open when the pointer rests on their row for
  `SubmenuOpening::HOVER_DELAY` (250 ms) and close when it rests on another
  row; `SubmenuOpening::Click` keeps the earlier behavior, where only a click
  or a key opens them.

- Split `pert-ui-scene` and `pert-ui-widgets` out of `pert-ui-runtime`.
  Application imports from the `pert-ui` facade are unchanged.
  - **Breaking (sub-crate consumers):** direct consumers of `pert-ui-runtime`
    now import display-list, geometry, vector, image/glyph resource, render
    limit and frame types from `pert-ui-scene` and built-in widgets from
    `pert-ui-widgets`. `pert-ui-cpu` and `pert-ui-wgpu` now depend only on
    `pert-ui-scene`; `CpuRenderError::Drawing` and `WgpuRenderError::Drawing`
    hold `SceneError`, and `CpuRenderer` converts errors to
    `CaptureRenderError` via `CaptureHost`.
  - Added public runtime extension points on `pert-ui-runtime` (also exposed
    through `pert-ui`): `Component::collection_extent`, `WeakWidgetId`,
    `WidgetId::{is_visible, downgrade}`, `ReceiptStatus`,
    `EventContext::owns_signal`, `Signal::publish_lifecycle`,
    `ReadSignal::{ui_settings, check_writable, revision}`,
    `UiSettings::{current_strings, library_text, string_binding}`,
    `Element::{with_label_leading, map_children, from_each_item}`,
    `Painter::{focus_contrast, clip_rect}`,
    `RichText::{is_empty, push_rich, as_plain}`,
    `TextLayout::{advance_width, blank_advance}`, `TextSelection::snapped`,
    `SemanticItem::take_local`, `NativeWindowId::opening_title`,
    `TextSource::{initial_content, from_role_initial}`, `Spacing::resolve`,
    `RequestTracker::advance_generation`, and `FrameError`/`SceneError` in
    `testing`.
- Workspace development builds now use `debug = "line-tables-only"` with
  optimized dependencies (`dev-full` keeps full debug info) and
  `default-members` scoped to the library crates for faster iteration.

- Added `Runtime::replace_root` to replace an attached root after validating
  its identity and the new tree. `RuntimeError::NotReplaceableRoot` reports
  an ineligible target.
- Added `ToolWindowLayout::{center_min_width, center_min_height, group_split,
  top_stripe_content, bottom_stripe_content}` and
  `ToolWindowController::expanded_binding`.
  - Opposing docked edges compute default quarter-shares against the full
    post-stripe axis, share constrained budgets fairly without starving either
    side or moving the opposite panel during an active divider drag, yield
    preferred extents down to 64 logical pixels to protect configured or hard
    center minimums (yielding the center down to the baseline floor only under
    severe constraint), and preserve stored preferences across temporary
    shrinks.
  - Docked and overlay panel headers paint with `ColorRole::SurfaceContainer`
    (`OnSurfaceContainer`), drop `actions` before shrinking the title below a
    readable width, recompute icon visibility after dropping actions, and
    compute header height from shown controls only.
  - Horizontal stripe content sits vertically centered in the gap between start
    and end button groups without inflating stripe height, addressed under the
    reserved `stripe-top` / `stripe-bottom` workspace segments. Stripes whose
    buttons deny toggling remain keyboard-focusable when an options menu is
    allowed.
  - Fixed uncommitted divider, split and floating drag previews leaking into
    workspace capture; held divider retargeting across panel replacement or
    docked/overlay layer changes; stale armed stripe presses, drag payloads and
    native detach receipts after same-key recreation; no-op `reorder` shifting
    persisted order; revoked toggle permission remaining armed; stale geometry
    in restore notifications; armed stripe presses dropped on redescription;
    and detached-panel return failures (`WindowRequestFull`, `Failed`,
    `CloseRejected`) leaving the model out of sync with the open window.
- Closing or explicitly re-docking a detached tool panel now returns it to its
  layout even when its owner or destination window is hidden. Custom parents
  can opt in with `Component::accepts_hidden_redock`.
- F10 reaches a visible menu bar before the first focus through native
  command routing and `Driver::key`.

- Breaking change in `pert-ui-extras` only. Replace `document,serde` with
  `document-serde` for document controls and string serialization. Remove
  standalone `serde` from feature lists. It provided no API on its own.

- A bound `TextArea` now reports `TextEditError::PreparationLimit` through
  `on_binding_refusal` when its text cannot fit the layout limits. It retains
  the last displayable value and retries on layout changes.

- Added `ParagraphDirection`, `ParagraphLayout`, `CaretAffinity`,
  `TextSelection::affinity`, `TextSelection::anchor_affinity`,
  `ParagraphLayout::selection_with_affinity`, `MeasureContext::paragraph`,
  `EventContext::paragraph` and `TextClipboardMenu` for custom text surfaces.
- Added the optional `document` feature to `pert-ui-extras` with
  `TextDocument`, `TextDocumentError`, `DocumentRevision`, `TextChange`,
  `ChangeKind`, `DocumentSource`, `DocumentLayout`, `DocumentSelection` and
  `Document`. Use `Document::view` for reading or `Document::edit` for writing.
  `Document::on_selection_change` reports the settled selection and its
  origin in either mode, as shown by the standalone text editor.

- Added `Fader` and `FaderOrigin` in `pert-ui-extras` for vertical relative
  dragging with reference marks and an optional readout above the handle.
  Custom faces can use `DragFace::rectangular_height`, `DragFace::readout_above`
  and the `editable` and `dragging` fields of `DragFaceState`.
  Shift now leaves stepped integer drag sensitivity unchanged.

- **Breaking:** add `pert-ui-extras` and import `Knob`, `KnobVariant` and
  `ArcOrigin` from `pert_ui_extras`. Replace `KnobValue` with `pert_ui::DragValue`.
  Replace global `MetricRole::KnobDiameter`, `KnobStroke` and `KnobTravel`
  overrides with `Knob::diameter`, `stroke` and `travel` on each dial.
- Added `DragControl`, `DragFace`, `DragFaceState` and `MeasureContext::density`
  for custom controls that share the slider edit protocol.

- Labels with leading or trailing icon slots now fit plain text between the
  icons in both ellipsis modes, including file names and errors in the file
  browser. Empty required fields keep their length counters muted.
- `TextStyle::metric` exposes the theme size role for custom widgets.
- Faint blurred shadows fade more smoothly over dark backgrounds. Renderers
  consuming prepared display lists must handle `MaskBlend::Squared` by
  squaring the filtered sample before blending.

- The gallery's pages show and explain more by picture:
  - Example stages are framed and as wide as their card, workbench
    previews sit on a dot grid, and the gallery's own "How it works" and
    "Code" disclosures are muted so they read as gallery chrome.
  - Pages lead with what they teach and show states side by side: field
    statuses, number entry, parameter families, progress statuses, the
    four gradient samples, named vector shapes, image fits on a test card
    and a ladder of the text styles.
  - The theme editor shows its seeds as swatches, each palette fill with
    "Aa" in its text color, the live sample beside the fill and icon roles
    as tiles.
  - Setting switches such as text rendering, the debug overlay and the
    control matrix's theme and density follow the Settings menu, and
    readouts are plain sentences.
  - The screenshots and tours under `docs/screenshots` show the reworked
    pages.
- Shadows can be cast by text, paths and coverage masks as well as boxes,
  with the same offset, blur radius and spread:
  - Breaking: `BoxShadow` is now `Shadow`; rename it where it is used.
  - Breaking: `DrawCommand::DrawShadow` holds a `caster: ShadowCaster` in
    place of `rect` and `shape`; a box shadow is
    `ShadowCaster::Shape { rect, shape }`.
  - Added `ShadowCaster` (`Shape`, `Mask`, `Vector`),
    `Painter::{shadow_mask, shadow_mask_turned, shadow_path}`,
    `TextLayout::{paint_shadow, paint_shadow_turned}` and
    `Label::{shadow, shadow_role}`, and `ShadowCaster` and `VectorStyle` in
    `pert_ui::component`.
  - Text, path and mask shadows are derived once from their coverage and
    drawn as masks by both renderers; a spread is Euclidean, so it rounds
    the corners a box shadow keeps square. A label whose text is cut at its
    edge clips its shadow with it.
  - The gallery's Vector shapes page shows soft and hard text shadows, glows
    and outlines and shadowed paths, and its new Shadow editor tries one
    shadow on text, a box or a path with sliders and shows the code.
- A stroke's sharp miter joins, and those of hairlines, are no longer left
  out where a clip holds only their tips.
- The file browser's entry list has name, size and modified columns, sorted
  by pressing their titles (file dialog plan, slice 5):
  - Added `DirectoryEntry::{with_size, with_modified, size, modified}`;
    `list_directory` fills them from the entry's own metadata, not a link
    target's.
  - Added `EntryColumn`, `EntrySort`, `FileBrowserController::sort` and
    `FileBrowserController::{set_time_format, clear_time_format}`, with
    `FileDialogController::{set_time_format, clear_time_format}` for the
    dialog's list (times show as UTC `YYYY-MM-DD HH:MM` until an application
    installs its own format). The titles are a Tab stop: Left and Right pick
    a title, Enter or Space sorts.
  - Added `StringRole::{FileBrowserNameColumn, FileBrowserSizeColumn,
    FileBrowserModifiedColumn}`.
  - Added `FileDialogMemory::last_sort`; a session starts with the remembered
    sort and writes it when the user changed it. The memory document is
    schema version 2; version 1 documents are still read.
  - Breaking: `FileBrowser`'s list moved from `layout/panes/entries` to
    `layout/panes/files/entries`, beside the new `columns` titles; address it
    by the new path, or find it by its `entries` key.
- On Windows and macOS, a file dialog's save name no longer matches a listed
  file whose name is not valid Unicode by its lossy display form, which asked
  to replace that other file.
- A GPU capture reads back exactly its pixels where the adapter copies
  unpadded rows (`wgpu`'s `UNRESTRICTED_BYTES_PER_ROW`), instead of padding
  each row to 256 bytes.
- Glyph hinting uses `skrifa` 0.50's `ScalerFont`, opening each font once and
  keeping its autohinter data for every size. The hinting each font gets is
  unchanged, except that a TrueType font needing its instructions for correct
  contours now runs them as such, as FreeType does.
- Updated workspace dependencies to their latest stable releases (`wgpu` 31.0.1,
  `skrifa` 0.50.0, `resvg` 0.51.0, `serde` 1.0.230, `serde_json` 1.0.157,
  `unicode-segmentation` 1.14.0, `pollster` 1.0.3, `loom` 0.7.3, `trybuild`
  1.0.126, and transitive patches), adapting internal `pert-ui-wgpu` and
  `svg_images` calls to `wgpu` 31 and `resvg` 0.51.
- Added isolated group opacity and paint-only shaped clipping in both the CPU
  and wgpu renderers:
  - Added `Opacity`, `OpacityError` (converted into `RuntimeError::Opacity` /
    `AppError`), and `LayerClip` (round, cut, and per-corner mixed clip
    silhouettes with optional inward border inset), plus `Corner`,
    `CornerPosition`, `Opacity`, and `Shape` in `pert_ui::prelude` and
    `LayerClip` and `Opacity` in `pert_ui::component`.
  - Added `DrawCommand::PushLayer` / `DrawCommand::PopLayer`,
    `DisplayList::MAX_LAYER_DEPTH` (`16`), `DrawError::InvalidLayer`,
    `LimitError::{LayerDepth, LayerBudget, LayerRecords}`, and
    `pert_ui_wgpu::Renderer::LAYER_BUDGET` (`256 MiB`).
  - Added `Painter::{with_shape_clip, with_opacity, clip_children_shape}`,
    `Component::opacity`, and `Container::{clip_shape, opacity, opacity_signal}`
    with sound physical-pixel corner-elision and adjacent opacity+clip merging
    during scene composition.
  - Built-in bordered `Container`, decorated `FloatingWindow` (including its
    hovered title overlay), and floating `ToolWindows` frames now clip
    non-surface children to their rounded corners by default (inset by
    `BorderWidth`, elided whenever children stay clear of corners; pass
    `Container::clip_shape(Shape::RECTANGLE)` for a square frame and
    rectangular child clip).
  - `DragPreview` now defaults to `DragPreview::DEFAULT_OPACITY` (`0.85`) as an
    isolated group, overridable with `DragPreview::opacity`.
  - Added `BoxModelInspection::opacity` (reported at `Detail::Full` when a
    component is not opaque), bumping `InspectionSnapshot::SCHEMA_VERSION` from
    `25` to `26`.
  - Added band-striped CPU layer execution (`pert-ui-cpu`) and depth-stratified
    non-PoT sRGB layer atlas compositing (`pert-ui-wgpu`) with frame-anchored
    gradient evaluation and Bayer dithering inside shifted layers; scenes without
    layers keep the single-pass fast path with zero layer allocations.
- Completed gradient painting across geometry and primitives in both the CPU
  and wgpu renderers:
  - Added angular sweep gradients via `Gradient::sweep`, `GradientGeometry`
    (`Linear`, `Radial`, `Sweep`), and `PaintInspection::Sweep` (bumping
    `InspectionSnapshot::SCHEMA_VERSION` from `24` to `25`).
  - Breaking: `Gradient::geometry` now returns `GradientGeometry` instead of
    `[f64; 4]` (and `Gradient::inner` is removed; match
    `GradientGeometry::Radial { inner, .. }`); `GradientMapping::axis` is
    replaced by `GradientMapping::parameters() -> [f32; 4]`.
  - `Painter::draw_mask`, `draw_mask_turned`, `draw_mask_blended`,
    `fill_path`, `stroke_path`, `stroke_polyline`, `fill_ellipse`,
    `stroke_ellipse`, `stroke_arc`, and `fill_triangle` now accept
    `impl Into<Paint>` (linear, radial, or sweep gradients in addition to solid
    `Color`).
  - Breaking: `DrawCommand::DrawMask` and `DrawCommand::DrawVector` carry
    `paint: RecordedPaint` instead of `color: Color` (replace `color` with
    `paint` in matches on those commands).
  - `ColorPicker`'s alpha strip now paints directly with a linear-light
    `Gradient::linear` instead of rasterizing and uploading an alpha strip
    image on color changes.
- The focus ring has two bands: `FocusRing` at the edge and one logical pixel
  of `FocusRingContrast` inside it, so it shows on a fill of either color.
  `Painter::focus_ring` is public for custom widgets; added
  `Painter::FOCUS_CONTRAST_WIDTH`, `ShapeStyle::inset` and
  `ShapeGeometry::InsetRect` (a new variant for exhaustive matches in a
  custom renderer).
- `Checkbox`, `Toggle`, `RadioGroup`, `SegmentedControl`, `Select`,
  `InlineChoice`, `InlineSelect`, `InlineToggle` and `MultiSelect` gained
  `read_only()` and `editable(Permission)`: a read-only control stays
  focusable at full contrast and refuses edits, as with a read-only
  parameter. A read-only `MultiSelect` still opens for reading.
- A dropdown whose value becomes read-only while its list is open keeps the
  list open; it used to close. The list reports `read_only` and offers only
  dismissal.
- The light palette's `SurfaceHover` is darker, so a hover fill shows on a
  `SurfaceContainer` surface such as a floating window's title.
- A gradient's hard stop lands on the same side of a pixel center in both
  renderers; a GPU could differ by a whole color at an exact tie.
- A step button of an inline number row pressed in text mode saves the draft
  and steps from it; the press used to do nothing.
- The gallery's window opens at 1280 × 800 logical pixels, so a page shows at
  its full width beside the page list.
- An open menu or context menu whose rows are all disabled by live permissions
  now takes focus and stays open until dismissed, instead of closing on the
  first pointer move.
- Paired foregrounds and contrast across built-in controls: `FloatingWindow`
  titles follow `ColorRole::OnSurfaceContainer` instead of `OnButton`; hovered
  clear, password-reveal, search-clear and inline stepper icons use `OnButton`
  over `ButtonHover`; an empty `MultiSelect` trigger paints its placeholder in
  the frame's paired foreground (`OnButton` when focusable); and light-mode
  `ScrollbarThumb` / `ScrollbarThumbHover` are darker for legibility and 3:1
  hover contrast over white surfaces.
- `Popover`, `Dialog`, `AlertDialog`, `Menu`, `ContextMenu`, `ToastHost`,
  `Banner`, `QuickPick`, `CommandPalette`, `Select`, `InlineSelect`,
  `MultiSelect`, `Checkbox` and `Toggle` report or forward hard size minimums
  through `measure_limits`; narrow `Button`, `Select`, `MultiSelect`,
  `Checkbox`, `Toggle` and `RadioGroup` captions clip horizontally within their
  padding (with both `Select` and `MultiSelect` keeping their trailing chevron
  visible); `Container` clamps child placement when narrower than twice its
  padding; and IME composition underlines snap through `Painter::fill_line`.
- Added the gallery's **Control matrix** page (`--page matrix`) comparing
  controls side by side on one row, across default/read-only/disabled states,
  narrow widths, densities and themes.
- Exposed shared control, activation, panel and baseline primitives for custom
  components: `ControlState`, `Painter::control_frame`, `Painter::field_frame`,
  `ActivationState`, `TextLayout::first_line_box`, `TextLayout::first_baseline`,
  `BoxShadow::POPUP`, `BoxShadow::DIALOG`, `Container::transient_panel` and
  `Container::help_panel` (with `ControlState` and `ActivationState` in
  `pert_ui::component`).
- Added `ValidationSeverity` (`Advisory`, `Error`), `ValidationCode::severity`,
  `ValidationIssue::severity`, `ValidationReport::errors`/`advisories`/`has_errors`,
  and two advisory development-validation codes:
  `ValidationCode::MissingSemanticRole` and `ValidationCode::SmallHitArea`.
  `ValidationReport::issues` includes both errors and advisories (use
  `has_errors()` or `errors()` to filter errors only); advisory-only overlay
  markers paint in amber and log with `[pert-ui validation ADVISORY ...]`.
  `InspectionSnapshot::SCHEMA_VERSION` bumped from `23` to `24` (schema 23
  snapshots and query results are rejected).
- Narrow menu rows clip long labels before the shortcut column; narrow inline
  number steppers keep their minus/plus buttons disjoint inside padding;
  tool-window dividers share `SplitPane`'s pixel-grid-aligned grip; and
  `MultiSelect` and `QuickPick` popups use `MetricRole::ControlHeight`
  virtualization estimates and `ControlBox` row heights so raised `BodySize`
  metrics do not clip popup rows.
- **Breaking:** `DrawCommand::DrawMask` gained a `blend: MaskBlend` field; add
  `blend: MaskBlend::Linear` (or `..` when ignoring it) in custom display-list
  match arms.
- Improved text sharpness across both `pert-ui-wgpu` and `pert-ui-cpu`:
  - Enabled `skrifa`'s smooth grayscale autohinter (`SmoothMode::Normal`,
    `preserve_linear_metrics: true`) for unhinted TrueType fonts lacking `fpgm`
    and `cvt ` tables (including the bundled Noto Sans and Noto Sans Mono
    variable fonts), snapping horizontal stems vertically while keeping linear
    horizontal advances.
  - Made `TextRenderingMode::PhaseLine` the default, using quarter-pixel
    horizontal phasing with whole-physical-pixel vertical snapping (4 phases
    instead of 16), whole-pixel vertical snapping in `LineMask` and 1:1 icon
    snapping, whole-physical-pixel rounded multi-line heights, exact `f64`
    pixel-offset placement, rounded integer glyph compositing, and LRU eviction
    in the phase glyph and line caches.
  - Added `MaskBlend` (`Linear`, `Text`), `MaskBlend::contrast_factor`,
    `MaskBlend::apply_contrast`, `MaskBlend::adjust_coverage`, and
    `Painter::draw_mask_blended` with shared foreground-luminance contrast
    compensation (`text_masks.wgsl` and `pert-ui-cpu`) for text and icon masks.
- Added analytic outer box shadows: `BoxShadow`, `Painter::shadow_shape`,
  `Container::shadow`, `Container::shadow_role`, `DrawCommand::DrawShadow`,
  `PreparedShadow`, `ShadowParameters`, `LimitError::ShadowRecords` and
  `ColorRole::Shadow`. Shadows are evaluated analytically per pixel by both
  `pert-ui-wgpu` (dedicated `shadows.wgsl` pipeline) and `pert-ui-cpu` without
  blur passes or cached masks, extend up to the recording component's ancestor
  clip, and default onto built-in elevated surfaces (popovers, menus, selects,
  dialogs, toasts, decorated floating windows and floating tool-window frames);
  set `ColorRole::Shadow` to a transparent color to disable built-in shadows.
- Escape in a tool window shown in its own native window is no longer taken
  by its panel; it used to move focus unseen in the layout's window.
- The layout guide has a Tool windows chapter with a complete example.
- `ToolWindowController` sets and reads geometry: `set_extent`,
  `reset_extent`, `extent`, `set_floating_frame`, `reset_floating_frame`,
  `floating_frame`, `set_group_split`, `reset_group_split` and `group_split`.
  A call ends a resize or move the user holds on what it writes and wins. An
  edge now holds a stripe while a tool window is described on it, so
  `ToolWindowLayout::edge` is needed only for `EdgeMode::Panels`, an edge
  that starts empty, or to keep one. **Breaking:** an undeclared edge with a
  described tool window is no longer `LayoutError::UnavailableEdge`; set
  `EdgeMode::None` to refuse it. `ToolWindowController::set_names` is
  `set_show_names` and `names` is `shows_names`.
- Floating tool windows no longer open on top of each other: default frames
  cascade. A floating frame is rounded and painted as a `FloatingWindow`,
  its header in `PaintRole::FloatingTitle` with `FloatingTitleHover` under
  the pointer, and its resize grip shows a hover fill.
- A tool window's stripe button has a context menu with the options of its
  panel header's menu (secondary press, the context-menu key or Shift+F10),
  so a collapsed tool window can be moved, floated or detached. The Move
  rows are reworded and follow the stripe's direction: "Left edge" and so
  on for edges, "Top of stripe"/"Bottom of stripe" or "Left end of
  stripe"/"Right end of stripe" for groups, "Up"/"Down" or "Left"/"Right"
  for order. **Breaking:** `StringRole::ToolWindowMoveStartGroup` and
  `ToolWindowMoveEndGroup` are replaced by `ToolWindowGroupTop`,
  `ToolWindowGroupBottom`, `ToolWindowGroupLeft` and `ToolWindowGroupRight`;
  `ToolWindowMoveEarlier` and `ToolWindowMoveLater` by `ToolWindowReorderUp`,
  `ToolWindowReorderDown`, `ToolWindowReorderLeft` and
  `ToolWindowReorderRight`. A translation supplies both directions.
- Tool window edges gained two boundaries. An overlay panel has a border on
  its inner side that is also its resize handle (`overlay-divider-<edge>`),
  and the overlays of one edge share one extent. Two groups expanded on one
  edge are separated by a divider that moves their split (`split-<edge>`);
  the split persists as the optional workspace field `splits` and is
  reported as the new `ToolWindowChange::group_split`
  (`ToolWindowChange::with_group_split`). Added
  `StringRole::ToolWindowSplitLeft`, `…Right`, `…Top` and `…Bottom`.
  **Breaking:** a tool window may no longer be keyed `overlay-divider-<edge>`
  or `split-<edge>`; rename it.
- Added `ArrangeContext::set_help_anchor`: a component that paints several
  parts and shows tooltip help for one of them anchors the help to that
  part instead of its whole bounds. `InlineChoice` help now appears beside
  the segment it names.
- Tool window stripe buttons that show no name, or a cut one, and a panel's
  hide button are named by tooltip help. The buttons of one stripe are
  equally wide (or tall), names use one text style in both orientations, and
  the expanded and hover fills are inset so the stripe's rule stays visible.
- An icon-only `Button` measures a `ControlHeight` square instead of adding
  the framed horizontal padding to its icon, so toolbars, window frames and
  panel headers give their icon buttons less width; one with a leading or
  trailing icon keeps the padding.
- A tool window panel's header no longer draws its icon under its controls
  when the panel is narrow: it gives up the title, the icon, the actions and
  the options menu in that order and keeps the hide button. Its inspection
  lists the parts shown as `header`.
- A `Select` or `Menu` list longer than it shows now paints the overlay
  scrollbar and its thumb drags; inspection reports `scroll_maximum` beside
  `scroll_offset`. A tool window's options menu puts the edge, group and
  order items in a Move submenu, so its top level shows whole, and marks the
  current one of Dock, Float and Open in window with the exclusive mark.
  Added `StringRole::ToolWindowMove`.
- Fixed `ToolWindowController` changes made outside a flush: a change that
  altered which parts a `ToolWindowLayout` shows, followed by another layout
  pass before the next flush (such as a new window size), made that flush and
  every later one fail with `LayoutError::InvalidChild`. Redescribing a
  mounted layout with a revoked resize or float permission now disables the
  divider and cancels a held resize or frame move.
  `ToolWindowController::shows_names` reads a bound names signal, so it
  returns what `set_show_names` just wrote.
- **Breaking:** removed deprecated `DecimalInput::precision` and
  `InlineDecimal::precision`; replace with `decimal_places`.
- **Breaking:** `FileDialogRequest::start_folder` now returns
  `Result<Self, FileDialogError>` and rejects empty or Windows drive-relative
  paths; propagate the error with `?`.
- **Breaking:** `App::software_rendering` and its `softbuffer` dependency moved
  from the headless `cpu` feature to `desktop-cpu`; enable `desktop-cpu` for
  native software presentation and keep `cpu` for headless rendering and
  captures.
- Added `FontManager::default_font_binding` to observe default-font changes per
  `FontRole`.
- Added `FileBrowserError::InvalidRoot` and `FileDialogError::InvalidRoot` for
  empty or Windows drive-relative root paths, and `StringRole::DragItemCount` /
  `UiMessage::DragItemCount` for localizing multi-item list drag counts.
- Keyboard shortcuts in editors, controls and collections leave modified
  command chords (such as Ctrl+Shift+A/C/V/Y and modified Enter) to command
  bindings while keeping Ctrl+Space for non-contiguous list toggling; macOS
  editors support Cmd+Backspace and Cmd+Delete for logical line deletion.
- Persisted workspace text and `FrameError` deserialization reject unknown
  fields, duplicate entries and malformed values; blank choice groups
  canonicalize to ungrouped.
- Cross-platform, rendering and runtime fixes: Windows NTFS junction
  classification, reserved filename rejection and case-insensitive root
  matching in the file browser and file dialog; consistent fractional-baseline
  glyph rasterization; wgpu surface reconfiguration, gradient reference
  validation (including retained commands) and post-submit stroke-atlas
  marking; `SeriesConsumer::observe` acquire ordering; display-handle-backed
  softbuffer contexts and isolated command backoff in the native host.
- **Breaking:** `Group::titled` and `InlineText::placeholder` take
  `impl Into<TextSource>`, so a title or placeholder can be a binding or a
  `StringRole`; `&str` and `String` still compile, and another `Into<String>`
  value is converted with `String::from` first. The inline placeholder shows
  as plain text.
- Consistency fixes: an empty MultiSelect insets its placeholder like a
  Select caption; AlertDialog buttons end at the trailing edge; the
  MultiSelect popup and toast buttons follow a themed popup or control
  surface, and toast buttons show a pressed state; the light palette's
  `Warning` is readable on neutral surfaces, with a white `OnWarning`; a
  Table's row scrollbar stops short of the corner it shares with the column
  scrollbar; a Field with a long message no longer fails layout; names on a
  vertical tool stripe are inset by `ControlPaddingX`; a Collapsible or
  Accordion header's focus ring is square like its hover fill.
- Added `ControlBox`, `ControlBoxKind` and the sealed `MetricSource`: the
  padding, minimum height and height rule built-in controls size themselves
  with, for custom controls that should line up with them. Controls in a row
  now share one height at every density, scale and zoom; a control grows
  only when its content with the vertical padding exceeds `ControlHeight` by
  more than half of `ControlPaddingY`.
- Added `Painter::fill_line`, which draws a divider or rule in whole physical
  pixels; built-in dividers and rules no longer vanish at fractional scales.
- Added `ColorRole::Selection` and `ColorRole::OnSelection`; selected list
  rows and the QuickPick's active row use them instead of `TabSelected` and
  `Primary`. A custom theme that restyled those rows through the tab or
  accent role sets `Selection`.
- Added `RowHeight`: `VirtualList::new`/`estimated`, `Tree::new`,
  `Table::new`, `FileBrowser::new` and `FileDialog::row_height` take a number
  of logical pixels or a `MetricRole` the rows follow across density changes.
- **Breaking:** removed `FileDialog::DEFAULT_ROW_HEIGHT`; the dialog's rows
  default to `MetricRole::ControlHeight`. Pass `24.0` to
  `FileDialog::row_height` for the earlier height.
- **Breaking:** removed `MeterAxis`; `LevelMeter::orientation` takes
  `Orientation`. `Divider::vertical()` is `Divider::orientation(Orientation::Vertical)`,
  and `Slider::value_style`/`Knob::value_style` are `style`.
- **Breaking:** a control bound to a read-only parameter stays focusable and
  reports `read_only` instead of `disabled`, with its value at full contrast;
  it still refuses every edit. Unavailable and faulted parameters disable the
  control as before. Parameter-bound number inputs are unchanged: they stay
  selectable text and report every refusal as read-only.
- Behavior changes: Split, tool-window and PropertyGrid dividers move 8 px per
  arrow, 1 px with Shift and 32 px with PageUp/PageDown; tool-stripe and
  Accordion arrows wrap; a Tooltip reports its anchor's size limits to
  the enclosing layout; inline choice segments and text InlineToggles use
  half the horizontal padding; `TabGap` is
  4 px at Comfortable density; the text caret no longer fails layout in a
  field narrower than the caret.

- **Breaking:** a `Runtime::mailbox` handler receives the runtime,
  `FnMut(&mut Runtime, T)`, so it can reconcile views and flush; prepend `_,`
  to a handler that does not need it. Mailbox values, and so spawned task
  results, are delivered while every native window is hidden, and an idle
  mailbox schedules no wake.
- **Breaking:** `HostIntegration::service_application` and `service_deadline`
  replace `service_intervals` and `interval_deadline`. A host calls
  `service_application` after it has scheduled its windows; it runs tasks,
  intervals and mailbox deliveries.
- Added `KnobValue`: `Knob::new` takes a `Parameter<f32>` or a stepped
  `Parameter<i64>`. A stepped knob moves through whole values, keeps integers
  exact and reports its inspected `value` as text. `Knob<f32>` keeps
  `decimal_places`.
- Added `Grid::equal` for columns of one shared width,
  `Element::{with_column_span,column_span}`, `MeasureContext::column_span` and
  `LayoutError::SpanTooWide`. Separate grids with the same columns line up.
- Added `Grid::row_gap` and `Grid::column_gap`; `Grid::gap` still sets both.
- **Breaking:** `Grid::equal` takes `impl Into<ColumnMinimum>` for its cell
  minimum: a `Length`, a `u16`, a `MetricRole` or
  `ColumnMinimum::metric_plus(role, length)`, resolved at every layout so the
  columns follow density and metric changes. `Length` arguments still
  compile; replace `48u16.into()` with `48`.
- **Dependencies:** Parley 0.14 (from 0.12) and resvg 0.50 (from 0.48.1).
  Wrapped text gets the right glyphs and kerning at line ends, a line can
  break inside a ligature, and trailing spaces in bidirectional text follow
  the paragraph direction. SVG drawings get resvg's rendering fixes and
  `plus-lighter` blending. `swash` keeps an older copy of `read-fonts` in
  the graph until it updates.
- Added `ChoiceGroup` and `ChoiceOptionGroup`, with `Choice::group` and
  `ChoiceOption::group`: options built in a group keep one flat list, and
  `Select` and `InlineSelect` show a heading before each group and name a
  grouped choice as "Group › Label" when closed. A choice parameter's groups
  come from its specification. `ChoiceOption` serializes an optional `group`.
  **Breaking:** a `ChoiceOption` or choice `ParameterSpec` written in a binary
  (non-self-describing) format by an earlier version no longer reads back;
  write it again with this version. Their documentation now says that a
  binary form reads back only with the version that wrote it.
- PageUp and PageDown in a dropdown or menu list step by the options wholly
  in view, counted in list order with disabled ones, and land on the next
  enabled option at the end of the step. Moving the highlight, painting and
  hit testing no longer slow down with the number of group headings.
- Inspection schema 22 adds `SemanticItem::group`, and schema 23 a `group` on
  `SemanticValue::Choice`, the chosen option's group, so a dropdown's value
  tells "LFO 1 › Out" from "Envelope 1 › Out"; content search matches a
  grouped choice, selected or not, as the dropdown shows it. **Breaking:** a
  pattern that names the fields of `SemanticValue::Choice` without `..` adds
  `group`, and code that builds one, such as a custom component's `inspect`,
  adds `group: None` or the group it shows.
- An open dropdown list reveals a row with as much of its group heading as
  fits, never the heading alone; long headings are clipped clear of the
  scrollbar; an option's inspected rectangle ends at the scrollbar's lane;
  and a narrow dropdown whose caption wraps shows one chevron.
- A dropdown whose new options fail validation keeps reporting the selection
  it shows, and its open list keeps the last valid highlight.
- SVG sources that nest deeper than `svg_images::MAX_NESTING` through
  `<use>` references are rejected as `SvgError::Parse` instead of
  exhausting the stack.
- The gallery shows stepped knobs on Knobs & sliders and equal-column grids
  with spans on Rows, columns & grids.
- The gallery's source listings read the same in a checkout with Windows
  line endings.
- Tooltip help is small and stays clear of its anchor: `TextStyle::Micro` text
  wrapped at a maximum width, shown on one of eight compass sides chosen by
  where the pointer rests over the anchor (north in the middle and for
  keyboard focus), a gap away and never over the anchor, with fallbacks at
  window edges. Any pointer press hides help, and focus a click gave the
  anchor no longer shows it. Ellipsis labels and the inline segment and toggle
  controls follow the same rules. The gallery's Popups & help page lets you
  try the sides, and the surfaces guide shows a custom help owner.
- Added `ColorRole::{Tooltip, OnTooltip, TooltipBorder}`,
  `PaintRole::TooltipBackground` and
  `MetricRole::{TooltipPadding, TooltipGap, TooltipMaxWidth}`. The colors
  follow `Surface`, `OnSurface` and `Divider`, so help looks as before until
  an application overrides them; overriding `PanelBorder` or `PopupBackground`
  no longer changes help.

- Share per-mode `ThemePaint` recipes across control frames and floating headers
  with `ThemeManager::{set_group_paint,group_paint_override,reset_group_paint}`.
  Use `set_paint`, `paint_override` and `reset_paint` for individual `PaintRole`
  exceptions. `PaintGroup`, `ThemeSource`, `ThemeCoord` and `ThemePoint` describe
  membership, colors and placement, the latter made with `ThemeCoord::new` and
  `ThemePoint::{new,fraction}`; `ThemePaint::{solid,linear,radial}`,
  `with_space` and `with_extend` build a recipe and `ThemeSource::{BASE,base_tone}`
  its colors. Invalid tone adjustments return `ThemePaintError`.
  Custom components draw the same treatment with `Painter::resolve_paint`.
  `PaintRole::{base,group}` name a role's palette color and group, and painting
  reports `DrawError::ThemePaint`, converted from `ThemePaintError`.
- Inspection schema 21 replaces RGBA backgrounds and `BorderInspection::color`
  with `PaintInspection` backgrounds and `BorderInspection::paint`. Read gradient
  stops from `InspectedRamp` or uniform channels with `solid_color`. Borrow
  or clone a `BorderInspection` when reading it from a shared snapshot.
- **Fixed:** inspection records and choice options read back from binary formats,
  where reading any number overflowed the stack, and a reported paint keeps a non-finite or
  out-of-range number instead of making the snapshot unreadable.
- **Fixed:** a framed `Group` reports the border it paints, and a toolbar's overflow
  follows `PaintRole::PopupBackground` as other popups do.
- Backend authors replay gradients with `Gradient::prepare_paint` and
  `PreparedPaint`. `Gradient::range_policy` exposes the strict or last-stop
  `GradientRangePolicy`; `geometry` exposes logical placement.

- `ColorPicker`'s channel fields share its width and wrap into two columns or
  one instead of being clipped. Its natural width with text entry is now 280
  logical pixels with alpha and 240 without, at the standard density. It takes
  more of the offered width where that lets a long channel label wrap less.
- The CPU renderer draws frames faster, and the wgpu renderer encodes changed
  scenes faster; pixels are unchanged.

- The gallery groups examples by task. Search by component name, follow related
  examples and open focused pages such as Buttons, Sign-in form and File dialog.
- A searchable page list replaces the gallery's tab strips. Start here leads to
  what you want to build and holds three lessons: composing a view, state, and a
  component of your own. Workbenches change a component's options and show the
  code that builds it, and every example unfolds the source it was built from.
- The Theme editor tab edits the gallery live, with undo and redo. Choose a
  surface or a family, start from a ready-made look, then drag the gradient's
  colors and direction. Colors, measurements and presets are edited in place.
- Editors read a recipe back with `ThemePaint::{geometry,stops,space,extend}`,
  `ThemePaintGeometry`, `ThemeSource::kind`, `ThemeSourceKind`,
  `ThemePoint::{x,y}` and `ThemeCoord::{fraction,offset}`. `ThemePaint::resolve`
  previews one without installing it.
- `Container::background_paint` accepts colors and local gradients. Use
  `Container::background_paint_role` to follow a theme surface.
  `PaintGroup::PanelSurface` shares recipes across `PaintRole::PanelBackground`
  and `PopupBackground`. Editors can enumerate `ColorRole::ALL`, `MetricRole::ALL`
  and `PaintRole::ALL` and observe the active values with `ThemeManager::{palette_binding,metrics_binding}`.

- Numeric controls reset to the exact typed default with Backspace and knobs
  also do so on double-click, including for power and logarithmic mappings.
- Added `Choice::with_description`, `ChoiceOption::with_description` and
  their `description` accessors. Open selects show the highlighted option’s help.
  `SemanticItem::description` exposes the help to inspection readers.

- Added linear and concentric radial `Gradient` paints for rectangular fills,
  shape fills and borders, and `FloatingWindow::title_paint`. `GradientSpace`
  selects interpolation and `GradientExtend` selects behavior beyond the stops.
- Shape styles now accept `Paint`. Clone a reused `ShapeStyle` and construct
  it at runtime. Display-list consumers resolve `RecordedPaint` gradient
  handles (`GradientId`) against the list and prepare a `GradientMapping`
  for their frame. Handle gradient validation and preparation errors.
- A structural composite's element label now names its internal control in
  inspection. File browser rows and breadcrumbs escape hard line breaks in
  file and folder names while keeping the original path for navigation.

- Fixed a one-pixel shift of the decimal point at fractional scale when a
  fixed-width Knob or Slider readout gains a digit.
- Added `KnobVariant` and `Knob::variant` with Bakelite, Orbit and Diode
  faces. Bakelite is the new default. Select Orbit for a continuous arc.
- Added `Knob::value_style`, `Slider::value_style` and `InlineSlider::style`.
  Visible Knob readouts now use 10 logical pixels. Select
  `TextStyle::MonospaceCaption` to restore the former size.
- Added `MetricRole::MicroSize` and `TextSpan::style`. Exhaustive matches on
  `TextStyle` must handle the new `Micro` and `MonospaceMicro` variants.

## 0.3.126 (2026-11-20): New folder in the file dialog

- Added: the file dialog offers New folder when the host can create one.
  `FileDialogController::on_file_operation` installs the handler that takes
  each `FileOperationRequest`; the host answers with `respond` and delivers
  the `FileOperationResponse` with `deliver_operation`, which reports an
  `OperationDelivery`. `FileOperation`, `FileOperationError` and
  `FileOperationErrorKind` describe the operation and its failure, and
  `new_folder_permission` restricts it. After a success the folder is listed
  again and the new folder made active when that listing shows it as a
  folder; a failure is shown in the dialog.
- Added: `FileBrowserController::select_entry`, which makes a shown entry
  active and selected by its path.
- Added: `StringRole` entries for New folder, its name field, its confirm
  caption and its failure message, with `UiMessage::FileDialogCreateFailed`.

## 0.3.125 (2026-11-20): File dialog memory and places

- Added: `FileDialogMemory`, application-owned and shared by any number of
  controllers through `FileDialogController::with_memory`. An accepted
  session records its folder and file type under the request's context and
  the folder among the recent ones; the next session of that context starts
  there, and a remembered folder that is gone gives way to its nearest
  listable ancestor. `encode` and `decode` store it as a versioned text
  document of its own, with `FileDialogMemoryError`. Unicode paths only;
  `FileDialogSelection::folder_remembered` says whether the folder was kept.
- Added: `FilePlace` and `FileDialogController::places`, folders the
  application offers beside the browser, where the dialog also lists the
  memory's recent folders. `FileDialogError::InvalidPlace`.
- Added: `StringRole::FileDialogPlaces` and `StringRole::FileDialogRecent`.
- Changed: `FileDialogRequest::context` now selects what a controller with a
  memory remembers; without a memory nothing changes.

## 0.3.124 (2026-11-20): File dialog review repairs

- Fixed: a save dialog could accept a suggested or listed name its name field
  refused to show, such as one with a Unicode line separator; such a name is
  now `FileDialogError::InvalidName` as a suggestion and is not copied.
- Fixed: `FileDialog::on_outcome` runs only for a session its dialog owned,
  in the order sessions ended, and also while the dialog is hidden. An
  outcome the application takes first is not reported again.
- Fixed: a name copied from a listed file no longer targets that file again
  after the file left the folder's listing and came back.

## 0.3.123 (2026-11-19): File dialog in the window

- Added: `FileDialog`, a file dialog the library draws over `FileBrowser`,
  with `FileDialogController`, `FileDialogRequest`, `FileDialogMode`,
  `FileFilter`, `FileDialogOutcome`, `FileDialogSelection`,
  `FileDialogFailure`, `FileDialogStatus` and `FileDialogError`. One
  controller opens sessions for one file, several files, a folder or a name
  to save under; `FileDialog::in_window` and `FileDialog::in_view` present it
  inside the owner's window. The outcome stays with the controller until
  `take_outcome`, or `FileDialog::on_outcome` hands it to the application
  when the session ends. A save over a listed file asks first. The host still does
  all file I/O. It makes composing `Dialog` and `FileBrowser` by hand the
  advanced path; nothing is retired.
- Added: `FileBrowserController::new_idle`, which requests nothing until it
  is navigated; `set_entry_predicate` and `clear_entry_predicate`, which hide
  entries of the entry list; `listing` and `shown_entries`, with
  `CurrentListing` and `EntryList`, for the shown folder's state and the
  entries the list shows in display order.
- Added: `ListSelection::set_mode`, which changes the mode for every clone.
- Breaking: `ListSelection::mode` is no longer `const`; call it at run time.
- Added: `StringRole` and `UiMessage` entries for the file dialog's texts.
- Fixed: a second `Dialog` mounted on a `DialogController` another mount
  owns no longer ends that owner's open session when it is hidden or removed.
- Fixed: a `Dialog` described with another controller whose session is
  already open admits that session with the new description's modality
  instead of keeping the replaced session's.
- `Dialog` documents that its `dialog` segment is part of the workspace path
  of content with workspace state.
- `FileBrowserController::selected_paths` documents that its order is the
  row keys', not display order.

## 0.3.122 (2026-11-19): Scrim role, fills on the frame's pixels, editor limits

- Added: `ColorRole::Scrim`, the veil a modal `Dialog` and a modal quick
  pick draw over the content they block. It is translucent black in both
  built-in modes, as the literal it replaces was, keeps its value under seed
  colors and can be overridden per mode.
- Changed: `VectorRasterizer` rasterizes a fill at its displayed size on the
  frame's own pixels, whatever its position within one, and places the mask
  on whole pixels with one texel each. A fill edge near a pixel center no
  longer gives a pixel that one renderer covers and the other leaves. A fill
  that moves by a fraction of a pixel is rasterized again; a move by whole
  pixels, and coverage a magnifying view holds below the displayed size,
  keep their reuse.
- Changed: text a user types, pastes or composes into `TextField`,
  `TextArea` and the editors built on them is refused without an error when
  the result would exceed a `TextLimit` preparation limit, as an edit past
  the byte limit is. `Runtime::text_input` returned `TextError::TooLarge`
  for it before. A replacement the application makes still reports the
  error.
- The editors' documentation now states that their text must fit one text
  preparation at the editor's width and scale, that `check` cannot see
  those limits, and that a bound value beyond them fails the next flush or
  paint that prepares it with `TextError::TooLarge` instead of being
  refused by the field.
- `CpuRenderer` prepares each shape once per frame instead of twice.
- Fixed: a triangle whose edge covers the first pixel of its clip was
  dropped in a viewport whose frame extent saturates.

## 0.3.121 (2026-11-16): Fallback stroke masks from the reference

`VectorRasterizer::prepare` and `DisplayList::rasterized` sample a stroke's
mask from `PreparedStroke`, the coverage pert-ui's renderers draw, rounded
to eight bits with one texel per pixel of the frame the viewport maps to.
A renderer that draws these masks now matches the built-in renderers'
strokes instead of drawing area-sampled edges. The outlining stroker and
the direct union coverage are removed.

- Breaking: `VectorRasterizer::MAX_STROKE_EDGES` is removed. A stroke has
  the budgets of `PreparedStroke::new` instead (`MAX_SEGMENTS`,
  `MAX_TILE_REFERENCES`, `MAX_TILE_SEGMENTS`); `MAX_COVERAGE_WORK` bounds
  fills only.
- A stroke mask covers the stroke's span on the frame, transparent margins
  included, and carries no clip of its own, the span being cut to it
  already, except in a frame beyond 16 384 pixels per axis, where it keeps
  the command's clip.
  It is prepared at the displayed size without the eight-pixel cap of a
  magnifying view, and it is prepared again when the stroke moves or the
  window is resized; fills keep their reuse.
- A stroke whose span exceeds 65 536 pixels, which needs a frame that
  large, is refused with `StrokePrepareError::OutOfRange`, as the renderers
  refuse it. A long trace that exceeded the coverage budget but fits the
  stroke budgets is now accepted. A stroke in a viewport whose frame has no
  pixels is skipped.

## 0.3.120 (2026-11-16): Shape interiors through the fill pipeline

The wgpu renderer draws a rectangle's uniform interior of 4096 pixels or
more as a quad of one color through its fill pipeline instead of the shape
shader, and a smaller rectangle as one shape over its span, which removes
most of the GPU time phase 1 added to pages with large panels.

## 0.3.119 (2026-11-16): Shape failures keep their typed cause in `App`

A shape the renderer cannot prepare, because its geometry lies beyond the
range a renderer evaluates, is now `AppError::Shape` holding the
`ShapePrepareError`, a component failure that goes through `App::on_error`
like `AppError::Drawing`. It was `AppError::Graphics` text, which ended the
application. `WindowError::Shape` lets a host that draws moved content
before completing a presentation request report the same cause.

Added: `AppError::Shape`, `WindowError::Shape`.

## 0.3.118 (2026-11-13): Faster stroke coverage in the CPU renderer

`PreparedStroke::for_each_covered` visits the pixels a stroke covers with
their coverage, evaluating each segment only where it can reach, and the
CPU renderer draws strokes from it. Against the masks of 0.3.112 it renders
strokes 3 to 37 times faster in the measured workloads: a changing
800-point trace in 0.6 ms instead of 5.4, a diagram's sixty edges in 1.9 ms
instead of 49, and sixty unchanged ellipse outlines in 1.1 ms instead of
4.5 (`docs/verification.md`, CPU rendering cost).

Added: `PreparedStroke::for_each_covered`.

## 0.3.117 (2026-11-13): Strokes with curves covered by the renderers

A stroke whose path has curves is covered by both renderers as a stroke of
straight segments is since 0.3.115, from its distance, with its curves
flattened to chords within 0.2 physical pixels at the displayed size; no
mask is built for any stroke. `PreparedStroke::accepts` is true for every
stroke, so `VectorRasterizer::prepare_fills` leaves them all in the scene
and makes masks of fills only. As in the mask coverage, a join inside a
flattened curve is round whatever the style, and a cap or a join where a
curve ends follows the curve's tangent. A stroke that misses the frame or
its clip is skipped before its curves are flattened.

Added: `PreparedStroke::MAX_SEGMENTS`. A stroke that keeps more segments
after flattening and clipping is refused with `DrawError::TooComplex`;
flattening itself keeps `VectorRasterizer::MAX_FLATTENED_POINTS`.
`StrokePrepareError::Unsupported` now means a fill only. A curve under a
magnifying view is flattened at its displayed size, without the earlier
ceiling of eight pixels per unit, so a very large magnification of a
visible curve can exceed the flattening limit where it did not before.

## 0.3.116 (2026-11-13): Rust 1.100.0

The pinned toolchain and the declared minimum Rust version (`rust-version`)
move from 1.99.1 to 1.100.0; no library source change is needed. The API
listings and the compiler-message snapshots are regenerated with it: the
listings now spell a derived method's own type as `Self`, and the messages
show more context lines.

## 0.3.113–0.3.115 (2026-11-13): Strokes covered by the renderers

Both renderers cover a stroke of straight segments per pixel from its
distance to the stroke's edge instead of drawing a CPU coverage mask. Its
region is unchanged in a frame whose axes both map by the viewport's scale,
as every window's does; a custom frame mapping that stretches one axis now
moves a stroke's points with it and keeps its width, where a mask was
stretched whole. Its edge pixels are antialiased by distance instead of
by area, a stroke narrower than a physical pixel is drawn one pixel wide
and faded by its width, and a stroke under a magnifying view is no longer
stretched beyond eight pixels per unit. The wgpu renderer draws one quad
per segment into a coverage page on the GPU, so a changing trace no longer
rasterizes and uploads a mask on the UI thread: on the one adapter measured,
a frame with a changing 800-point polyline took 1.2 ms instead of 3.5 and
one with 4096 points 1.8 ms instead of 5.6. The CPU renderer draws strokes
faster too (see 0.3.118); a 16 384-point trace at scale 2, refused before,
is drawn.
On the stroke corpus the two renderers differ by at most one step per
channel, two where two strokes' edges overlap.

Added: `PreparedStroke` (the preparation and the reference coverage, with
`accepts`, `tiles`, `segments` and its tile budgets), `StrokeSegment`,
`StrokeCoverage`, `StrokePrepareError`, `DrawError::Stroke`,
`LimitError::StrokeRecords`, `LimitError::StrokeCoverage`,
`Renderer::STROKE_COVERAGE_BUDGET` and `VectorRasterizer::prepare_fills`, which
leaves those strokes in the scene for a renderer that covers them.
`VectorRasterizer::prepare` and `DisplayList::rasterized` are unchanged and
still return a mask for every vector; drawing those masks no longer
reproduces a straight stroke's edge pixels as the renderers draw them.

Changed errors: such a stroke is refused with `DrawError::TooComplex` by
its tile budgets (`PreparedStroke::MAX_TILE_REFERENCES`,
`MAX_TILE_SEGMENTS`) instead of `VectorRasterizer::MAX_COVERAGE_WORK`,
never with `DrawError::CoverageTooLarge`, and with
`DrawError::Stroke(StrokePrepareError::OutOfRange)` beyond 65 536 pixels.
The wgpu renderer bounds its strokes' coverage pages by
`Renderer::STROKE_COVERAGE_BUDGET` (`LimitError::StrokeCoverage`) instead
of counting their masks against the mask budget.

## 0.3.112 (2026-11-12): Faster straight strokes

A stroke of straight segments is covered faster where many of its pieces
share pixel rows: its spans are bucketed by sub-scanline instead of sorted
together. A changing trace of 800 or 4096 points took about a third and a
half of its earlier coverage time in the stroke profile. Coverage is
unchanged, bit for bit.
`VectorRasterizer::MAX_COVERAGE_WORK` now documents eight more bytes of
working memory per step.

## 0.3.104–0.3.111 (2026-11-12): Analytic shapes

A rounded or cut rectangle can be drawn as one command whose coverage the
renderer computes per pixel, with a size and a kind per corner and with fill
and border as one silhouette. Both renderers draw it, the wgpu renderer
from records in a storage buffer. The uniform interior of a larger rectangle is not
evaluated per pixel: it is filled directly, or skipped when nothing is
drawn there. Built-in rounded and cut
rectangles, arcs and triangles are drawn this way.

- **Breaking:** `Shape` is a struct with one `Corner` per position instead
  of an enum.

  | Old | New |
  |---|---|
  | `Shape::Rounded(r)` | `Shape::rounded(r)` |
  | `Shape::RoundedTop(r)` | `Shape::rounded_top(r)` |
  | `Shape::CutTopRight(c)` | `Shape::cut_top_right(c)` |
  | `Shape::Rectangle` | `Shape::RECTANGLE` |
  | `match` on `Shape` | `Shape::corner` |
- **Added:** `Painter::draw_shape` with `ShapeStyle`; `Corner`,
  `CornerKind`, `CornerPosition` and `Shape::with_corner`;
  `DrawCommand::DrawShape` with `ShapeGeometry`, `ArcGeometry`,
  `TriangleGeometry`, `Paint` and `Border`; the shared preparation a backend
  uses, `FrameMapping`, `PreparedShape`, `ShapeParameters` (with `Boundary`,
  `Inner`, `PreparedCorner`), `ShapeCoverage` and `ShapePrepareError`; the
  errors `CpuRenderError::Shape`, `RenderError::Shape`,
  `CaptureError::Shape` and `LimitError::ShapeRecords`;
  `PreparedShape::solid_run`, `solid_box` and `PreparedShape::PARITY_MARGIN`;
  `FrameMapping::frame_width` and `frame_height`.
- **Parity:** the CPU and wgpu renderers agree on a shape's edge pixels
  within one step per channel, measured on one adapter; the rendering
  contract states the tiers.
- **Changed:** `fill_shape`, `stroke_shape`, the focus ring, `stroke_arc`
  and `fill_triangle` record one `DrawShape` each; a fill without corners
  stays a `FillRect`. The shape coverage cache is gone: no shape is
  rasterized on the UI thread, and a knob turned through many values adds no
  mask. On screen, a rectangular shape's edges snap to physical pixels and
  its border is a whole number of physical pixels; arcs and triangles keep
  sub-pixel placement; corners, arcs and triangles are antialiased by
  distance; corners that do not fit are scaled as CSS does
  (a `rounded_top` radius may exceed half the smaller side), and shapes stay
  sharp during a zoom and beyond 8× magnification.
- **Changed:** a built-in frame whose fill is directly followed by an
  outline of the same shape is one `DrawShape`: the inactive control frame
  of buttons and of the Select and MultiSelect anchors, field frames,
  toasts, detached tab slots, and the focus ring of buttons, chips and
  links. No fill shows beside the border's curve. A frame or ring drawn
  over a caption or over children stays a separate stroke.
- **Added:** `pert_ui::component` also exports `ShapeStyle`, the style
  `Painter::draw_shape` takes, and `Corner`, `CornerKind` and
  `CornerPosition`, which build and read a `Shape`.
- **Changed:** shape drawing no longer returns
  `DrawError::CoverageTooLarge`. A shape beyond the evaluation range is
  refused by the renderer with `ShapePrepareError::OutOfRange`.
- **Removed:** the interim `Runtime::set_shape_recording`,
  `Runtime::shape_recording` and `ShapeRecording` of 0.3.105–0.3.107; every
  shape is recorded as `DrawShape`, so there is no mode to select.
- **Tests that inspect a display list:** a shape is a `DrawShape` with a
  fill, a border or both, not rectangles and corner masks.

## 0.3.103 (2026-11-06): Resize and scale-change cost

Resizing a window or changing its scale does far less UI work: components
that do not depend on the window extent keep their layout, hidden subtrees
are not walked, and text that is only measured is neither reshaped nor
rasterized.

- **Added:** `Painter::pixel_scale`, physical pixels per local logical pixel
  without a dependency on the window extent.
- **Changed:** a resize at an unchanged scale no longer invalidates every
  component. It reaches the components that read the window extent through
  `MeasureContext::viewport` (layout), `UpdateContext::viewport` (update and
  layout) or `Painter::viewport` (paint), and the surfaces placed against the
  window; other layout follows from changed constraints. A scale or zoom
  change still invalidates every component.
- **Breaking:** `Painter::viewport` is no longer `const`, since it records
  the read. A drawing that needs only the scale reads `Painter::pixel_scale`.
- **Changed:** updating a component no longer walks the visibility of its
  whole subtree, hidden pages included; the walk stops where visibility is
  unchanged.
- **Changed:** prepared text is cached for up to 4096 entries within the
  unchanged 16 MiB budget, evicts the least recently used entry and is looked
  up by hash, so a page with a thousand labels no longer reshapes them on
  every layout pass.
- **Changed:** preparing text places its glyphs without rasterizing them;
  a `TextLayout`'s coverage is rendered when it is first painted, so text
  that is only measured costs no rasterizing. Sizes and painted pixels are
  unchanged.

## 0.3.102 (2026-11-05): Documentation consolidation

Documentation only; no public item changed. The rustdoc guide becomes the
single application guide.

- **Changed:** the guide takes over what only `docs/manual.md` covered:
  table cell editing, folder browsing and `RequestTracker`, revealing,
  content search and navigation history, `ColorSwatch` and `ColorPicker`,
  `UiStrings`, `NumberLocale` and color conversions, application state from
  the initializer, `Runtime::keep_alive`, `Runtime::start_interval`,
  `Runtime::last_failure`, custom-host shutdown, `Runtime::commands_for` and
  `check_redescription`. `docs/manual.md` is a short entry page pointing to
  the guide's chapters and the example applications.
- **Changed:** the `pert-ui-runtime` crate page keeps what a custom host or
  graphics integration needs beyond the guide (reading the display list,
  vector paths, color images, retained composition and layout primitives)
  and points to the facade's guide for the rest.
- **Repository:** `docs/verification.md` keeps only current evidence and
  measurements, and this changelog is condensed per milestone; AGENTS.md
  and CONTRIBUTING.md ask for concise entries from now on.

## 0.3.95–0.3.101 (2026-11-04): Repairs of the TODO entries that need no Windows or macOS

Content search now reaches semantic items, more built-in controls report clickable item rectangles, and composite popups expose named parts for tests. Collections build keyless rows, fixed-extent lists report rows that do not fit their slot, and disabled dropdown anchors match the disabled Button frame. PNG captures are now compressed.

- **Added:** `VirtualList::report_items(role)` reports the list's rows as `Semantics::items`, with rectangles for rows placed in view so `Driver::click_item` clicks them; `ListItems::semantic_item(index)` (default `None`) describes each row's item.
- **Added:** `UpdateContext::children_adopted` and `ArrangeContext::children_adopted` tell whether the runtime applied a component's latest child request, so an external collection can retry a rejected request as `VirtualList` does.
- **Added:** `RowItem`, a keyless row wrapping a complete element, with `From` for every component and for `Element`; `RowItem::into_element(key)` keys it.
- **Added:** `Runtime::content_search` matches semantic item names (a toast's message, a menu command, an unselected tab's title) through `ContentField::Item { index }`; the hit targets the component, and `jump_to_content` reveals and focuses the component, not the item. Items of protected components, of components that name their children and of components behind a modal surface are not searched.
- **Added:** `QuickPick::searchable(bool)` (default true) decides whether content search finds the picker's own content; a picker that shows search results turns it off.
- **Added:** exposed parts `cancel` and `accept` on `AlertDialog`'s generated content at `dialog/confirmation`; `control` and `options` on `MultiSelect`, beside `search`.
- **Added:** item rectangles (`SemanticItem::local_bounds`) for `Accordion` headers, the options of `RadioGroup`, `SegmentedControl` and `InlineChoice`, tool-window stripe buttons and the `MultiSelect` popup's options. `MultiSelect`'s popup list is a `ListBox` with checked, selected and disabled state per option.
- **Added:** `ArrangeContext::place_fixed_slot(index, slot, clip, axis)` places a child and declares that it must fit the slot along `axis`; development validation reports overflow as `ValidationCode::ExceedsFixedHeight` or the new `ValidationCode::ExceedsFixedWidth`. Every fixed-extent `VirtualList`, and so `Tree`, places its items this way.
- **Added:** `DraftAlign::Center`: a draft narrower than its editing area stays centered, so a centered label keeps its place when it opens for editing.
- **Changed:** disabled `Select` and `MultiSelect` anchors draw the neutral disabled frame a disabled framed `Button` uses (`Surface` fill, `Muted` content, inward `Outline` at `BorderWidth`).
- **Changed:** `Button` and the `Select`/`MultiSelect` anchors report the colors they last painted (`background`, `border`, `foreground`) in their inspection box model; absent before the first paint, and no border at zero `BorderWidth`.
- **Changed:** `FrameImage::encode_png` compresses (per-row PNG filters, zlib level 6 through `miniz_oxide`); output is deterministic for a given version, and a dependency update may change the bytes but not the decoded pixels.
- **Changed:** a tool window described with `ToolWindowMode::Window` and `expanded(true)` opens its own native window from the start; a refused detach returns it to docking.
- **Changed:** `FileBrowser` keeps entry and folder names on one line with a middle ellipsis, and failure messages and placeholders end in an ellipsis; semantic names keep the full text.
- **Changed:** `UnexpectedOverlap` compares peers only within one window and parent in O(n log n); more than eight overlapping pairs under one parent are reported as one summary issue.
- **Changed:** an open `MultiSelect` option is found by content search as the trigger's item, the popup list's item and the row's name, as distinct reports. A disabled `QuickPick` or `CommandPalette` result offers no semantic action, while a click or Enter still reaches the choose callback.
- **Breaking:** `ListItems::build` and `TreeItems::build` return `Option<RowItem>` instead of `Option<Element>` → `Some(Label::new(name).into())` without a placeholder `.key(..)`, or `Some(Element::new("any", content).with_label("…").into())` for an element row.
- **Breaking:** `QuickPick`'s result `ListBox` moves from its internal `content` component to the `options` part inside `surface` → `Runtime::find(&picker, &["surface"])`, then its `options` part. With no results there is no `ListBox` and no `options` part, and the list's identity changes with every query edit and session.
- **Breaking:** tests that reached the `MultiSelect` trigger or popup through the internal `anchor` and `list` keys → `Runtime::find_exposed_part(&chooser, "control")` and `"options"`.
- **Breaking:** `InspectionSnapshot::SCHEMA_VERSION` advances to 18 for `ValidationCode::ExceedsFixedWidth`; schema 17 snapshots are rejected as unsupported.
- **Fixed:** a child left mounted by a rejected child request no longer makes every later `VirtualList` layout fail with `InvalidChild`, and the list requests its rows again at its next update until they are admitted.
- **Fixed:** the `diagram_editor` example no longer draws a node's label under the rename editor.
- **Dependencies:** `miniz_oxide` 0.9.1 is a new dependency of `pert-ui-runtime`; `clipboard-win` is updated from the yanked 5.4.1 to 5.4.3.
- **Repository:** doctests of `pert-ui-runtime` and `pert-ui` deny unused imports.

## 0.3.89–0.3.94 (2026-10-28 to 2026-10-29): Usability round 3 repairs

Composite controls gain named, public exposed parts for tests and custom composites, and tab titles and menu or Select rows report real pointer geometry. Disabled framed buttons get a distinct neutral frame. Menus, MultiSelect and popups behave better when keyboard and pointer input mix, and text layout no longer counts invisible tab and empty-glyph ink.

- **Added:** `Element::expose_part`, `Runtime::find_exposed_part`, `testing::Driver::{exposed_part, exposed_parts}` and `testing::ExposedPart` (public `name` and `id`): exact scoped part names, independent of keys, labels and workspace paths. Queries do not flush, reveal, focus or schedule work. They replace traversal of private structural keys.
- **Added:** errors `RuntimeError::EmptyExposedPartName`, `RuntimeError::AmbiguousExposedPart { owner, name }` and `testing::TestError::ExposedPartNotFound { owner, key, name, available }`.
- **Added:** built-in parts: `Select`/`InlineSelect` expose `control` and `options`; `Menu` exposes `trigger` and `items`; `MenuBar` exposes `title/<menu-key>`; menu levels expose `submenu/<row-key>` with nested `items`; editors' menus sit under `clipboard`; `MultiSelect` and `QuickPick` search fields under `search`.
- **Added:** `Tabs` title items and the option-list rows of menus and Select report local pointer rectangles, so `Driver::click_item` clicks them with real pointer input. It does not scroll to an item or open a closed list.
- **Added:** `ApplicationError` is re-exported under `component`.
- **Changed:** a disabled framed `Button` draws a neutral `Surface` fill, `Muted` content and an inward `Outline` at `BorderWidth` instead of the enabled Button fill; frameless buttons keep content only. An empty or all-disabled `Menu` trigger inherits the frame.
- **Changed:** `Menu`, `ContextMenu`, `Select` and `InlineSelect` keep their initial or selected row when opened under a stationary pointer; only real pointer motion, presses or scrolling take the highlight. `MenuBar` switches an open title only on real pointer motion.
- **Changed:** `MultiSelect` keeps search-key highlighting under a stationary pointer, and a completed row click returns focus to search before the bound-value write is reported.
- **Changed:** automatic pointer-press focus stops at an interactive surface root that already holds focus, so a short popup inside a scrolling page is no longer dismissed before its option handles the press.
- **Changed:** literal tab-only text atoms and zero-area glyph rasters contribute no ink or bounds. `TextLayout::size` can shrink, and public caret, selection, hit and word coordinates can shift; whole-frame pixel identity is not promised.
- **Changed:** a wrapping `TextArea` pins its displayed caret inside the text box for painting, reveal and IME anchoring; raw `TextSelection` geometry is unpinned. Repeated hanging whitespace no longer grows horizontal scrolling indefinitely.
- **Changed:** `RevealRefusal`'s `Debug` prints immutable `WidgetId` serials without live mount state, so a retained refusal's text stays the same after unmount; nested `Debug` of `RevealOutcome`, `RevealStatus`, `RevealReceipt` and `TestError` changes with it.
- **Breaking:** `ComponentInspection::exposed_part` is added and `InspectionSnapshot::SCHEMA_VERSION` advances to 17; snapshots and query results of other revisions are rejected.

## 0.3.76–0.3.88 (2026-10-28): Usability round 2 fixes

This range answers the second developer-usability round. Applications now get
typed state from `App::new`, derivations take several bindings in one
`ReadSignal::combine` call, and display controls take plain values as well as
bindings. A bounded row now shrinks its grown children. The test driver gains
row addresses, item rectangles, `clear_focus` and idle checks, and the
`testing` module now holds every type a test needs.

- **Added:** application state and forms
  - `HeadlessApp::state`, `state_mut` and `runtime_and_state_mut`. They give
    access to the state returned by `App::new`'s initializer (see Breaking).
  - `FormFields::discard_drafts`, which queues `TextCommand::DiscardDraft`
    for every visible field the form records and returns how many it queued.
    It is the way to end drafts from a Revert. The state chapter gains a
    "A settings form" recipe (dirty state, Apply, Revert, close policy).
  - `CombineInput` and `CombineInputs` (sealed, at the crate root), which
    accept tuples of 2 to 12 signals or read bindings in `ReadSignal::combine`.
  - `EachItem` (sealed). `Each::new`'s `build` can return a bare component,
    and `Each` then keys it by the item.
- **Added:** controls and layout
  - `ProgressBar::bound`, `Spinner::bound`, `Field::status_signal` and
    `Property::status_signal`, which follow a binding.
  - `ProgressStatus::fraction`.
  - `impl From<u16> for Spacing`, so `.padding(24)` and `.gap(8)` compile.
  - `ShownTaskReceipt`, the `#[must_use]` receipt of `defer_while_shown`.
  - `ArrangeContext::refresh_forwarded`, for a fixed-height component that
    forwards its child's measurement.
- **Added:** testing and inspection
  - `Driver::address_children` and `AddressChild` list the components one
    address segment below a parent, in child order. This covers `Each`,
    `VirtualList` and `Table` rows.
  - `SemanticItem::local_bounds` and `SemanticItem::bounds`, which report
    item rectangles in window coordinates (table header titles report
    them). `Driver::click_item` presses an item, with the errors
    `TestError::NoItem` and `TestError::ItemWithoutBounds`.
  - `Driver::clear_focus`, which clears focus so a test starts with nothing
    focused. A valid draft is saved, and held keys and modifiers are
    released.
  - `Driver::quiet_for` and `QuietReport` (`components_updated`,
    `next_deadline`, `needs_paint`, `baseline_painted`, `is_idle`) check
    that nothing is scheduled while idle.
  - `TestError::Draw` and `impl From<DrawError> for TestError`.
  - Development validation's `ValidationHints::fixed_height` and
    `ValidationCode::ExceedsFixedHeight` report table cell content taller
    than its row.
  - A `ToastHost`'s stack reports one `SemanticItem` per visible toast,
    with Activate/Dismiss actions and bounds, plus an `action_labels`
    property.
  - `pert_ui::testing` and `pert_ui_runtime::testing` now hold the types a
    test receives: `FlushReport`, `RevealRefusal`, `Semantics` and its
    role, action and item types, the query and inspection records,
    `ValidationReport` and related types, `Capture`, `CaptureError`,
    `Pending`, `InspectionReply`, `WaitError`, `NativeWindowId`, `Rect`,
    `Magnification`, `DrawError`, and `CpuRenderError` with `cpu`.
    Existing paths keep working.
  - `ThemeMode` is in both preludes.
- **Changed:**
  - `TaskReceipt` (from `defer`, `spawn` and `Runtime::defer`) is no longer
    `#[must_use]`, so `cx.defer(...)?;` compiles without a warning.
  - Each component keeps its four most recently used measurements instead
    of one.
  - The application state, and the values the callbacks capture, drop after
    the runtime shuts down on every path.
  - After a failed layout, the next layout arranges again every component
    the failed one arranged.
  - `CaptureError::Unsupported`'s message names
    `Runtime::set_capture_support(true)` and `CpuRenderer::serve_captures`.
  - The packaged examples return their application object as the `App`
    state instead of calling `Runtime::keep_alive`. The diagram editor asks
    before closing while an inspector draft is kept.
- **Breaking:**
  - `App<S = ()>` and `HeadlessApp<S = ()>`. The initializer returns
    `Result<S, AppError>`, and `on_close`, `on_error` and `on_window_error`
    receive `&mut S` after the runtime: `.on_close(|ui, state, window| ..)`,
    or `|ui, _, window|` without state. An initializer that never returns
    `Ok` writes `App::<()>::new(..)`.
  - `a.combine(&b, |a, b| ..)` → `ReadSignal::combine((&a, &b), |(a, b)| ..)`.
    A chain of combines becomes one tuple call.
  - `ProgressBar::new(status.read_only())` → `ProgressBar::bound(..)`.
    `new` now takes a `ProgressStatus`.
  - `Spinner::new` takes a `bool`; `Spinner::bound(..)` follows a binding.
  - `Field::status(signal)` and `Property::status(signal)` →
    `.status_signal(..)`. `status` now takes a `FieldStatus`. `status`,
    `status_signal` and `form` replace each other.
  - `InlineReadout::new` takes `impl Into<TextSource>`. A caller-defined
    conversion into `ReadSignal<String>` passes the signal instead.
  - `ProgressStatus::Failed` and `ProgressStatus::Cancelled` take an
    `Option<NormalizedValue>`. `Failed(None)` is the old full track, and
    `Failed(last.fraction())` keeps the fraction reached.
  - `Each::new`'s `build` returns any `EachItem`. A closure inferred only
    from `Element`, such as `|_, item| make(item).into()`, names `-> Element`.
  - `EventContext::defer_while_shown` returns `ShownTaskReceipt` instead of
    `TaskReceipt`. Code that stores the receipt names the new type.
  - Module `pert_ui::svg` → `pert_ui::svg_images` (for example
    `svg_images::SvgError`). The `svg` feature and `pert_ui::Svg` are
    unchanged.
  - `TestError::NotFound` gains `resolved`, the longest prefix of the path
    that resolves. Match it with `NotFound { path, .. }`.
  - Inspection schema 16 (`InspectionSnapshot::SCHEMA_VERSION`). Snapshots
    of other revisions fail to deserialize: capture them again.
  - `ValidationHints` has a new public field. Build it with
    `..ValidationHints::default()`.
  - Behavior: a grown child of a bounded row now gives up width by weight,
    down to its minimum, when the natural widths do not fit. A shrunk child
    is measured again at its final width. To keep the old width, drop the
    child's growth weight or set a minimum with `SizeLimits::at_least`.
- **Fixed:**
  - A component's theme and font dependencies from earlier measurements
    stay recorded, so a cached ancestor measurement no longer misses a
    metric or font change.
  - A changed write that ends a refused `IntegerInput` or `DecimalInput`
    draft no longer leaves its validation error behind.
  - An `InlineReadout` whose bound or formatted text is refused keeps its
    last valid text and unit.

## 0.3.69–0.3.75 (2026-10-26 to 2026-10-27): API audit completion and the layering pass

This range completed the API audit's editing capabilities. Callbacks can start background work, code can begin an edit, inline labels can live in selectable list rows, and checkboxes, toggles and inline labels gained a controlled form. Then the API was layered. The prelude now holds what a first application writes, and thematic modules hold the rest. Host-only `Runtime` methods moved to a sealed trait, deferral collapsed into a single call, and every built-in editor follows one draft policy, which contracts.md documents in its new "Draft policy" section.

- **Added:** `EventContext::spawn` starts background work from a callback. It queues the start for the next flush, only shutdown cancels it, and its `TaskReceipt` reports `Succeeded`, `Failed` or `Cancelled`.
- **Added:** `TextCommand::BeginEdit` starts editing as Enter/F2 would. `InlineText`, `InlineInteger`, `InlineDecimal`, `InlineSlider` and `InlineReadout` answer it at rest, and its `Handled` requests focus for the editing part. `TextCommand::DiscardDraft` works like Escape without writing anything: every built-in editor answers it, also while disabled or read-only, with `Unavailable` when there is no draft.
- **Added:** `InlineText::in_row(bool)` is a list-row mode. The resting label takes no focus, a press selects the row, and a double click starts editing.
- **Added:** `HiddenActive` (`Keep` by default, `Nearest`, `Clear`) and `CollectionFilter::hidden_active` decide what happens to the active item when a filter change hides it while focus is outside the collection.
- **Added:** controlled controls: `Checkbox::controlled`, `Toggle::controlled` and `InlineText::controlled`. Each shows a value the application owns, proposes every user change to its callback and writes nothing itself, so list rows and table cells can edit records without per-row signals. A redescription with the same value keeps an open draft or pending activation. Described text the editor refuses is rejected at adoption, and the control keeps its previous text.
- **Added:** `EventContext::defer_while_shown`, the old `defer` rule: queued work is cancelled when its component is unmounted or not effectively visible.
- **Added:** thematic modules in `pert-ui` and `pert-ui-runtime`: `parameter`, `commands`, `windowing`, `inspection` and `live`. Each holds its members together with the types their constructors, builders and payloads take. `component` and `testing` gained the names custom components and tests need, and `NumberInputError` joined the prelude.
- **Added:** the `host` module, with the sealed trait `HostIntegration` (implemented by `Runtime`) and re-exports of the names a custom host writes. `HostIntegration` is also in `testing`.
- **Added:** `on_modified` on `IntegerInput`, `DecimalInput`, `InlineInteger`, `InlineDecimal` and `InlineText`, so close policies and `FormFields` see the drafts these fields keep.
- **Added:** `Table::on_edit_end` with `CellEditEnd` and `CellEditEndReason`. It reports every cell edit's end, including edits the table ends itself.
- **Added:** `DraftEditorController::set_read_only`, which makes a session read-only or editable again without ending it.
- **Added:** `CellEditEnd`, `CellEditEndReason`, `EditorCompletion`, `EditorOutcome`, `EditorTrigger` and `FocusDirection` in the prelude.
- **Changed:** `on_change` of `Checkbox` and `Toggle`, and `InlineText::on_save`, also report a controlled control's proposal. `InlineText::normalize` may read application state but not write it, and it must be deterministic and idempotent.
- **Changed:** a focus request whose target an ancestor's pending update is about to show is now kept for the next pass of the same flush instead of being dropped.
- **Changed:** a session field reports `on_modified` before each completion it reports to its `EditorSession`, Escape included. `DraftEditorController::end` releases the pointer capture of a gesture it discards.
- **Changed:** a `Table` has a second, invisible structural child keyed `edit end reporter`, which `Runtime::children` and inspection list. The body stays the first child.
- **Breaking:** the prelude now holds only what an application's first program writes. Other names need a module glob, and every name stays at the crate root:
  - `use pert_ui::component::*;` for custom-component names (`Component`, `Painter`, `DraftEditor`, `ContentRows`, ...)
  - `use pert_ui::testing::*;` for input-driving names (`PointerEvent`, `Viewport`, `KeyAction`, ...)
  - `use pert_ui::commands::*;` for command names except `CommandScope`, `KeyChord`, `CommandKey`, `KeyCode` and `Modifiers`
  - `use pert_ui::parameter::*;` for parameter and authority types, `Slider`, `Knob` and `InlineSlider`
  - `use pert_ui::windowing::*;` for windows, regions, splits and tool windows
  - `use pert_ui::live::*;` for `LevelMeter`, `MeterAxis` and `Trace`
  - `use pert_ui::inspection::*;` (or `component`) for `ComponentDetails`, `Invalidation`, `KeyEvent` and `Rect`
  - Import by name from the root for theme, settings, fonts, strings and workspace names, for example `use pert_ui::{ThemeMode, Workspace};`.
- **Breaking:** the host-only `Runtime` methods (`flush_windows`, `needs_paint`, `capture_scene`, `set_clipboard`, ...) moved to `host::HostIntegration` with unchanged signatures. A custom host adds `use pert_ui::host::HostIntegration;`, while `testing::*` users and `App` users need nothing.
- **Breaking:** `Runtime::mount` → `ui.mount_tree(Element::new(key, component))`. The root is now laid out into the whole window.
- **Breaking:** `Runtime::find_path` → `Runtime::find` with the addressable path, or a walk with `Runtime::children` and `Runtime::key`.
- **Breaking:** `Painter::size` returns `Size` instead of `Option<Size>`, so `let size = painter.size();`.
- **Breaking:** an `Each`'s default container is structural and no longer adds `items` to item addresses, so `find(&each, &["items", key])` → `find(&each, &[key])`. The same applies to `Selector` paths, `CaptureTarget::Path`, workspace paths and search hit paths.
- **Breaking:** `Workspace::SCHEMA_VERSION` is 2, and revision-1 documents are rejected with `WorkspaceError::UnsupportedVersion`. Capture the workspace again.
- **Breaking:** `EventContext::defer_detached` → `EventContext::defer`. Hiding or removing the widget, or hiding or closing its window, no longer cancels `defer`. Only shutdown does. For the old behavior use `defer_while_shown`.
- **Breaking:** drafts in `IntegerInput`/`DecimalInput` now survive revoked `enabled`, input cancellation other than hiding and removal, and a held step button that loses editing or focus. The steps a press took are kept. An open text mode of `InlineInteger`/`InlineDecimal` becomes read-only when its editing permission is revoked instead of refusing saves. In each case, `TextCommand::DiscardDraft` (or Escape) discards the draft.
- **Breaking:** `SearchField` writes an edit it receives without focus at once. When focus leaves while editing is denied, it drops the pending debounced query. A disabled session field that loses focus before the next flush reports nothing instead of `Refused`. No replacement is needed for either.
- **Fixed:** a task queued during `Runtime::shutdown` is refused with `Closed` instead of keeping a `Pending` receipt.
- **Fixed:** a stepped draft was lost when focus left during a held step; a session field now reports `FocusLeft` with the outcome.
- **Fixed:** `ColorPicker`'s channel fields now keep their drafts, as its hex field does.
- **Repository:** contracts.md is now layered by audience, with a section for component and host authors. Mechanisms moved to the new `docs/internals.md`, and the guide gained an "Authoritative values" chapter (`guide::authoritative_values`) and "Choosing a way" tables.

## 0.3.53–0.3.68 (2026-10-22 to 2026-10-23): API audit fixes

The API audit's findings were applied across the library: consistent names, argument order and roles; error values that carry and name what they reject; `Debug` on every public type; a rule-based `#[must_use]`; a prelude and a new `component` module for imports; collections that follow redescription; and a headless `testing` module with an `App::headless` host. Close requests now save focused drafts before the close policy runs. The inspection schema advances to 15. Most of the range is breaking; each change below gives its replacement.

- **Added:** `pert_ui::testing` (from `pert_ui_runtime::testing`): `testing::Driver` drives a `Runtime` as a user would, one settled step at a time (`settle`, `advance`, `wait_until`, `find`, `semantics`, `click`, `replace_text`, `type_text`, `key`, `chord`, constant `FRAME`), with the `#[non_exhaustive]` `testing::TestError`; the module re-exports the capture and inspection query types, plus `CpuRenderer` with `cpu` and `HeadlessApp` with `native`. Guide chapter `pert_ui::guide::testing`.
- **Added:** `App::headless` builds the application without an event loop, window or GPU; the returned `HeadlessApp` offers `runtime`, `main_window`, `admit_close` (runs close admission and `App::on_close`, returning the decision) and `shutdown`.
- **Added:** `Runtime::can_focus`, a side-effect-free query of whether a component can take focus.
- **Added:** the module `pert_ui::component` (from `pert_ui_runtime::component`) for `use pert_ui::component::*` beside the prelude: `Component`, its contexts and every name an implementation writes (layout, input and commands, dragging, drawing, semantics, workspace state, receipts, native windows, editor sessions).
- **Added:** many names in the prelude by its membership rule: commands and held keys, `ListDrop*`, live widgets, parameter and binding types and their erased `Any*` forms, host sink and recovery types, the remote-authority host (`RemoteHost`, `RemoteCommit`, `AuthorityResponse`, …), drawing values, `FontManager`/`IconManager`, workspace values, `ApplicationError`, `FocusDirection`, `ExpansionChange`, `Expansion`; with `native`, `NativeWindowId` and `WindowError`.
- **Added:** `impl Debug` for every public type: state owners and handles, callback contexts, `Painter`, `Runtime`, `App`, `pert_ui_wgpu::Renderer`, `VectorRasterizer`, every component description and `Element` (descriptions show their type or key, never content or callbacks). The workspace now denies `missing_debug_implementations`.
- **Added:** standard traits: `Hash` on identities, keys and roles (`CommandId`, `KeyChord`, `Modifiers`, `ColorRole`, `TextStyle`, `RequestTicket<K>`, …); `Ord`/`Eq`/`Hash` on validated quantities (`Capacity`, `PowerExponent`, `Magnification`, `UiZoom`, `ViewScale`, `PresentationRate`); `Eq`/`Hash` on `RasterImage` and `MaskImage` by content; `Display for Color` (hex); `From` conversions into raw numbers (`From<NormalizedValue> for f32`, `From<Capacity> for usize`, `From<Length> for f32`, …); `AsRef<str>` for `ChoiceId`; `From<Vec<u8>>`/`From<&'static [u8]>` for `FontData`; `From<Tab>`, `From<Section>`, `From<Property>`, `From<FloatingWindow>` for `Element`.
- **Added:** `SizeLimits::exact`; limit constants `PresentationRate::MIN`/`MAX`, `ViewState::MAX_NAME_BYTES`, `VectorRasterizer::MAX_FLATTENED_POINTS`/`MAX_STROKE_EDGES`.
- **Added:** number-input messages `StringRole::NotANumber`, `NotAWholeNumber`, `NumberOutOfRange`, `NumberOffStep`, with `UiMessage::NumberOutOfRange { min, max }` and `UiMessage::NumberOffStep { step }`; `Semantics::warning` marks a description as a warning.
- **Added:** `ListingError::with_path`/`path` (`list_directory` names the path on every error); new `DrawError::CoverageTooLarge`, `MissingVector`, `MissingMask`, `MissingImage`; `CpuRenderError::AllocationFailed`; with `serde`, `LimitError` and `ResourceKind` serialize.
- **Added:** compiler diagnostics: `Component`, `ListItems`, `TreeItems`, `TableItems`, `ContentRows`, `Clipboard` and `StateOwner` report a missing implementation in pert-ui's terms, sealed traits say they are sealed and name their implementors, and `?` into `AppError` reports the missing `From` for `AppError`.
- **Changed:** `#[must_use]` follows one rule: `CommandId`, `HeldInputId` and `ToastReceipt` no longer carry it (dropping them changes nothing); `ParameterHost`, `AnyParameterHost`, `SeriesSource`, `Runtime::series_source` and the signal constructors (`Runtime::signal`, `Signal::sibling`, …) now do, so discarding them warns.
- **Changed:** `Runtime::set_wake_delivery` takes `impl Fn() -> bool + Send + Sync + 'static` (a boxed closure still compiles); error messages name the rejected key, identity, path or integer, and causes print once in a source chain.
- **Breaking (behavior):** number inputs (`IntegerInput`, `DecimalInput`, `InlineInteger`, `InlineDecimal`) report their own refusals of a draft (unparsable, out of range, off step, or an immediate step normalized out of bounds) through `on_rejection` as an `InputRejection` from `UiStrings`.
- **Breaking (behavior):** `VirtualList`, `Tree` and `Table` adopt a redescription's callbacks and permissions, including their removal; only the controller, source binding and structural options stay. A later description without `reorderable` or with a fixed denial cancels an active reorder, column move or resize. Describe callbacks in every description (`VirtualList::new(&items, 24.0)?.on_activate(open)` each time). `FileBrowser::folder_filter` likewise follows redescription (mount with `folder_filter(false)` to offer it later).
- **Breaking (behavior):** a naming parent that is invalid or carries a warning (such as a `Field` with an error or warning status) gives that description to children that describe themselves.
- **Breaking (behavior):** outside macOS, single-line editors leave Up/Down with Alt or Super to ancestors and commands (`TextArea` still moves by line); `TextField` documents its claimed keys per platform.
- **Breaking (behavior):** an empty plain `Label` measures as zero size; `CollectionFilter`'s field address is `…/filter-field/filter` (was `…/filter`): `ui.find(&root, &["tasks", "filter-field", "filter"])`.
- **Breaking:** a close request (window system or `Runtime::request_close`) releases focus in every window it would discard before `App::on_close`, so a valid changed draft is saved and a parameter-bound draft cancelled; on `KeepOpen` the editor is refocused when `Runtime::can_focus` admits it. Drop any `Runtime::clear_focus` workaround in `on_close`.
- **Breaking:** argument order: bound state comes first after `ui`, and a keyed item's key leads: `Checkbox::new(value, label)`, `Toggle::new(value, label)`, `TableController::new(ui, selection, columns, source)`, `TreeController::new(ui, selection, source)`, `FileBrowserController::new(ui, selection, roots, request)`, `MenuItem::toggle(key, value, label)`, `MenuItem::radio(key, selection, value, label)`.
- **Breaking:** callbacks take the context first: `Button::command`, `Button::command_icon`, `MenuItem::command` take `|cx, receipt|`; `Accordion::on_change` takes `|cx, change: &ExpansionChange|` (`change.expanded`, `change.origin`).
- **Breaking:** renames: `Color::rgba` → `Color::from_linear`; `Collapsible::bound` → `bind_expanded`, `ToolWindowLayout::names` → `bind_show_names`, `PropertyGrid::shared_label_width` → `bind_label_width`; `ThemeMetrics::get` → `metric`, `UiStrings::get` → `text`, `UiStrings::with` → `with_text`, `UiStrings::MAX_LENGTH` → `MAX_TEXT_BYTES`; `DragPayload::get` → `downcast_ref`; `EditorSession::is_open` → `is_active`; `DropPosition` → `ListDropPosition`; `TaskStatus::Completed` → `Succeeded`.
- **Breaking:** reactive reads with an owned form end in `_binding`: `UiSettings::{zoom,text_rendering,motion,strings,debug_overlay}_signal` → `*_binding`, `ThemeManager::{density,mode}_signal` → `*_binding`, `DeliveryMonitor::observe` → `snapshot_binding`.
- **Breaking:** widget-owned handles are `*Controller`: `ContextMenuOpener` → `ContextMenuController` (`ContextMenu::opener()` → `controller()`), `ToastQueue` → `ToastController`; application-owned `FormStatus` → `FormFields`. `PendingJump::status`/`status_binding` → `pending.receipt().status()`/`.status_binding()`.
- **Breaking:** byte offsets named for their unit: `TextSelection::{anchor, focus, range}` → `{anchor_byte, focus_byte, byte_range}`, `TextPreedit::cursor` → `cursor_byte_range`, `ResourceKind::scene_budget` → `scene_budget_bytes`.
- **Breaking:** boolean flags become enums: `Runtime::focus_next(FocusDirection::Forward | Backward)`; `EditorTrigger::Tab { direction }`; `Component::tab_navigation(cx, direction: FocusDirection, transition: KeyTransition)`; `EventContext::request_reveal(target)` plus `request_reveal_and_focus(target)`; `SelectionExtension::{Collapse, Extend}` for `TextSelection::moved`/`at_point`; `Expansion` for `ToolWindowChange::new`; `NativeCloseAction::Defer` carries `ReadSignal<Option<WindowCloseAction>>` (`Close`/`KeepOpen` instead of `true`/`false`).
- **Breaking:** typed geometry and values: `pert_ui_wgpu::Renderer::new`, `new_surface`, `resize` take a `PhysicalExtent`; `QuickPick::width`/`CommandPalette::width` take a `Length` (`.width(Length::new(640.0)?)?`) and their `DEFAULT_WIDTH` is a `Length`; `TextLayout::paint`/`paint_turned` take a `Point` origin; `SplitRule::Ratio` carries a `NormalizedValue`; `PowerExponent::MIN`/`MAX` are `Self` (read with `.get()`).
- **Breaking:** fallible signatures: `Workspace::set_settings` returns `Result<(), WorkspaceError>` (`TooLarge` past `Workspace::MAX_DOCUMENT_BYTES`; no longer `const`); `TextSelection::new` returns `Result<Self, TextEditError>`, rejecting offsets past the end or inside a grapheme with `InvalidSelection` (pass the text's length, not `usize::MAX`).
- **Breaking:** captures: `CaptureJob`'s fields are private (`id()`, `window()`, `include_overlay()`) and `Runtime::complete_capture` takes `&CaptureJob`: `ui.complete_capture(&job, frame)`. A completed job or one from another runtime is refused.
- **Breaking:** error variants carry the rejected value: `RuntimeError::{AmbiguousKey, DuplicateKey, ChildTypeChanged}(String)` and `ShortcutConflict(KeyChord)`; `LayoutError::{DuplicateKey, ReservedKey, UnknownKey}`, `FontError::{UnknownIcon, MissingGlyph}`, `ParameterError::{DuplicateOption, UnknownOption}`, `LiveError::CapacityExceeded`, `NumberInputError::InvalidPrecision` hold the value; `ChoiceError::DuplicateValue { first, second }`, `NumberLocaleError::SameSeparators { decimal, grouping }`, `TextEditError::InvalidComposition { start_byte, end_byte }`/`InvalidSelection { anchor_byte, focus_byte }`, `ImageError::Io { path, source }` (its `From<std::io::Error>` removed). `LayoutError`, `FontError`, `ParameterError`, `EditError`, `BindingError` and `EditOutcome<T>` are no longer `Copy`: clone them (`event.outcome.clone()`).
- **Breaking:** `DrawError::InvalidImage { width, height, bytes }` is only the rejection by `MaskImage::new`/`RasterImage::from_srgba8`; an oversized coverage mask is `DrawError::CoverageTooLarge`. The frame size limit is `LimitError::FrameSize` only (`CaptureSize` removed); `CaptureError::TooLarge` → `CaptureError::Limit(LimitError)`, `CpuRenderError::TooLarge` → `CpuRenderError::Limit(LimitError)`; `CaptureError`'s serde form changes accordingly.
- **Breaking:** the runtime-built inspection records (`InspectionSnapshot`, `WindowInspection`, `ComponentInspection`, `EventRecord`, `ValidationReport`, …) and the enums `EventKind` and `ValidationCode` are `#[non_exhaustive]`: read fields or decode with serde, and add a wildcard arm. `InspectionSnapshot::SCHEMA_VERSION` is 15 (serialized semantics require `warning`); schema 14 snapshots no longer decode.
- **Breaking:** `Divider` and `pert_ui::Svg` are no longer `Send`: build components on the UI thread and move source bytes or rasterized pixels across threads instead.
- **Fixed:** an accepted close of a detached window in component-error backoff no longer drops its pending recovery error; `App::run` returns it at exit.
- **Fixed:** focus transfers whose reveal fails queue the focus-change error instead of dropping it; library-published signals such as `Parameter::snapshot` advance `Signal::revision`, so a `Dynamic`, `Show` or `Each` over one describes again.
- **Fixed:** inspection snapshots keep `Semantics`/`SemanticItem` invariants for directly assigned fields; workspace restore refuses a table column width below `TableColumn::MIN_WIDTH` with `RestoreRejection::OutOfRange`; `check_redescription` no longer logs a false `UnexpectedOverlap`.
- **Fixed:** `RadioGroup`, `SegmentedControl` and `InlineChoice` keep their last valid presentation while a rebound option list is invalid; `RegionLayout` no longer delivers resize changes recorded before its callback was removed and reinstalled.
- **Repository:** the workspace denies `clippy::missing_panics_doc`, `clippy::return_self_not_must_use` and `clippy::fn_params_excessive_bools`; a new unpublished `pert-ui-diagnostics` member snapshots compiler messages with `trybuild`.

## 0.3.52 (2026-10-21): Rust 1.99.1

The pinned toolchain and the declared minimum Rust version (`rust-version`) move from 1.99.0 to 1.99.1; no source change is needed.

## 0.3.45–0.3.51 (2026-10-20): Repairs from the plan audit

Rejected children now report where a flush failed, display text beyond the text limits truncates or is refused instead of failing the flush, and the examples' headless sessions run with bounded waits. The rest of the range is documentation and contract tests with no behavior change.

- **Added:**
  - `FailurePhase::Reconcile` and `FailureSite::description`: when children requested through `UpdateContext::request_children` (as `Dynamic`, `Show` and `Each` do) are rejected during a flush, `Runtime::last_failure` names the component and the keys down to the rejected description, as in `reconciliation of root/list at items/row-3`; the default `App` error report prints it. Direct `Runtime::reconcile_children` and `mount_tree` calls still return their error without a site.
- **Changed:**
  - Ellipsis truncation (`TextOverflow::Ellipsis`, `MiddleEllipsis`, `MeasureContext::fitted_text`) cuts a first line longer than `TextEditError::MAX_TEXT_BYTES` at grapheme cluster boundaries before fitting it, so a long log line shows its start (or start and end) with "…" instead of failing the flush.
  - `Label` refuses text it cannot prepare (wrapped or rich text over the byte limit, a layout beyond a raster limit, rich content beyond `RichText::MAX_SEGMENTS`) as `SelectableText` does: it keeps its last prepared text, reports `text_error` in inspection and recovers when the text fits. `Tooltip::new`, `AlertDialog` titles and messages and `Group` headings inherit this; refused help labels show nothing.
  - `Signal::update` documents that a panicking change leaves no write of its own and no notification, while writes the change made itself stay made.
  - Documentation of `Runtime::command_key_input`'s full routing order, editor sessions on disable and hidden windows, and new manual and guide sections (power mapping, `background_role_signal`, `on_binding_refusal`, exporting a widget as a picture); the `diagram_editor` example exports with `CaptureTarget::window`.
- **Repository:** CI runs the headless sessions of the packaged examples, whose engine and worker waits are now bounded.

## 0.3.32–0.3.44 (2026-10-20): Table editing and the inventory example

Tables edit cells in place through a general editor-session contract that any host can use, with keyboard traversal scopes and a Tab hook for components. Command buttons gain an icon form with shortcut help, and the new `inventory` example shows an editable table with an application-owned store, undo, redo, copy and paste.

- **Added:**
  - Cell editing: `TableColumn::editable`, `TableItems::editable` and `Table::cell_editor` with `CellEdit`. Enter begins with the value selected, F2 and double-click with the caret at the end, typing with that text; Enter and Escape return to the body, Tab and Shift+Tab move between editable cells, a refused edit stays open, and the edit closes when its row leaves, another begins or the table is hidden or unmounted. `Table::cell_tab_stops(false)` makes the body the table's one Tab stop.
  - Editor sessions: `EditorSession`, `EditorAttachment`, `EditorStart`, `EditorCompletion`, `EditorTrigger` and `EditorOutcome` report how each edit ended (`Saved`, `Unchanged`, `Refused`, `Cancelled`) and by what, through the host's notifier. `TextField::session`, `IntegerInput::session`, `DecimalInput::session` and `Select::session` make an editor keep Enter, Tab and Escape, stay in draft mode and apply the edit's start; parameter-backed editors ignore sessions.
  - Traversal: `Component::descendant_tab_stops` keeps a subtree out of Tab traversal and `focus_next`; `Component::tab_navigation` offers an unmodified Tab or Shift+Tab to the focused component and its ancestors before focus moves. `VirtualList::item_tab_stops(false)` makes a list one stop (`Tree` forwards it).
  - `VirtualList::keep_mounted` and `VirtualList::on_text_input`.
  - `Button::command_icon`, the icon-only form of `Button::command`, and `Tooltip::command`, help naming the command and its first shortcut (`Undo (Ctrl+Z)`) that follows `Runtime::command_shortcuts`.
  - `Icon::Copy`, `Icon::Cut`, `Icon::Paste` and `Icon::Duplicate`.
  - `Runtime::inspection_id`, which returns a mounted component's `ComponentInspection::id`.
  - The `inventory` example: per-column cell editors, a lazily made checkbox column, checked edits, undo and redo, row copy and paste, filters and a toolbar of icon command buttons. The gallery's Collections table edits its Note column in place.
- **Changed:**
  - Enter on an editable cell of a table with a cell editor edits it instead of running `on_activate`.
  - `IntegerInput` and `DecimalInput` leave Escape to their owner when there is nothing to restore, as `TextField` does, so a dialog or cell editor around a clean number field closes on it; during a selection drag they keep Escape and end the drag.
  - `Button::command_icon` replaces the hand-wired `Button::icon` and `invoke_command` recipe.
- **Fixed:**
  - Shown tooltip help takes an unmodified Escape before any editor on both key paths; previously an editor answered first on the native path and while a surface was open.

## 0.3.24–0.3.31 (2026-10-19): Large data and the log explorer example

Collections now stay bounded inside ordinary columns, so a grown table or list mounts only the rows it shows. Read-only text became selectable and copyable, application code gained direct clipboard access, and ellipsis labels stopped reshaping their whole text on every layout pass. The `log_explorer` example demonstrates a log of hundreds of thousands of lines.

- **Added:**
  - `SelectableText`: read-only text that can be selected by drag, double or triple click and Shift with the editors' movement keys, and copied with Ctrl/Cmd+C, its context menu or `TextCommand::Copy`. It wraps like a multiline `Label`. Text it cannot prepare is refused with a `text_error` property, and the last text shown stays.
  - `TextCommand::SelectAll`, which the text editors and `SelectableText` answer, and `StringRole::TextSelectAll`.
  - `Runtime::clipboard_text` and `Runtime::set_clipboard_text`, for reading and writing the clipboard from application code and command actions without a component and without moving focus.
  - `ValidationCode::UnboundedCollection`: in debug builds, reports a virtualized collection of at least 100 rows that was given its whole content extent while less than half of it is visible. It is refreshed after each arrangement. The inspection snapshot schema is 14.
  - The `log_explorer` package example: bounded tables and a tree, batched loading on a worker, filters, a live tail with follow, a detachable view and selectable detail text. Its headless session checks that mounted counts and flush times stay bounded. The layout guide gained a large-data section.
- **Changed:**
  - A grown child of a column with a bounded height now shrinks, by weight and down to its minimum, when the natural heights do not fit, so a collection below a toolbar gets the space left over. The column reports its limit, or the sum of its children's final lengths when it overflows at its floor.
  - Ellipsis and middle-ellipsis labels reuse cached shaping and remembered cuts instead of shaping the whole text on every layout pass. Output is unchanged.
- **Fixed:** a shrinking column computes in f64, so a child with a natural height of hundreds of millions of pixels gets exactly the remaining space.

## 0.3.18–0.3.23 (2026-10-19): Custom canvases and the diagram editor example

This range added the building blocks a custom canvas needs: click counting, a user-write callback for the color picker and a visible pointer refresh after layout. It also added the `diagram_editor` example and a guide chapter for widget authors.

- **Added:**
  - `ClickCounter` counts single, double, triple and longer clicks. A press of the same button within 500 ms and four logical pixels of the previous one continues the series. It is fed through `press_event` or `press`, and the interval and distance can be replaced.
  - `ColorPicker::on_change` reports each committed user write that changed the bound color, also through `ColorPicker::into_popover`.
  - `PointerEvent::is_refresh` marks the move the runtime repeats after a layout or stacking change. In debug builds, an `UpdateLimit` validation report names a component whose handling of the refresh keeps scheduling work.
  - The `diagram_editor` example: a canvas with pan and zoom through `child_transform`, selection, dragging, connecting, held-Space panning, renaming in place with `DraftEditor`, an application-owned document and undo history, a shared `ListSelection`, background saves, close admission and, with `cpu`, PNG export.
  - The guide's custom widgets chapter covers write timing, converging pointer gestures, clicks, held keys, overlap, inspection, and an inspector over an application document.
- **Changed:**
  - `Knob`, file browser rows, `InlineText` and the text editors use `ClickCounter`. A double click on a knob, a file row or `InlineText` now requires the second press within four logical pixels of the first, and four quick presses count as two double clicks.
  - The documentation now states that `TextField`/`TextArea` `on_save` receives only the value, and that `.normalize(Ok)` saves finished edits without adjusting them. It also states that `Painter::stroke_shape` strokes inside the rectangle, that `EventContext::now` advances only on `flush` and `service_intervals`, and that an intentional overlap is permitted with `OverlapPolicy::Allow` or a stacking parent.
- **Fixed:** a color picker edit that still describes the bound color, such as a hue step on a grey, no longer rewrites the binding with a value rounded through HSV. A saved hex or channel field now writes exactly the color it parsed.

## 0.3.9–0.3.17 (2026-10-19): Live data, commands and the mixer example

Rows can stretch to their full height, parameters gained a power mapping, and errors, lookup and commands became more convenient. Geometry validation stopped producing false reports before the first viewport. The `live_mixer` example ties these together with a producer thread, level meters and parameter sinks.

- **Added:**
  - `ParameterMapping::Power(PowerExponent)` maps a position to `minimum + range * position^exponent` over any finite domain. `PowerExponent` must be finite and within 0.1 to 10 (`ParameterError::InvalidExponent`).
  - `MenuItem::on_change` reports user writes of toggle and radio rows. Choosing an already selected radio row no longer writes its value again.
  - `Container::background_role_signal`, a bound theme fill that repaints without layout.
  - `Icon::Pause`.
  - `CaptureTarget::window` and `CaptureTarget::region`, built from a `NativeWindowId`.
  - `Button::command`, and `KeyChord::named` for a chord of one named key.
  - In an application callback, `?` converts a `WorkspaceError`, `WindowError` or `CaptureError` into `RuntimeError::Application`.
  - The `live_mixer` example: a bounded command queue, `series_bridge` levels in `LevelMeter`s, non-blocking parameter sinks that fault when full, Retry through `retry_outcome`, an undo history refreshed through a mailbox, and a saved workspace.
- **Changed:**
  - A `Row` with `Align::Stretch` fills its allocated height instead of its tallest child's height, so a vertical `Slider` or `LevelMeter` can span a whole strip. A root row with `Stretch` fills the window.
  - Geometry validation runs only after a layout with a viewport that has area. `Runtime::validation_report` is `pending` until then, and while any window has pending updates or layout.
- **Breaking:** `Runtime::find_address(..)` → `Runtime::find(..)`, whose inspection path is passed without its root segment. The old full internal path lookup `Runtime::find(..)` → `Runtime::find_path(..)`.

## 0.3.2–0.3.8 (2026-10-18): Improvements for application authors

This range reworked binding conventions and added value-driven children and flex layout in rows and columns. It also added selection notifications, background work, interval timers, application-lifetime resources and a desktop build without wgpu.

- **Added:**
  - `Signal::update`, `Signal::toggle` and `Signal::set_changed`. A `Signal` dereferences to its `ReadSignal`, and builders accept `&signal` through `Into`.
  - `IntoElement::key` keys a component in place, as in `Label::new("Ready").key("status")`, and is in the prelude.
  - `Dynamic`, `Show` and `Each` describe children from a binding, with a `DescribeContext`. They detect a new value by its write counter, so values need not implement `PartialEq`.
  - `on_selection_change` on `VirtualList`, `Tree` and `Table` reports a `ListSelectionChange` with its `ChangeOrigin` after the flush settles.
  - `Element::with_grow`, `Element::spacer` and `MeasureContext::grow`. `Row::justify`/`Column::justify` take a `Justify`, and `align` takes an `Align` that includes `Stretch`. The defaults keep the previous layout.
  - `Runtime::keep_alive`, `Runtime::spawn` with `BackgroundTask::cancel`, and `Runtime::MAX_BACKGROUND_TASKS`.
  - `Runtime::start_interval` with `IntervalTimer::cancel`, `interval_deadline` and `service_intervals`.
  - `Runtime::last_failure`, which the native application's default error report includes.
  - New errors: `RuntimeError::BackgroundFull`, `BackgroundSpawn`, `BackgroundPanicked` and `IntervalsFull`.
  - `TextField::on_binding_refusal` and `TextArea::on_binding_refusal` report when a value the application wrote is refused and when an acceptable value ends the refusal.
  - The `desktop-cpu` feature builds `App` with the CPU renderer through softbuffer and without wgpu (use `default-features = false`). The default `desktop` feature now enables `gpu`, which builds on the new `native` feature; `native` alone has no renderer and refuses to compile.
- **Changed:**
  - `LimitError` and `ResourceKind` now live in `pert-ui-runtime` and exist in every configuration.
  - `VirtualList` and `Tree` key each row with the source's key, so `ListItems::build` and `TreeItems::build` may use any key.
- **Breaking:**
  - `Signal::set` returns `Result<(), RuntimeError>`. Use `set_changed` for the old changed flag. `FieldHandle::set` and `ZoomController::set` are split the same way.
  - `X::new(signal.clone())` → `X::new(&signal)`, and `signal.read_only().map(..)` → `signal.map(..)`.
  - A custom component's own `key(&self)` method called through `&mut self` now conflicts with `IntoElement::key`. Call it as `Self::key(self)` or rename it.
  - `MenuItem::enabled_signal` → `MenuItem::enabled`, which takes the same binding.

## 0.3.1 (2026-10-18)

This release has no library changes. Repository: the facade's integration tests are grouped by area into a few test binaries, and CI builds without debuginfo or incremental caches.

## 0.3.0 — first prerelease (2026-10-15)

First public preview of pert-ui, a Rust desktop GUI library with retained
components, general controls, typed parameters, reactive bindings, inspection,
workspace persistence and a native gallery. The public facade supports GPU
rendering and optional CPU rendering and software presentation.

The API may change before 1.0. The libraries have not been published to a
registry.
