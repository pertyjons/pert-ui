# Component gallery

Run `cargo run -p pert-ui-gallery` from the repository root. The app uses the public
`pert-ui` facade and `pert-ui-extras` and supplies content, actions and bindings. Visual
spacing, fonts, focus navigation, scrolling and scheduling use library defaults.
Example stages have explicit sizes so several independent layouts can share a page.
The page list at the left holds every page by category; the status bar stays below
the page. The window opens at 1280 × 800 logical pixels, which shows a page at its
full width beside the list; the window system may clamp that to a smaller screen. A window narrower than 720 logical pixels shows the list over the page
when asked. Each page retains its own scroll position. Fixed views intentionally
clip content below hard size minima; they do not move the frame to reveal controls
outside it.

For examples of `DataSource`, compare [Collections](src/pages/data.rs)
(shared selection across a list and a sortable table), [Choices & toggles](src/pages/controls.rs)
(filtered and sorted options) and [Tool windows](src/pages/layout/tool_windows.rs)
(a tree built from parent keys).

In **Large documents**, edit [VBlank.ReadMe](assets/VBlank.ReadMe), a guide
to vertical blank interrupts on the Amiga. Undo the edit to restore the
margin warnings. The gallery appends a simulated counter trace for scrolling.

In **Property grid**, change the channel settings and watch the synthetic
waveforms. Use the power and eye icons in the preview corners to toggle
processing and visibility. They share the grid values and accept keyboard
focus. Press Enter or leave the field to apply Voices and Offset. Drag
the divider between a label and its editor to resize both grids.
Change the name to light the left corner dot by Check.
Clear the field to light the right one too. The button stays in place.

In **Knobs & sliders**, drag the horizontal slider under **One parameter,
three readings**. Preview follows the pointer while Base stays put until
release. Effective follows the preview unless the host holds it at 25%.
Drag fader A to see the same parameter on the Orbit dial.

In **Knobs & sliders**, type 110 in **Working range**. The dial moves
beyond the inner arc. A value of 121 is outside the parameter.

Try **Price interval** on **Knobs & sliders**. Move the selection to
the right edge to change 20–60 to 60–100. The tooltip previews the price
in dollars. The label uses the same format after release. Escape rolls back
the preview. **Reset price** restores both endpoints on the current scale.

In **Knobs & sliders**, click the bars in **Wheel and touchpad experiment**.
Try a wheel click and a slow touchpad swipe. Compare the upper bar (one step
per vertical event) with the lower bar (one per 40 logical pixels). Shift
uses tenths. The upper bar follows the default for focused numeric controls.
Home resets both. Tab away to let the page scroll again.

In **Knobs & sliders**, try **Expand the range by typing**. Type 10 and
press Enter to lower the slider minimum. In **Collections**, press the
same tree name twice. The row counter advances even when selection stays put.

Start **Level & trace**. The gauge shows the latest waveform sample
above the track and the level below, with colored bands near both ends.
Compare them with the peak meter above it.

## Finding your way

**Start here** is for a first visit. *Welcome* asks what you want to build and
leads to the pages that show it. A tube scroller with a rippling reflection starts
automatically and stops requesting frames when out of view. Select
**Settings › Motion › Reduced** for a still star field and PERT-UI title.
*Compose a view* shades changed lines and
marks them in the margin as you switch steps. *Give it state* compares APIs
by use case under **Which one do I use?** In *Build your own*, change the
star rating and step through the methods to see how each one contributes
to the same control.

Type in the field above the page list (Ctrl+K, Cmd+K on macOS) to find a page by its
title or by a component's name, such as `MultiSelect` or `FileDialog`; Down moves into
the list. Ctrl+B (Cmd+B on macOS) shows or hides the list. **Help › Search the
gallery** also finds buttons, texts and values on every page.

Every page has the same parts:

- **The heading** says what the components are for, names them as they are named in
  code, suggests a first action and links to related pages. The button beside the
  title opens the page in a window of its own; pressing it there, or closing that
  window, brings it back.
- **A workbench**, titled *Build a …*, on the pages of the common components. Change
  the options and watch the preview and its code change together; **Copy** puts the
  code on the clipboard. The tests compile this code and compare what it builds with
  the preview.
- **Examples** in cards. **Code** below an example unfolds the source it was built
  from: the values it depends on, its elements and the helpers it calls. The listing is
  cut from the gallery's own source through the place that built the card, so it is
  what runs. **How it works** unfolds details that are not needed to try the example.

In the layout workbench, green shows spare space and gold marks gaps.
Try **Let Two grow** to see where the spare width goes. In the split
workbench, gold marks the minimum size of each pane. Scroll views shade
edges with more content beyond them. **Physical keys** shows US key
positions and reports the last event even for keys outside the diagram.
Reduced motion keeps the held highlights and skips the brief flash.

Source listings use a read-only `Document` with syntax colors and line numbers.
Long lines wrap, keeping one number per source line. Select text and press
Ctrl+C (Cmd+C on macOS) to copy just that selection. **Copy** takes the whole
current listing. Neither action includes the line numbers or margin marks.

The card, the workbench and the listing are in [card.rs](src/card.rs) and
[code.rs](src/code.rs). A new example made with `section` gets its listing without
further work; a file that builds examples is named in `code.rs`. After changing a
workbench's code, regenerate the compiled copies and review their diff:

```sh
GALLERY_RECIPES=overwrite cargo test -p pert-ui-gallery recipes
```

## Pages

| Category › page | Launch key for `--page` | What to try |
|---|---|---|
| Start here › Welcome | `welcome` | Choose what you want to build, or open Vector graphics under Signals and controls to play the waveform. |
| Start here › 1. Compose a view | `compose` | Choose a step. Marks beside the line numbers show what changed. |
| Start here › 2. Give it state | `remember` | Type a name and press Add. The list, the count and the button follow the same two signals. |
| Start here › 3. Build your own | `build` | Hover over a star and slide to another for help. Click to rate, or focus the rating and press the arrow keys. Then step through how it is made. |
| Layout & navigation › Rows, columns & grids | `layout` | Choose Row, let Two grow and change Justify. Watch the space move and the code follow. |
| Layout & navigation › Split panes | `splits` | Choose a sizing rule, then drag the divider. Lock it and try the same drag again. |
| Layout & navigation › Nested regions | `shells` | Resize an edge and watch the center adjust. Lock the edge and try the same drag again. |
| Layout & navigation › Scrolling | `scroll` | Tab to a control below the viewport and watch the scroll area reveal it. |
| Layout & navigation › Sections | `sections` | Type a note and collapse its section. Expand it again to find the same draft. |
| Layout & navigation › Transforms | `transforms` | Zoom the canvas at the pointer. The controls on the cards remain interactive. |
| Layout & navigation › Direct manipulation | `manipulation` | Drag the card, then scroll down to select and align tiles. Zoom in to pan with the overview. |
| Layout & navigation › State & tabs | `state` | Increment a counter, switch tabs and return. The view remembers its value. |
| Layout & navigation › Navigation | `navigation` | Follow a link to a hidden control, then use the history arrows to revisit a page. |
| Layout & navigation › Breadcrumbs | `breadcrumbs` | Open a parent folder in either breadcrumb. Both paths follow the same location. |
| Layout & navigation › Physical keys | `keyboard` | Focus the key area and hold two keys together. Moving focus away clears the held keys. |
| Controls & forms › Buttons | `buttons` | Turn off Frame, then press the preview and the Frameless example. Both update the same count. |
| Controls & forms › Choices & toggles | `controls` | Under One value, different controls, change the dropdown and watch the radio group follow. |
| Controls & forms › Chips & multiple choice | `chips` | Choose an instrument in each popup and close with Escape. Which changes are saved? |
| Controls & forms › Text input | `editing` | Choose Password, write something and show it. Then limit the length and write past the limit. |
| Controls & forms › Large documents | `documents` | Type in the editor and watch the preview. Select across paragraphs, copy and undo. |
| Controls & forms › Number entry | `numbers` | Type 11 and press Enter: it is outside the range and refused. Press Escape to get the saved value back. |
| Controls & forms › Knobs & sliders | `input` | Under One parameter, three readings, turn on the overlay and drag a knob. Press Escape before releasing. |
| Controls & forms › Parameter families | `families` | Edit a value and use Undo. The host records committed changes across control types. |
| Controls & forms › Field status | `fields` | Leave the name empty and press Check. The editor receives focus and displays the reason. |
| Controls & forms › Adaptive forms | `forms` | Drag the divider while editing a field. The columns reflow and the draft survives. |
| Controls & forms › Sign-in form | `sign-in` | Enter a short user name and submit it. Revert clears the refused draft. |
| Controls & forms › Property grid | `properties` | Change the interpolation mode, voice count or color and watch the channel preview. |
| Controls & forms › Color controls | `colors` | Edit the hex value or drag in the picker. Both views show the saved color. |
| Controls & forms › Toolbar | `toolbar` | Turn on Narrow preview and open More. Change the session name, then restore the full width. |
| Controls & forms › Control matrix | `matrix` | Edit the Default column in State matrix and compare the same values across all three states. |
| Menus, windows & feedback › Menu bar | `menus` | Use View to hide the grid and zoom in on the mountains. F10 focuses the menu bar. |
| Menus, windows & feedback › Popups & help | `popups` | Move between compass tiles and pause on each to reposition the help. Try Escape in the popover. |
| Menus, windows & feedback › Dialogs & notifications | `surfaces` | Open the view dialog. Try editing the title, then tint the paper. |
| Menus, windows & feedback › Floating windows | `windows` | Drag Out-1 and resize its frame. Open Code below the workspace to see how the panels share a layer. |
| Menus, windows & feedback › Tool windows | `tool-windows` | Open Search from the left stripe and pick a result. Then untick Toggle and try the stripe again. |
| Menus, windows & feedback › Progress | `progress` | Choose a status and change the steps done. Then start the task below and cancel it halfway. |
| Lists, tables & files › Collections | `collections` | Click Game or Composer to sort the table. The same soundtrack stays selected in both views. |
| Lists, tables & files › Tracker pattern | `tracker` | Click a note and move with the arrow keys. Hold Shift to extend the selection across channels. |
| Lists, tables & files › File browser | `files` | Open a folder in the sample library. Slow listing lets you see late results being discarded. |
| Lists, tables & files › File dialog | `file-dialog` | Try Open files to select several samples. Reopen the same request to see the last accepted folder. |
| Lists, tables & files › Drag & drop | `dragdrop` | Drag a track from one list to the other. Use the copy modifier to keep the original. |
| Lists, tables & files › Virtual list | `virtual` | Jump to entry 50,000 and watch the mounted count. Pick a row, then try Follow / resume and Append 10. |
| Text, graphics & appearance › Typography & drawing | `text` | Choose a style and a color, then compare how a long text is cut. |
| Text, graphics & appearance › Fonts & icons | `fonts` | Change the default font, inspect a truncated label and compare icons inside rich text. |
| Text, graphics & appearance › Themes | `theme` | Compare semantic colors, panel edges and resize boundaries. |
| Text, graphics & appearance › Images | `images` | Switch from Wide to Tall to see which edges Cover crops. Try Square to make all three images match. |
| Text, graphics & appearance › Vector shapes | `shapes` | Compare the joins, caps and shadows, then zoom to inspect their edges. |
| Text, graphics & appearance › Shadow editor | `shadow-editor` | Choose Glow and set Blur radius to zero. The preset switches to Outline. |
| Text, graphics & appearance › Gradients | `gradients` | Move the sun and change the sky in Horizon, then compare linear, radial and sweep gradients below it. |
| Text, graphics & appearance › Level & trace | `meters` | Start the producer and see one waveform drawn in several ways. Compare the latest samples on the gauges with the held peak on the meter. Scroll to Linked measurements to compare the same time across plots and inspect a logarithmic frequency response. |
| Animation › Pixel effects | `pixels` | Click the plasma and press Space to cycle palettes, then press 2 to fly through the tunnel. |
| Animation › Vector graphics | `vectors` | Click the wave and drag up to increase its amplitude. Press Space to change colors. |
| Animation › Scrollers | `scrollers` | Edit the greeting, then click the preview and hold Up to deepen the wave. |
| Animation › Particles | `particles` | Click the stars and hold Space for warp speed, then press 2 and Space for a ripple. |
| Tools & runtime › Workspace | `workspace` | Move the divider, then choose Restore to bring back the first capture. |
| Tools & runtime › Profiler | `profiling` | Use another page and return. Compare self time across operations. |
| Tools & runtime › Debug overlay | `overlay` | Choose Validation issues and arrange the sample wrongly to see the affected bounds. |
| Tools & runtime › Static & live | `live` | Run, reset the profile and read counts. Toggle a checkbox and read again. |
| Tools & runtime › Text rendering | `text-rendering` | Change text rendering mode, scroll the sample and compare letter edges at the same zoom. |
| Theme editor › Presets | `theme-presets` | Press a theme to try it, or make one from a color of your own. |
| Theme editor › Palette | `theme-palette` | Choose a color on the left and change it on the right. The gallery changes as you edit. |
| Theme editor › Surfaces & gradients | `theme-editor` | Choose a surface, then pick a look or drag the handles. The gallery changes as you edit. |
| Theme editor › Shape & measurements | `theme-metrics` | Change a value and watch the diagram above it. Switch density to compare your settings. |
| Theme editor › Typeface & glyphs | `theme-type` | Select Settings and search for folder. Preview a match, apply it and try Restore glyph. |

For a custom in-place editor, see the public
[DraftEditor example](../../crates/widgets/src/text/text_fields/draft.rs).
The Text input and Sign-in form pages demonstrate the ready-made editors.

For alignment checks, narrow **Sample** after sorting it on **Lists, tables & files ›
Collections**. Its heading should stop before the sort arrow. Drag from **Sample** across
several rows or extend with Shift and the arrows. Check the row and column
counts below the table. Scroll right to edit **Note** and check that the
**Sample** heading and values stay aligned on the left.
If fewer than 40 logical pixels would remain, Sample scrolls with the other columns.
Resize the window
and post an actionable notification on **Menus, windows & feedback › Dialogs & notifications** to
see its buttons stack in a narrow viewport. On **Controls & forms › Control matrix**, compare
the tall field with the button beside it. On **Controls & forms › Toolbar**, compare
inline captions, values and units before and during value editing. Hover a
movable tab in the nested strip on **Layout & navigation › State & tabs** to compare its title
and detach icon.

For hover feedback, sweep the pointer over sliders and inline values on
**Controls & forms › Knobs & sliders** and **Controls & forms › Toolbar**, fields on
**Controls & forms › Text input**, rows and header grips on **Lists, tables & files › Collections**,
tab overflow arrows on **Layout & navigation › State & tabs**, notification action and
dismiss buttons on **Menus, windows & feedback › Dialogs & notifications**, and window title and
corner grips on **Menus, windows & feedback › Floating windows**. The expander in the tree on
**Lists, tables & files › Collections** highlights independently of its row.

The **Animation** pages open on a still frame. Click the preview to play
and take keyboard focus, or Tab to it and press P. Hold several arrows,
Shift and Space together, or drag to steer. The key strip shows held
controls. With the preview focused, 1 and 2 switch effects, P toggles
playback, R resets the effect, F changes the preview height and Escape
restores the smaller size. The greeting on **Scrollers** is editable.

**Vector graphics** opens on the waveform from the Welcome card. Drag
horizontally to change speed or vertically to change amplitude. The arrow
keys do the same. Space cycles palettes. Open **Waveform drawing code** for
the sampled paths, gradient fill and moving highlight. Press 1 to rotate a
wireframe, 2 to twist it or 3 to return to the wave.

These original effects borrow from the Amiga demoscene. The vector previews
use `Painter` directly. The other previews generate complete
320 × 256 RGBA frames and scale them with nearest-neighbour sampling.
Open **Code** to see how the preview requests frames with `animate()`.

Settings › Motion › Reduced stills the Animation previews and the Progress
page's indeterminate bar and spinner. They then schedule nothing.

Press Ctrl+Shift+P (Cmd+Shift+P on macOS), or choose Help › Show all commands,
for the command palette: type to filter the gallery's commands, move with
Up/Down and run one with Enter. Its "Go to" commands open pages across
categories; Escape clears the query and then closes the palette.

Press Ctrl+Shift+F (Cmd+Shift+F on macOS), or choose Help › Search the gallery,
to search the gallery's content and commands in one list, each row labelled
Page, Content or Command: type a button's text, a label or a field's value from any
page, including pages and sections that are not shown, and press Enter to open
the page and focus it.

Use Tab/Shift+Tab to traverse controls and Enter/Space to activate buttons. Focused
tab strips use Left/Right/Home/End; Ctrl+Tab or Ctrl+Shift+Tab switches from content.
Tab-title overflow has arrow buttons and wheel scrolling. The gallery's tab strips
are detachable; see "Detaching tabs" below. Dividers support dragging
or arrow keys (Shift makes larger steps); release commits and Escape cancels.
Scroll viewports support wheels, arrows, Page Up/Down and Home/End as applicable.

The scheduled sample is stopped initially. Starting it requests one shared-runtime
wake every 250 ms while visible; a highlighted cell advances on presentation
updates, including visibility changes, rather than counting wall-clock intervals. Hiding
its View or choosing another page suspends work. Stop it to return to a settled
UI without scheduled sample wakeups. This is a lifecycle example, not a meter,
oscilloscope or performance benchmark.

`cargo run -p pert-ui-gallery -- --headless` runs the parameter, key and inspection
protocol example without opening a window and exits with status 1 when one of its
contracts does not hold; CI runs it that way. `--help` lists every mode and wins over any other argument; an
unknown or second mode argument is otherwise a usage error with status 2. `cargo test -p pert-ui-gallery` mounts
the same tree as the GUI and exercises all pages, nested state, lock controls,
scroll-to-focus, scheduler suspension and parameter actions through public APIs.
Readouts of a value are `Label`s bound to the value mapped to text. The receipt
readout, which follows a status held inside the latest receipt, the key area,
scheduled sample, Painter canvas and the Static & live visuals are local consumer
examples, not new library widgets.

The gallery covers implemented visual components; it does not make unimplemented
widgets available. The synthetic static/live workload and its evidence are described
in [the workload record](../../docs/verification.md). Its visuals are
consumer components over the library's series bridges and sources; the Level &
trace page shows the library's own `Trace` and `LevelMeter` on the same sources.
Host-only operations such as keyed tree reconciliation and owned inspection are
also covered by public library tests; the native gallery does not supply a tree
editor or a remote inspection service.

The manual CPU probe covers 120 split moves followed by clicking a row in
the page list. It includes the demo's enabled profiling overhead:

```sh
cargo test -p pert-ui-gallery split_drag_timings -- --ignored --nocapture
cargo test -p pert-ui-gallery --release split_drag_timings -- --ignored --nocapture
```

It times direct runtime input, layout and display-list construction separately;
it excludes the native motion coalescer, GPU work and presentation. Timing values
are diagnostic, not test thresholds. A regular regression also nearly collapses
each content-sized pane, switches pages by pointer and checks retained sizing and
parameter interaction.

The gallery's own `MenuBar` holds its settings and information, with the
pert-ui mark leading its title row: the mark follows the theme mode and, like
**Help › About**, opens the About dialog when clicked or activated with Enter or
Space (it follows the button that shows and hides the page list). At the right end of the bar, back and
forward arrows move through the pages visited, as in a browser, and the clock
icon lists them with a search field; Alt+Left and Alt+Right (Cmd+[ and Cmd+]
on macOS) and the mouse's side buttons do the same. Opening a page yourself,
or through a palette's Go to command, is a visit; returning to one is not, so
forward still leads on afterwards. **Settings ›
Theme** switches Dark/Light, **Settings › Density** switches
Compact/Standard/Comfortable, **Settings › Motion** chooses full or reduced
motion, **Settings › Text rendering** switches between the original and
phase-aware line mask, **Settings › Debug overlay** outlines validation issues or component
boxes, and **Settings › Library language** switches the library's own words
(menu items, placeholders, names, messages) between English and a small
Swedish table while the gallery's own texts stay English. Each current choice
carries a radio dot that follows its setting, including settings changed by a
Workspace restore. Text rendering is runtime-local and is not saved in the
workspace document. **Help › About** opens a dialog with the version, license
and repository, and **Help** also opens
dialogs on keyboard shortcuts and on using the gallery. F10 reaches the bar from
focused content. Zoom controls (−, +, reset to 100%, and the current percentage)
sit at the right end of the status bar. Zoom ranges from 75 to 200%. When
space is tight, the status hint moves into the overflow menu so the zoom
controls stay visible. The Themes
example displays semantic accent roles. In Theme editor › Presets you can
apply a theme or seed both palettes. Switching mode preserves overrides separately
for each mode.

The **Theme editor** pages change the whole gallery as you edit. They
share one toolbar: choose the mode to edit, undo and redo, or restore the
mode's built-in theme. Undo covers presets, colors, fills and measurements, and
returns to the mode or density where the change was made. A drag is one step.

**Presets** shows ready-made themes as small previews; press one to try it. Each
selects its own light or dark mode. The flat examples draw on the [Dracula palette](https://draculatheme.com/contribute)
and [VS Code Light Modern](https://github.com/microsoft/vscode/blob/main/extensions/theme-defaults/themes/light_modern.json).
Nord takes its background, text and accent from the
[Nord palette](https://www.nordtheme.com/docs/colors-and-palettes) and generates the rest.
Classic Aqua uses a blue gloss inspired by early macOS. **Make a theme from one
color** applies a seed to both palettes as you pick it.

**Palette** groups the colors by use. Choose a color on the left and change it on
the right, with the contrast against its text or fill beside it. A dot marks a
color that differs from the built-in one.

In **Surfaces & gradients**, first choose what to style. A family button, such as
**Buttons & choices**, styles its states together, except the disabled ones, which
are styled by themselves. A swatch styles one state
alone, and a dot marks the states with a fill of their own. The editor then shows
the fill that surface has now:

- **Automatic** follows the family, or the palette color where there is no family
  fill. **Solid**, **Linear gradient** and **Radial gradient** give the target a
  fill of its own. Switching between them keeps the colors.
- The looks, from **Flat** to **Fade**, are complete fills to start from. They
  follow each state's own color, so hover and press stay visible.
- Drag the handles on the preview to aim a linear ramp or to place and size a
  radial one. A handle outside the preview waits at its edge. With the preview
  focused, Space chooses a handle and the arrow keys move it.
- **Across**, **Down** and **Diagonal** span the surface. **Fixed angle** keeps the
  same angle and pixel length on wide buttons and tall panels. **Free** is what a
  dragged handle leaves.
- Click the color bar to add a color, drag a handle to move it and press Delete to
  remove it. With the bar focused, the arrow keys move the color and choose
  another, and Enter adds one. Escape takes back an unfinished drag.
- A color comes from the surface itself, made lighter or darker, from the palette,
  or from a picker. Only the first keeps a family's states apart by itself.
- **Exact values and blending** holds the same placement as numbers, the
  interpolation space and what happens beyond the ends.

A warning appears when the text of a surface is hard to read on one of its colors.
**Let them follow** removes the states' own fills from a family. **Use this fill
on** copies the fill to another family, or to every surface, where it replaces the
states' own fills. The live sample has working controls to hover and press.

**Shape & measurements** edits each measurement in place for the active density.
Each diagram follows the values below it. Try increasing Corner radius, then
compare the border and focus outlines. In Spacing, the distance between the
two groups follows Section gap and the space between lines follows Item gap.
The picker is drawn at one third of its size. Large values can extend past
the preview edges without changing the saved measurement.
**Typeface & glyphs** assigns fonts to text roles and custom font glyphs to
icon roles. Choose a tile to target a role. Search the symbol list or type any
character present in the registered font into Glyph character to preview it.
**Use this glyph** updates the role throughout the gallery. **Restore glyph**
returns it to its default.
Font and icon changes have their own restore actions outside the undo history.

The Themes page also compares nested/untitled/frameless groups, a content Divider,
and fixed versus draggable boundaries. Page margins and section gaps follow the
active theme. Tests exercise every color/density combination at 75, 125 and
200% zoom, plus retained state and the actual menu and zoom actions.


## Detaching tabs

These tab strips use `Tabs::detachable(true)`: the nested retained views on
**State & tabs** and the General/Editor strip inside the Properties floating
window. A gallery page detaches through the button beside its title instead, with
`Runtime::request_detach`. Hover a title: the pointer becomes a
move cursor and a dimmed "open in new window" marker appears in the slot every
title already reserves, so nothing shifts. Press and drag off the strip, more than
eight logical pixels if downward: a drag session starts and the title follows the
pointer.
Release anywhere nothing takes the drop, over other content or outside the
window, and the native host opens an independent decorated window with that
retained view. While the drag is outside the strip the source title already reads
as an emptied outlined slot, so you can see what the release will do. Back over
the strip the cursor shows that nothing can be dropped there and a release keeps
the tab; Escape, hiding or focus loss cancel.

A detached tab keeps its place in the strip as that emptied slot with a dimmed
title and an accented marker, so detached and docked tabs never look alike. The
detached view keeps its incarnation, local state, bindings and scheduling; no
content is duplicated and the strip selects a remaining tab. Its title matches the
tab title. Closing the detached window re-docks the view, the default close policy.
Pressing an already detached title activates its window instead. The OS places the
new window, and dragging it back onto the strip is not implemented. Detaching
inside a floating window moves the view to a native window, not to another
in-view window.

Nothing is detachable by accident. A strip offers the gesture only because the
gallery calls `Tabs::detachable(true)`, and one nested retained view on
**State & tabs** calls `Tab::detachable(false)`: its title keeps a marker-free slot
and never leaves the window, while its neighbors can.

Tabs are not the only detachable unit. **State & tabs** has a "Detach a single
view" section whose button, or Primary+D, moves an ordinary `View` into its own
window through the same public request; its counter keeps counting there, the
readout reports the window operation, and closing the window docks it again.
Asking a second time reports the existing window instead of duplicating content.
The protected `View` beside it sets `Element::with_detachable(false)`, so "Try the
protected view" makes the identical request and the footer reports the refusal.

`cargo run -p pert-ui-gallery -- --multi-window` runs the separate three-window
fixture with application commands, per-view commands and held input.

## Reordering tabs

The nested retained views on **State & tabs** are also `Tabs::reorderable`. Drag a
title along the strip: a Primary line marks where it would go, and resting over
an overflow arrow scrolls the titles. With the strip focused, Alt with Left or
Right moves the selected view one place. The gallery owns the order, edits it in
the callback and describes the strip again; each view keeps its key and its
count. Dragging a title off the strip still detaches it, except for the one that
forbids it.

## Floating windows

The Floating windows page contains three overlapping windows: Out-1 controls, Properties
with nested tabs/split/editor/dialog, and a fixed undecorated tool palette with a
custom drag bar. Drag titles to move and use bottom-right grips to resize. The
Out-1 resize permission can change live. Minimize/restore preserves content state;
Restore minimized acts on surviving windows. Close removes that incarnation;
restart the gallery to recreate closed windows. Title buttons/menus remain ordinary
widgets. Focus a frame and use Alt+arrows to move or Alt+Shift+arrows to resize.


## Workspace and Profiler

Workspace captures the gallery layout the first time you open the page. The
numbered Document editor holds the whole capture in memory. Change the split
or tab and choose **Restore** to apply the visible text. Invalid text leaves
the layout alone. Visiting another page keeps edits. **Capture** replaces
the document with the current layout.

Profiler reads a snapshot on entry and when you use its controls. Rows show
the operations with the most self time first. Each bar compares that row's
self time with the largest in the snapshot. Total includes nested work, so
adding totals would count some work twice. Times include UI-thread waits.
Scroll horizontally for component names on narrow screens. **Pause** stops
recording, **Enable** resumes it and **Clear** discards the measurements.

## Static/live acceptance workload

Choose **Run**, then **Reset profile** to enable recording and clear the
shared profiler. **Read counts** samples paint calls since the last reset.
Leave the pointer over the button and read again to see the trace and meter
counts increase while the checkbox count stays still. Toggle a checkbox to
see that count change too. Hover and focus can also repaint controls.
The readout stays fixed between requests. If the profiler omitted scopes,
reset it before comparing counts.

The Static & live page starts paused. Its 1,000 standard checkboxes each own an
independent boolean binding; the scroll viewport keeps normal control hit sizes.
Only a subset fits on screen at once. A producer thread publishes a repeating
synthetic signal into two public series bridges, a waveform and a level, while
the Run toggle of this page or of Level & trace is on, and is parked otherwise,
so stopped pages wake nothing; the gallery joins the thread when it exits. The
trace and meter subscribe to the runtime's sources over them, and the runtime
drains at the 60 Hz presentation schedule only while a visible subscriber
exists. The meter holds its peak by folding the level items it has not folded
yet, which is the widget's own policy rather than a service of the bridge. Stop
unsubscribes, so nothing is drained; hiding the visuals or the tab does the same,
and returning discards what arrived unseen and continues from current items,
reporting the loss. The checkbox states are preserved throughout.

The scope retains the grid, shaded backdrop and inset edges separately.
The trace draws up to 512 samples in one gradient stroke. Each reported
gap starts a new subpath, and a lone reading appears as a dot. The meter
lights segments on a fixed color scale and fills the last segment to the
measured level. Both displays use a dark background in either theme.
A synthetic clock on an ordinary thread supplies the samples.

```sh
cargo run --release -p pert-ui-gallery -- --live-benchmark
cargo run --release -p pert-ui-gallery -- --live-smoke
```

The first command measures 300 deterministic frames through the same public tree,
reports update, reconciliation, layout, measure/arrange, text, drawing and shared
composition separately, then checks 30 real seconds of headless quiescence.
The native smoke opens that tree, runs the visuals for five seconds and then
stops their deadlines; leave its controls untouched to measure native idle and
close the window afterward. The five-second limit applies only to this smoke
mode. The normal gallery remains interactive with explicit Run and Show controls.
See the workload record for native tracing instructions, results and limitations.

Older gallery workspaces are translated by page key on import. When two formerly
separate strips now share a category, the visible selection takes precedence,
followed by the selection of the original category that still owns that family.
New pages use their defaults.

## Native workspace restart check

Run these as separate processes in a supported desktop session. The first opens
an actual gallery with changed theme, density, zoom, tab selection and split
preferences, waits for presentation, writes the document and closes. The second
mounts a fresh gallery, restores it, presents and compares a new capture with the
saved document. Each fails on incomplete restoration or component errors.
Choose a new path: save refuses to overwrite an existing file.

```sh
cargo run --locked -p pert-ui-gallery -- --workspace-check-save /tmp/pert-workspace.txt
cargo run --locked -p pert-ui-gallery -- --workspace-check-restore /tmp/pert-workspace.txt
```

Use a writable native path on Windows. Let the test close its own window and do
not interact during the check: input context loss can cancel its three-second
completion timer. An early manual close reports an incomplete check. This is a
scripted restore/presentation check, not a test of physical IME, monitor changes
or all manual input. Platform evidence lives in the workspace persistence note.

`--interaction-check` opens the gallery in a native window and drives named
targets on its pages one step at a time: the menu bar's brand mark and history
arrows, the command palette and content search shortcuts, a chip removal, the
search field, the concealed password field and its reveal, a knob drag, a
collapsible section, a tool window (expanded, floated through its options
menu, moved by its header, resized by its corner grip, opened in its own native
window and returned to its stripe by closing that window) and a collection
filter. Each step injects
its input, waits for a painted frame and one step interval, then checks the
page; the run fails on an error, a validation issue or anything still
scheduled at the end. Input enters at the runtime's native entry points, not as
window-system events. `cargo run --locked -p pert-ui-native-checks` runs it with
the other native checks; do not interact with the window while it runs.

```sh
cargo run --locked -p pert-ui-gallery -- --interaction-check
```

With the `mcp` feature, `--mcp` serves the native gallery to the MCP client that
started it, and the binary `pert-ui-gallery-mcp` does so without a window. The
web gallery is built without this feature.

Call `gallery_pages` with `{}` to list the page keys, then `gallery_open_page`
with e.g. `{"page":"state"}`. This leaves the Back and Forward history alone.
Use `ui_inspect` to see the page's controls. The headless gallery allows
floating panels inside the interface but cannot open separate windows or
restore a layout that needs them. See [pert-ui-mcp](../../crates/mcp/README.md).

`--cpu` opens the native gallery with software rendering: every frame is drawn
by the CPU renderer and presented without a GPU device, and the window title
says so. Everything else behaves as in the GPU gallery, more slowly.

```sh
cargo run --locked --release -p pert-ui-gallery -- --cpu
```

`--screenshot [--scale N] [--theme NAME] PAGE TARGET PATH` writes a PNG of
the gallery without a display or GPU. It mounts the gallery headlessly at
1280×800 logical pixels and scale `N` (default 1). It shows `PAGE` (a page key
such as `tool-windows`, or `-` for the first page) and asks for a capture through
the public capture contract, which the CPU renderer answers. `TARGET` is `window`,
`region:X,Y,WIDTH,HEIGHT` in logical pixels, `path:KEY/KEY/…` for an
addressable key path, or `key:KEY` for the one shown component with that key,
found through inspection and scrolled into view when the page has only one.
`--theme` installs a theme before the gallery mounts: `dark`, the built-in
dark theme and the default; `light`, the built-in light theme; `violet`, the
dark palette made from the Violet seed color; or `dracula`, `nord`, `code` or `aqua`,
the Presets page's Dracula, Nord, VS Code Light Modern and Classic Aqua themes. The printed line
names the captured region and whether it was clipped. An AI assistant or a
script can use it to look at a page or a single component:

```sh
cargo run --locked -p pert-ui-gallery -- --screenshot tool-windows window window.png
cargo run --locked -p pert-ui-gallery -- --screenshot --theme violet toolbar window toolbar-violet.png
cargo run --locked -p pert-ui-gallery -- --screenshot --theme light matrix window matrix-light.png
cargo run --locked -p pert-ui-gallery -- --screenshot --scale 2 tool-windows key:tool-stage stage.png
cargo run --locked -p pert-ui-gallery -- --screenshot - region:0,0,640,200 top.png
```

## Shadow editor

Open **Text, graphics & appearance → Shadow editor** or start directly on that
page:

```sh
cargo run --locked -p pert-ui-gallery -- --page shadow-editor
```

Choose **Box** for an outer shadow or **Inner** to shade the inside of a
rounded box. Try **Glow** for an even rim or **Lifted** for a soft shadow
below the text, line or star. The preview lightens the backdrop and the
inside of the rounded box so black shadows stay visible in dark mode.

The marked preset matches the current color and all slider values, including
opacity. The comparison uses the same half-pixel and five-percent steps as
the preview and code. Change the caster or text to try the same preset on
another shape. **Custom** appears when no preset matches. Choose **Glow**
and set **Blur radius** to zero to match **Outline** without pressing it.

## Gradients

Open **Text, graphics & appearance → Gradients** or start directly on that page:

```sh
cargo run --locked -p pert-ui-gallery -- --page gradients
```

In **Horizon**, drag the spectrum slider to move the sun and its reflection.
Select **Change sky** to cycle through Afterglow, Arctic fjord and Moonrise.
The enamel button layers a standard interactive button above a gradient.
**Reset sun** restores the initial position and shows a gradient border
around a solid button face. Tab to it to see the fill shift from teal through
blue to plum. Tab away to restore the solid fill. Moving the pointer over the button adds an amber-to-turquoise wash. Moving it
away restores the focused or resting fill. The focus ring stays visible.
The material samples use reflected stops for brushed silver and repeating
hard stops for a two-ink print. The swatches after Horizon show a linear gradient with its stops marked, a
flattened radial gradient, a sweep and a 40-logical-pixel linear ramp. Under **Menus, windows & feedback → Floating windows**, the
Out-1 title gradient ends at the center of its Information icon as the window resizes.

## Direct manipulation

Run `cargo run --locked -p pert-ui-gallery -- --page manipulation`.

- In **Move, resize and align**, drag the card near the target or over the
  edge. Watch the coordinates follow the pointer. Select **Fixed tip** to
  keep the anchor near the upper left while the values change. Resize with
  a handle to see width and height in the same `DragTooltip`. Right-click during a drag
  to hide its floating readout. Escape still cancels the gesture.
- In **Select and arrange**, drag a rectangle from empty space. Try **Fully
  enclosed** and Shift. Drag a selected tile to move the group. Select at
  least two tiles to enable alignment and spacing. The rulers show the
  selected bounds. **Reset tiles** restores the original arrangement.
- Choose **2×** or **4×** to see a miniature of the sheet. Drag the viewport
  rectangle, click outside it to recenter, or press Escape during a pan to
  restore the view. Clear **Overlay map** to dock it below the sheet and
  reach tiles behind it.
