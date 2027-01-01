# Identity and composition

Part of the [state, composition and interaction contracts](../contracts.md).

## Choice sources

A `Select` or `InlineSelect` exposes each option's optional description on
its semantic item. While open, it shows help for the highlighted value below
the scrolling rows. The list reserves space for the longest wrapped help
when measured, so browsing alone does not move the rows. A constrained popup
prioritizes one row and clips excess help. Browsing does not submit an edit.

Groups are presentation of one flat list. `ChoiceGroup` and, in a parameter
specification, `ChoiceOptionGroup` give their options a group label and yield
them in order; values, identities, order and normalized positions stay those
of the flat list, so grouping adds no option source. A dropdown's list draws
a heading before each run of options whose group differs from the option
before it and a divider where grouped options give way to ungrouped ones.
Headings are bands, not items: they are never highlighted or chosen, and
inspection reports each item's group instead. A closed dropdown names a
grouped choice as its group and label ("LFO 1 › Out"); its inspected value
keeps the option's label and reports the group beside it, so equal labels in
different groups stay distinct. There is one level of
groups; other choice controls keep the group and present options as before.

Choice controls choose their option ownership at construction: fixed `new`
lists validate immediately, reactive `bound` lists validate during update, and
`for_parameter` takes options only from the parameter specification. No builder
can combine those sources. Same-key redescription replaces value and option
sources together, preserving stable selected values and the control's documented
cancellation/draft policy. An invalid reactive list leaves the last valid
presentation in place; the initial last-valid list is empty. MultiSelect applies
replaced sources and filters to its retained list within the successful flush,
keeping surviving row identities, query and draft; this does not commit the draft.

This vocabulary governs controls whose options are values written into a
selected-value binding. Collections whose rows are content (`VirtualList`,
`Table`, `Tree`, `FileBrowser`) and keyed containers (`Tabs`,
`ToolWindowLayout`) are outside it, and name their constructors by content or
sizing.

`FileBrowser::sizing` follows the split pane's sizing rules. The folder
pane is first and equal shares are the default. A changed rule reaches the
retained split at the browser's next update. An unchanged rule preserves a
dragged or restored preference, independently of the folder filter offer.
When mounted with `folder_filter`, the browser places each search above
its own pane. Hiding the folder search keeps the entry search in place.
Without that option at mount, the entry search stays in the shared bar.
Mounting with `FileBrowser::actions` adds the buttons to type a path, show hidden
entries and refresh beside the path, and their keys, under the same rule: a later
denial hides them and leaves the keys to the application's commands.

## Element trees and identity

Applications build an owned tree of `Element`s and mount it with `Runtime` or
`App`. Keys identify siblings within one owner; labels are presentation. A
`WidgetId` is a runtime target with a distinct incarnation, so removal and
recreation cannot retarget a stale event. Keyed reconciliation preserves
compatible component state, including focus, scroll and text drafts. Structure
changes are requested explicitly; ordinary signal changes do not rebuild the
root. A custom `Component` may use the same public context, child, event and
painting operations as a built-in component. Built-ins that own local state
take a `StateOwner` in their constructors (the `Runtime`, an `UpdateContext`
or an `EventContext`), so a component can build them while it describes its
children or reacts to input, without a privileged path. `MenuItem::command`
still needs the `Runtime`, because it reads the command registry when it is
built. Component descriptions are UI-thread values and are not `Send`; a
worker returns plain data, and the UI thread builds the description from it.

## Text sources and labels

### Captions

Caption-bearing controls (Label, Button, Link, Chip, Tooltip, Menu, MenuItem,
Checkbox, Toggle and InlineToggle names) take their text as one `TextSource`:
fixed plain or rich content, a `ReadSignal<String>` or `ReadSignal<RichText>`,
or a `StringRole` of the installed `UiStrings`. A binding or role is read in the
component's update with a subscription (to the binding or the string table), so
a change remeasures it without polling; such a caption is empty before that
first update, except a library default, which shows the table's current text.
Redescription with the same binding or role keeps the text already read;
another binding or fixed text replaces it, fixed text when the description is
adopted. A foreign binding fails the update with `ForeignRuntime`. Custom
components follow the same contract ([text
sources](component-and-host-authors.md#describing-and-redescribing-components)).

### Text beyond the limits

Display text is application data, so its size does not fail a flush. An
ellipsis truncation (`TextOverflow`, `MeasureContext::fitted_text`,
`Painter::fitted_text`) cuts a
first line longer than `TextEditError::MAX_TEXT_BYTES` before fitting it:
the start, or as many grapheme clusters from the start as from the end, on
the line's own cluster boundaries and within the limit together with the
ellipsis, which then always shows. For plain text, `Label` reserves the width
of leading and trailing icon slots and their gaps before fitting the text.
Explicit rich spans and inline icons clip together. A control with a
one-line caption (buttons, links, chips, toggles, checkboxes, radio and
segmented choices, dropdowns and their rows, breadcrumbs, table titles, inline
fields and placeholders) ends a plain caption in an ellipsis where the control
is too narrow, keeps the full text as its name and value, and reports
`truncated` and `shown` as `Label` does. One with several captions, such as a
radio group, a list of options or a table, reports in `shown` a list of what the
shortened ones show; the placeholder of a text field or `MultiSelect`
reports nothing. Tab and menu-bar titles keep their
natural width, since their strips scroll or clip. A line that fits the offered
width but not the raster limit ends in an ellipsis at about that limit. A `Label` refuses what it
still cannot prepare (wrapped or rich text over the byte limit, a layout beyond a raster
limit, rich content beyond its segment limit). It keeps its last prepared
text and size, reports `text_error` with invalid semantics, and recovers
when a later text, width, style or scale fits. Its `text` property and name
stay the current text, which is the application's value. `SelectableText`
names the text it still shows, because its selection refers to that text.
Help labels, an ellipsis label's and `Tooltip::new`'s, show nothing while
refused rather than stale text. An ellipsis label offers no help for text
over the byte limit. Components built on `Label` (`AlertDialog` titles and
messages, `Group` headings, table and tree cells an application builds from
labels) inherit this. Controls that prepare their own captions (buttons,
chips, links, menu rows, tab and window titles, property-grid labels) show
content that they cannot prepare whole from its first line that is not blank, as
plain text that ends in an ellipsis where something is left out. Property-grid
labels in the ellipsis modes show the first line, also when it is blank. Labels
and titles that wrap still fail on content beyond the byte or segment limit, on a
layout that is too tall, and on a single word wider than the raster limit.
`Toast` checks its composed message (with any
`Toast::leading_icon`) against the byte and segment limits at admission for
fixed messages and at update for bound messages, retaining the last shown text
on refusal.

### Placeholders and library text

Placeholders and the builders that replace a library text take a `TextSource`
too: the `placeholder` of TextField, TextArea, SearchField, InlineText (shown
as plain text), Select, InlineSelect, MultiSelect (with `search_placeholder`)
and CollectionFilter, the
names and texts of QuickPick, CommandPalette, ColorSwatch, ColorPicker,
HistoryNavigator and CollectionFilter, `ToastHost::dismiss_label`,
`Toolbar::more_label` and `Chip::remove_name`. Their library defaults are
roles, so a replaced string table relabels them, and an application gives a
library text back explicitly by passing its `StringRole`.

### Titles and inspection labels

Titles and secondary texts take a `TextSource` as well: Tab, Section and
Property titles, Collapsible and Group titles, BreadcrumbSegment labels, Field labels and
help, the inline row captions, `TableColumn` titles, FloatingWindow and
ToolWindow titles and chrome labels, AlertDialog texts, and Toast and Banner
messages and action labels. `Element::with_label` accepts a binding: the
runtime reads it with the parent's update context before the parent updates,
so a container sees the current text in `ChildInfo` and the label names the
component in inspection; until that read the label is absent.

A title that must not be blank is still refused when described if it is fixed;
a bound one is checked when read, and a blank read keeps the last title and fails the update
with the same typed error (`LayoutError::BlankLabel`, `EmptyWindowTitle`). A
breadcrumb reads bound labels itself to decide which segments collapse, a table
reads bound column titles, and a visible toast follows its bound texts without
cancelling an armed activation. Toasts are identified by admission, never by
text.

A detached tab or tool window's native window opens with the title its
detach request carries and then follows its view's title, which the default
App applies to the open window; a window opened with another title takes the
view's title when first seen. `NativeWindowOptions` keep the title the window
opened with. [Custom hosts](component-and-host-authors.md#custom-hosts) apply the same requests.

## Control adornments

Label, Button, Link, Choice, Checkbox and Toggle keep explicit leading/trailing
icon slots separate from caption content; Chip has one leading slot and reserves
its trailing edge for removal; MenuItem, Property, Toast and InlineReadout have
one leading slot. Repeating one of
these icon builders replaces its slot, and omitting it from a new description
clears it. Rich content from a caption source replaces embedded icons with the
caption but retains explicit slots. An icon button's text source supplies its
semantic name; its central icon remains independently described content.
Adornment changes remeasure without changing identity or cancelling an armed
activation. A Checkbox or Toggle made with `for_parameter` shows and follows the
specification's name; its slots decorate the name without replacing it, and
`label` replaces the name with an application text source. InlineToggle's
`name` replaces a parameter's name the same way.

Registered commands may carry an optional presentation icon
(`Runtime::set_command_icon`, `Runtime::command_icon`, `CommandEntry::icon`),
which `Button::command`, `MenuItem::command` and `CommandPalette` adopt as
their leading icon without duplicating it on `Button::command_icon`.
`PickItem::icon`, `NavigationHistory::visit_with_icon` (through
`HistoryNavigator`), `DocumentCompletion::icon` and
`ToolWindowLayout::option_icons` (through `ToolWindowOptionIcons`) attach
optional leading icons to picker, history, completion and tool-window menu
rows; when any row in an opened picker
(or a completion list wide enough for at least 24 logical pixels of label text
beside the icon) carries an icon, every row reserves the same leading icon
column so labels align across standard icons, custom glyphs and iconless rows.
Built-in matchers (`PickMatcher::fuzzy`, `CommandMatcher::fuzzy`), completion
deduplication, semantic names and copied text exclude presentation icons
(custom matchers receive the full `PickItem` or `CommandEntry`).

## Control geometry

A control sizes itself with `ControlBox`, which resolves the themed padding,
the minimum height and the height rule of one of three variants. Framed
controls (buttons, fields, dropdowns, checkbox and radio rows, menu-bar
titles, collapsible headers, tool stripe buttons) take `ControlPaddingX` and
`ControlPaddingY` and are at least `ControlHeight` tall; tabs use the same box
with `TabHeight` as the minimum. Inline controls (the `Inline*` family and
breadcrumb segments) take half the horizontal padding and the same height.
A chip takes half the vertical padding and has no control-height minimum, so
one row of ordinary chips fits a framed control. A removable chip reserves
extra clearance at the rounded ends and above and below the caption. Its
remove target still includes the original trailing click area. MultiSelect
counts the chip padding once when sizing a row.
Link and SelectableText reserve FocusWidth plus two logical pixels
of unpainted clearance per edge. Zero FocusWidth
removes this inset. Breadcrumb segments take the larger of the inline and
link sizes when measuring and deciding which segments collapse. Wrap, clip and hit test relative to the same content
origin. Focus and selection alone must never reflow content.

While focus is inside a `Field`, the control owns the outline. The wrapper
keeps its warning or error message and restores its status border on blur.
When a parent stretches a `Field` horizontally (`Constraints::with_stretched_width`,
as `PropertyGrid`, `Grid`, `Form`, `Column::align(Align::Stretch)` and forwarding
containers do), `Field::measure` wraps its label, help and status text at the
stretched width while keeping its own reported width equal to its control's;
unstretched parents keep narrow wrapping to the control's width.

Empty plain or rich `Label` content measures as zero size by default;
`Label::reserve_line(true)` keeps the height of one line of the label's
`TextFormat` (or width when turned a quarter turn) while keeping its semantic
name absent (`None`).

Slider and drag-face outlines keep separate readouts clear on either axis.
A control reporting its own error keeps a single error-colored border on
fields, sliders and drag faces. Its width changes from `BorderWidth` at rest
to `FocusWidth` on focus. Slider and range slider thumbs reserve focus
clearance along their travel even at rest,
keeping the same centers, drag span and picking geometry. Constrained
tracks retain at least half the thumb length. A segmented control outlines
the active segment, rounding only the corners on the outside of the group.
While the group is read-only or disabled it takes the outlined frame of an
inactive Select, and only a disabled group mutes its text.

Toolbar separators appear once between visible groups on the same
surface and follow their preceding group. Menu check and radio marks
share a column. At each menu level, a `MenuItem::leading_icon` reserves
an icon and gap before every caption, after any mark column. Icons composed
inside a rich caption do not reserve space on other rows.

An icon-only `Button` is the exception inside the framed variant: with no
caption to pad it measures a `ControlHeight` square, and takes the horizontal
padding again when a leading or trailing icon is added to it.

Every variant grows with content taller than one line of body text. Text is
measured in whole physical pixels, so at fractional scales one line can be a
fraction taller than the minimum height allows for; such a line may use up to
a quarter of the padding above and below it before the control grows, so
controls in one row keep one height at every density, display scale and zoom.
A custom control that sizes itself with `ControlBox` follows the same rule;
one that adds the raw padding metrics to its text does not.

Custom components share the rest of the built-in control conventions through
public primitives:

- `ControlState` (in `pert_ui::component`) maps enabled, read-only, hovered,
  pressed, focused and invalid flags to themed frame and foreground roles
  (`button_paint_role`, `button_foreground`, `surface_foreground`).
  `Painter::control_frame` paints the shared framed-control silhouette
  (including the disabled outline and single focus outline) and
  `Painter::field_frame` paints the shared editable-field frame.
- `ActivationState` (in `pert_ui::component`) implements the built-in
  press/release, `Enter`/`Space`, `Escape` cancellation and OS-repeat gesture
  state machine, with `set_hovered`, `set_focused`, `cancel` and `reset`.
- `Container::transient_panel` and `Container::help_panel`, with
  `Shadow::POPUP` and `Shadow::DIALOG`, build the shared popup and
  tooltip frames, moving raw multi-builder `Container` assembly to the
  advanced customization path.
- `TextLayout::first_line_box` and `TextLayout::first_baseline` expose
  first-line typographic metrics in paint coordinates so custom components can
  align baselines across font sizes.

## Component redescription

A surviving child described again takes its new description through
`Component::reconcile`: texts, bindings, ranges, permissions and callbacks
follow the new description, while focus, scroll and drafts stay. A different
binding or edit target ends the edit in progress unsaved, as an application
write does.

Reconciliation publishes no signal, with one lifecycle exception: a
redescription that rebinds a parameter control or denies it a fixed permission
cancels the parameter's gesture during reconciliation and publishes its
snapshot at once; the terminal event follows at the next safe point. The
components and derived bindings that read the snapshot settle in the flush
that reconciles.

Components whose data belongs to a controller (`VirtualList`, `Table`,
`Tree`, `FileBrowser`, `ColorPicker`, `HistoryNavigator`) keep their mounted
controller, source binding and structural options, such as a list's axis or a
table's row height, and say so; a new key replaces them. A `FileDialog` is the
exception its [session rules](component-and-host-authors.md#file-dialog-sessions) describe: like `Dialog`,
it adopts a description's controller. Their permissions and
callbacks follow the new description, including removal: a collection
described without its reorder callback, or with a fixed denial, cancels an
armed or active gesture at the update the re-description schedules, as a
revocation does, and a removed notification callback discards the changes it
has not yet delivered. `HistoryNavigator` retains the
history it mounted with because its generated buttons, tooltips and list derive
from it; `HistoryButtons` generates no parts and follows the history it was
described with last, forgetting a press held across the handoff.

A re-description is applied without validation, because `reconcile` cannot fail:
its bindings are checked by the next update exactly as at mount, and an invalid one, such as a signal
from another runtime, fails that update and every later flush, keeping the
component mounted with its previous presentation until a valid description
arrives. A component can instead reject a description up front, from what the
description alone shows, through `Component::check_description`: the call that
mounts or reconciles it then fails before anything changes, so an invalid
description cannot unmount children it fails to list (the tool window layout
uses this for its keys and edges).

A value a description carries from application data, such as a controlled
control's value, is the exception to rejecting what a description shows up
front: the control refuses an invalid value at adoption, at mount or at
reconciliation, and keeps its last valid presentation, as for reactive data,
and the call does not fail. Otherwise one record with an invalid value would
fail every flush in which a collection describes its rows. A controlled
control described again with the same value keeps its draft and pending
input; see [Controlled controls](data-ownership.md#controlled-controls).

### Replacing a root

For a fresh session with its own lifetime, `Runtime::replace_root` checks
the incumbent incarnation and validates the incoming tree before retirement.
It replaces one attached logical root in the selected primary window. Other
roots keep their identities. The replacement gets fresh IDs even when its
key is unchanged. This avoids a fallible mount followed by a separate
unmount. A stable container with `reconcile_children` remains appropriate
when compatible descendants should keep their state.

Rejection preserves the old tree and focus. Mount callbacks complete before
child-first teardown, whose errors follow the usual cleanup queue. Application
effects of callbacks cannot be rolled back. The application switches its own
session or inspection endpoint after success. The first update still checks
reactive inputs, and layout still runs at flush.

### Value-driven children

`Dynamic`, `Show` and `Each` describe their children from a binding's value
through `UpdateContext::request_children`, so they are self-managed: an ancestor
redescription applies their new source and description callback but never
gives them children. They describe children again when the binding was
written with a new value, judged by its write counter rather than by comparing
values, or whenever they are described again, so a new callback takes effect
for an unchanged value. Only the source binding is tracked: a signal the
callback reads with `get` adds no dependency, so a description that depends on
several values combines them into one binding. Their children reconcile by key like any structural update:
a kept key keeps its component, state and focus and must keep its component
type, a new key mounts, and a removed key unmounts with its subscriptions.
`Show` therefore releases its child while hidden, unlike `View::visible_signal`,
which retains it. The description callback runs during update, where writes
are rejected; an invalid description fails the flush and keeps the previous
children until a later value or description is valid. `Each` keys each item's
content, a component or an element, with the key it gives and places the items
in a container it describes, a `Column` unless `within` says otherwise. The
default `Column` is internal structure (`Element::structural`): it adds no segment to an item's
address, which is the `Each` element's address followed by the item's key, and
like any structural wrapper it is transparent to naming, so an item the
application marks structural takes its name from the `Each`'s label or a
naming parent above the `Each`. A container given with `within` is used as it
is, and its key, `items` included, is a segment of the items' addresses. The
container's addressing is decided when it first mounts: a new description that
keeps the container's key keeps its component and its addressing, and to change
it the new container takes another key, which mounts the items again.

### Content with nothing to show

A component reports whether it has anything to show with `Component::presence`,
and a container reads it for a child with `MeasureContext::presence`. Most
components are always `Presence::Shown`, also at zero size: a canvas that fills
what it is given has no size to report. `View` is `Hidden` while its signal
reads false and `Show` while it has no child. The components that only carry
others (`Column`, `Row`, `Wrap`, `Grid`, `Form`, `Dynamic`, `Each`, `ScrollArea`,
`SplitPane`, `RegionLayout`, and the owners of a popup, dialog, tooltip or
toast around their content) report what their children do: `Hidden` when all of
them are, and `Empty` without any or when some are only empty. `Tabs`, `Accordion`,
`PropertyGrid`, `Breadcrumb` and the choice groups are `Empty` without entries, and
a `Banner` is `Hidden` while its signal reads false.

Hidden content takes no space in any container, a custom one included: the
runtime gives it no minimum, measures it as nothing and places it with an empty
size and clip, so it neither draws nor takes the pointer.

- Between children, a gap belongs to a child that is shown or has a growth
  weight. The others are still placed, at zero size. A `Form` gives them no
  cell; a `Grid` keeps their cells and leaves out the gap of a row where nothing
  shows. With equal columns it keeps its minimum width, and is never `Hidden`.
- A `SplitPane` gives the whole space to the other child, without a divider,
  while a child is hidden, or is empty and sized to its content. A resize in
  progress is cancelled and the sizing preference returns with the content.
  The split itself is shown while a child takes space.
- A `Field` and a row of a `PropertyGrid` disappear with a hidden control; beside an
  empty one their texts still show.
- An edge of `RegionLayout` follows the same rule, so an edge with an extent of
  its own keeps it while its content is empty and loses it only while hidden.
  The center always takes what the edges leave.

A child hidden with `Runtime::set_visible` takes no part in layout at all, and
counts as `Hidden` for what carries it.

### Controller ownership

A `ZoomController` likewise serves one mounted view at a time, including a
hidden one: the view records its arrangement for `fit` and forgets it when it
is unmounted or handed another controller, so sharing a controller between
simultaneously mounted views is unsupported, as it is for reveal controllers.

ColorPicker's convenience-owned popover retains its initial anchor, picker and
open state together through this contract. Same-key redescription keeps their
binding/options and active draft/gesture coherent. Changing binding/options or
switching between convenience ownership and ordinary external Popover ownership
requires a new key. Ordinary Popover construction adopts replacement external
open signals and reconciles incoming children.

### Menus, pickers and dialogs

Menu descriptions with internally owned open state retain the current engagement.
Reusing an externally supplied signal also preserves it. A different explicit
external open signal replaces both owner and surface state, is read as supplied,
and discards the old captured command context. Incoming trigger/row callbacks
follow the selected mounted signal; the replaced signal receives no later writes.

QuickPick and CommandPalette keep active configuration for one presented session.
Redescription replaces pending settings for the next controller opening, including
when it supersedes a visible session. Pending failure retries keep the same
snapshot; role-based texts still follow installed strings. Choose callbacks and
CommandPalette outcome formatters are replaced for subsequent choices, except
when reentrant redescription retains the active choose callback. Already Pending
choices retain their captured formatter. An accepted redescription can therefore
leave current presentation unchanged.

A still-visible surface whose declared kind changes is admitted again under the
new kind's conflict/cancellation/focus rules, retaining the original opener.

A `Dialog` ends its controller's session only while its mount owns the
controller. A second mount on the same controller, which stays closed and
fails its updates with `DialogBusy`, ends nothing when it is hidden or removed.

An admission that an error interrupted is retried with the surface's current
kind. A pending ApplicationDialog blocks other windows and targetless command
queries before admission. A downgraded ApplicationDialog releases its
application-wide singleton. Command queries that do not flush judge blocking by
current root visibility and declared kind, not by the kind admitted earlier,
including local Dialog/ViewDialog scope and default application-command
restrictions. Hidden logical dialogs and downgraded surfaces stop blocking;
hiding only the native application-dialog window suspends its session and
continues blocking other roots. A session that has ended stops blocking other
windows at once, before its own window observes it; the owner's `child_visible`
answers for that, so a dialog may open in one window in the turn another
window's closed, in either flush order and also while that window is hidden.

Command queries inspect current mounted surface declarations, including newly
shown roots that no flush has synchronized yet. They do not evaluate pending
component updates or run admission callbacks. Command invocation and native key
routing flush all presentation roots before admission.

## Permissions and availability

A capability the user may exercise, such as resizing a divider, is a
`Permission`: allowed, denied or bound to a `ReadSignal<bool>`. Permissions
only restrict. Several settings on one description, and a container's
setting combined with an item's own, compose with `Permission::and`, so the
stricter wins and a fixed denial cannot be lifted by a bound permission. A
component reads its permissions in update, so a bound permission takes effect
at the next flush. Before pointer, drag or key dispatch the runtime settles
queued signal computations and flushes pending component updates. A write
before input therefore reaches a visible subscriber through map and combine
just as a direct write does. The computation queue spans windows, so a failed
computation can fail input in another window. This does not update component
fields during the handler that wrote the signal. Revoking a permission while
the user exercises it cancels that interaction as the component documents
(a divider restores its preference).
Table resize/reorder restrictions and VirtualList/Tree reorder restrictions use
this policy without creating capabilities: column flags and list callbacks remain
required. Revocation cancels armed/active reordering before data changes. An
active table resize restores its original fixed width or flex weight and user
preference membership; ordinary Escape keeps the existing dragged-width policy.
Selection, expansion, sorting and scrolling remain independently available.

A capability the component provides itself is restricted by the adjective
taking `impl Into<Permission>` (`SplitPane::resizable`,
`ToolWindowLayout::reorderable`). Where an application callback or a per-item
flag creates the capability (`VirtualList::reorderable`,
`TableColumn::resizable`), the adjective creates it and the restriction is
`*_permission` (`VirtualList::reorder_permission`, `Table::resize_permission`).
The argument type tells the meanings apart.

Which title-bar parts a `FloatingWindow` has (`decorated`, `closable`,
`minimizable`) and `App::resizable`, an attribute of the native window, are
ordinary `bool` properties. They choose parts rather than restrict a
capability, and `WindowController` still closes and minimizes from code.

Basic controls, choice controls and menu items use `enabled(impl Into<Permission>)` for
activation/removal availability.
`disabled()` adds a fixed denial; a later binding cannot lift it. Effective
parameter editability remains an additional restriction. Fixed redescription
denial clears armed input immediately; bound revocation is observed at update.
Redescription replaces the description's permission,
so a new enabled description can unlock a previously disabled component.
MultiSelect is a retained composite: its rows and chips observe permission changes
within a successful flush. Chip descriptions superseded before that update are
not applied individually to their input state. Row source replacement refreshes
subscriptions and cancels held row input through an event-phase notification;
notification publication errors propagate. No timer or polling is involved.

Ordinary property builders replace earlier values; Permission builders combine
restrictions. Editors take `enabled` and `editable` Permissions (`disabled()` and
`read_only()` are fixed shorthands); a bound change is observed at update and
cancels like the fixed setting.

Revoked enablement releases focus and cancels
composition, selection drags, held keys and step repeats; a parameter session
is cancelled, never committed. Revoked editability keeps focus, selection and
copying, cancels composition and editing gestures and saves nothing. What
either does to an editor's draft is the [draft policy](text-drafts.md#draft-policy)'s.
InlineText has no separate read-only state.

A control bound to a parameter separates the same two states. A reachable
parameter whose specification is read-only makes the control read-only: it
stays a Tab stop, shows its value at the text's contrast without the accent,
takes no hover or pressed state, refuses every edit and leaves its keys to the
enclosing commands; its semantics report `read_only`, not `disabled`, and
offer no action. A dropdown in that state does not open. A control whose
connected remote authority has yet to answer a proposal is in the same state
until it does, so the focus stays where the person left it. A dropped host, a
faulted delivery, a remote authority that is unknown or disconnected and revoked
enablement make the control unavailable instead: muted, not focusable and
`disabled`.
Checkbox, Toggle, InlineToggle, RadioGroup, SegmentedControl, InlineChoice,
Select, InlineSelect, Slider, DragControl, Knob, Fader and InlineSlider follow this, and report
`enabled` and `read_only` properties as editors do.

Slider, InlineSlider, DragControl, Knob, Fader and RangeSlider also accept an
`editable` permission, with `read_only()` as the fixed denial. A monitor
can share an editable parameter, including previews and cancellations,
without another parameter or synchronization callback. During a
pointer drag a RangeSlider writes its signal only on release, so a monitor
sharing that signal shows the last committed interval until then. Denial cancels
only this control's gesture or typed draft. A fixed denial applies during
redescription and a bound denial at update. Neither overrides availability,
the parameter specification or host authority.

The choice controls (Checkbox, Toggle, InlineToggle, RadioGroup,
SegmentedControl, InlineChoice, Select and InlineSelect) also take an
`editable` Permission, with `read_only()` as its fixed shorthand, whatever
they are bound to. While it denies, a control whose binding would accept an
edit is read-only in exactly the sense above; a binding that is itself
read-only stays so, and an unavailable binding or revoked enablement still
makes the control unavailable, so the three restrictions compose and none
lifts another. The permission follows the Permission rules: repeated calls
combine, same-key redescription replaces it, a bound change is observed at
update and cancels armed input without choosing, and a fixed denial in a
redescription cancels at once. An open dropdown list stays open under the
denial, as described for a value that becomes read-only below. MultiSelect
takes the same permission with one difference that follows from its popup
being where the options are read: a read-only MultiSelect still opens, its
search still filters, its rows are disabled, its trigger takes a read-only
Select's outlined frame and its chips show values without removal, and closing it while denied discards an `OnClose` draft.
Its rows and chips are a composite's parts: they observe a changed
permission at update, not in the redescription itself.
Slider, DragControl, Knob and Fader bind parameters, whose specification carries read-only.
Parameter-bound number
inputs are the exception: they are text editors, stay focusable for selection
and copying, and present an unreachable parameter as read-only too.

Slider, DragControl, Knob, Fader,
InlineSlider, ColorSwatch, ColorPicker, Collapsible and Accordion take an
`enabled` Permission: revocation cancels a gesture without committing, an armed
activation or an armed header press without toggling; ColorPicker's permission
follows same-key redescription although its binding and options stay retained.

The optional `pert-ui-extras` package implements Knob and Fader through the same
public DragControl and DragFace contracts as a custom control. The face
draws the snapped position and chooses its size, travel and double-click
policy. The optional effective position excludes unavailable, coincident,
out-of-domain and off-step readings. It never feeds an edit. Knob and Fader
hide it by default. The shared control owns vertical relative dragging, focus, editing,
inspection and the readout. A face change preserves the edit and requests
layout if the preferred size, fit, readout placement or travel changes. MeasureContext::density
tracks the active preset even if all its built-in metrics are unchanged.

Fader fills its allocated rectangle below the optional readout. Its relative
drag distance follows the preferred height unless explicitly set. A press
leaves the value in place. The visible handle follows the snapped position.
Changing the fill origin or normalized reference marks requests only paint.
Marks never change the mapping, snap the value or intercept input. Use a
vertical Slider for an absolute press and a custom DragFace for other drawings.

The optional working range on Knob is a normalized, strictly increasing
interval drawn inside the full dial. It never limits or rescales input.
On a retained Knob, the dial variant, working range and normalized reference marks change
only paint. Marks follow the same replacement and input rules as Fader. A visible Knob, Fader or
Slider readout remeasures when its style changes. An InlineSlider passes its
value style to the mounted draft editor during the next update. Presentation
changes retain the parameter session, focus and draft selection under the
usual geometry and input-context rules.

History controls and geometry controls take a constant or a bound signal through
one `Permission` builder each, and `FloatingWindow::movable` restores the
position when revoked during a move.

Detachment is a Permission on the element:
the runtime evaluates its current value when a detach is requested, a container
reads it through `ChildInfo::detach_permission` to follow a binding, revocation
during a drag-out forbids the drop and an already detached view keeps its
window. Tool-window drag permission revocation forbids dropping the active drag,
rather than ending the drag session; resize revocation restores geometry.

## Keyed row markers

`ListController`, `TreeController` and `TableController` retain the latest
`set_row_markers` set. A key maps to a theme color role. The last entry for
a repeated key wins. Replacing the set with an empty one clears it. Missing
keys stay dormant across source changes, filtering and remounts, so applications
must replace the set when changing the meaning of keys.

The list paints a stripe at each matching item's left edge (top edge on
a horizontal list), clipped to the viewport, above hover and selection fills
and below row content, focus, drop and scrollbar indicators. Opaque row
content can cover the stripe. Markers do not request rows,
select them, alter geometry, move focus or reveal a target. They carry no
semantic status. Provide meaningful status in the row's accessible content.

## Geometry notifications

Virtual lists, table bodies and flattened trees publish a one-axis
`ListScroll` through their controller's `scroll_position()` in the event phase
after layout settles. The signal starts at `None`, coalesces intermediate
layouts and retains the last report while hidden or removed. A change to the
range, viewport or follow state also counts, even at the same offset.
Layout and data changes use `Redescription`, explicit follow requests use
`Application`, and navigation carries its origin.

Following is opt-in. It tracks the trailing edge of the displayed order after
filtering, sorting, expansion or measurement. Navigation away pauses following
and restores ordinary anchoring. Returning by navigation or requesting
`set_follow_end(true)` resumes it. A layout clamp alone preserves a pause.
The latest setting survives remounting, but the pause belongs to the mounted
view. A keyed reveal takes priority over a simultaneous follow request and
by default uses the previous offset to minimize movement. Explicit
`RevealAlignment` applies once to the whole line, even when it is already
visible. Estimated lists recompute placement as newly mounted lines are
measured until the requested range stabilizes. Later viewport changes
do not replay the request. Newer navigation cancels outstanding placement
even when the old target still mounts and its receipt reports success.
The table aligns in the body below the header, preserving horizontal scroll,
active edits, focus and selection. A later request to follow supersedes a
pending reveal, as does following past the target's mounted range. Resuming
after a layout error also discards unapplied alignment for a mounted row.
Its completed receipt stays valid.
After a clamp to the end, scrolling forward resumes a paused view even if
the offset is already at its maximum.

Committed geometry is observable live through callbacks with a `ChangeOrigin`:
`ScrollArea::on_scroll`, `SplitPane::on_resize`, `RegionLayout::on_resize`,
`PropertyGrid::on_resize`, `FloatingWindow::on_frame` and
`ToolWindowChangeKind::Geometry`. They run in an event phase after layout
settles, at most once per flush and component (once per divider for a
`RegionLayout`, whose dividers report separately) with the last value and origin,
only for committed values: previews and cancelled gestures report nothing, and
neither does an unchanged value. A description replaces or removes the
callback; one without a callback discards changes not yet delivered; a failing
callback keeps the change and is not replayed. The values stay inspectable and
persisted as before.

A `ScrollArea` can follow a shared `Signal<Length>` per axis. The signal
holds the requested offset in logical pixels. Each area clamps to its own
range at layout without changing the request, even on restore. Capture saves
the effective position. A bound axis validates but ignores its saved offset.
A nonzero initial position and subsequent changes observed from the signal
report `Application` when they move the view. A user action or reveal publishes
only moved axes from the effective position, even in a shorter sibling.
The writer keeps its origin and other readers see an application write.
The last write wins before presentation. Rebinding ends a thumb drag and
unbinding retains the effective offset. A companion viewport can use
`show_scrollbars(false)` when another view provides the shared thumb. This
removes both the foreground paint and its hit region, ending an active thumb
drag without changing scrolling, focus, reveal or inspection semantics. The default unbound behavior is local.

## Container composition and validation

On an owned `Row`, `Column` or `Wrap`, `child` and `extend_children` append in
call order. They collect the same description as passing all children to
`new`. Keying transfers those children to the element. `Element::children`
replaces that list. Mounting and reconciliation validate the final list as
a whole.

Tab, Section, Property, BreadcrumbSegment and Collapsible `leading_icon` builders are
replaceable slots like the control slots above: a second call replaces the
icon, and a rich title replaces the title while keeping the slot. `View::fixed`
creates one viewport however often it is called. A unified title descriptor is
deferred rather than changing these public compositions solely for symmetry.

Tabs, Accordion and PropertyGrid check the tabs, sections and rows they are
described with before anything mounts or changes: a blank key, a duplicate key
or a blank label fails the mount or reconciliation with the typed
`LayoutError` (`BlankKey`, `DuplicateKey`, `BlankLabel`), and so does an
initial `Tabs::selected` key that names no described tab (`UnknownKey`).
Collapsible refuses a blank title the same way, and `Runtime::reveal_child`
reports a key its container does not have as `UnknownKey`. Children handed
over as raw elements keep their update-time label check.

A dropdown whose value becomes read-only, or whose description becomes
disabled, while its list is open keeps that list until it is dismissed. The
list cancels active presses, shows its rows disabled and refuses choices.
The list of a read-only Select or InlineSelect keeps the focus, reports
`read_only` and offers only dismissal; a disabled one's releases the focus
and reports `disabled`. Escape and an outside press still close it. Select, InlineSelect and
MultiSelect follow this. A MultiSelect closed in that state writes no
`OnClose` draft. Reenabling before close permits the draft to commit under the
usual external-write conflict checks; temporary denial does not itself erase it.

## Layout, visibility and focus

Composite hard minimums propagate before allocation. Container includes its
visible child's minimum and padding; explicit outer maximums cap that minimum
and clip conflicting child content. A smaller preferred size does not override
the propagated minimum. Row retains the parent's offered height for ordinary
children; a decoration can instead fill the resolved row content up to the
offered height ([layout hooks](component-and-host-authors.md#layout-and-focus-hooks)). Grid resolves fixed and weighted track widths before wrapped row
heights in both measurement and arrangement, including unbounded measurement.

Row and Column give every child its natural size first, then divide the space
their own allocation leaves over among children with an `Element::with_grow`
weight, in proportion to the weights and up to each child's maximum, sharing
what a maximum stops among the others. When a row's width or a column's
height is bounded and its children's natural lengths do not fit, the grown
children give up the difference instead, in proportion to their weights and
down to each one's minimum, so a grown child fills what the others leave; the
container then overflows only past the ungrown children's lengths plus the
grown children's minimums (for a row, the children's final widths where they
were not shrunk: any unshrunk fill child, grown or not, counts with its width
at its fill height, which may differ from its natural one, and every other
ungrown child with its natural width). A row measures each child it shrank
again at its final width and takes its height from those measurements, so a
child that wraps gets the height of its new line count; a column's shrunk
children keep the widths they were measured at. A fill child is still
measured at the row's resolved height, capped by the offered height, and its
result counts in the row's height. Whether a row shrinks, and
by how much, is decided once from the natural widths; the row's reported
width, its overflow and the space `Justify` places are computed from the final
allocations. A fill child the row did not shrink is allocated the width it
reports at its fill height; one the row shrank keeps its final width. When the
natural widths fit, growing children share the space left after the final
allocations, as before; after a shrink no child grows back, even if a fill
child narrowed. The runtime keeps a component's four most recently used
measurements, and every theme or font value they read stays a dependency
until its layout is invalidated; measuring and arranging such a row again
reuses them. The weight is element metadata that
reconciliation updates without remounting, and hidden children take no share.
`Justify` places the space no child takes, and `Align` places children across
the main axis: a column within its width, a row within its tallest child,
except that `Align::Stretch` in a row fills the height the row is allocated
when it is arranged. A row's measured height stays its tallest child's, so the
stretch fills what a parent gives (for example a column that grows the row)
without asking for more; children keep their maximum and minimum heights.
Without a weight or a justify choice, a row or column keeps its natural size.
Wrap and Grid do not grow children.

Place `Container::page` at a page boundary for one live `ContentMargin`.
Keep raw tabs and root surfaces flush for full-width views. A toolbar or
row in a column gets its separation from the parent’s `ItemGap`. A resizable
region already has a divider. Use `SectionGap` between distinct sections and
`GroupPadding` inside a group. Avoid adding child margins to those gaps.

An expanded Collapsible or Accordion section places its content an `ItemGap`
below the header, or directly below it while the content has nothing to show.

A transparent `Container::new` leaves child geometry unchanged. Controls
own their internal padding. For custom content `Container::control` uses
`ControlPaddingX` on both sides and `ControlPaddingY` above and below.
It adds no minimum height or input behavior. On Container and Group,
`padding` replaces both axes and `padding_x` and `padding_y` replace one.
Each axis independently follows a theme role or keeps a fixed logical
length. Inspection reports the resolved settings in top, right, bottom,
left order. Arrangement caps each inset at half its allocated axis.
Child minimums and the existing clipping policy still apply.

Grid centers shorter children vertically within each row by default.
Use `Grid::align(Align::Stretch)` for full-height backgrounds and hit areas,
`Align::Start` for descriptions and `Align::End` for bottom alignment.
Zero-height children fill the row. Labels keep their own text origin.
Form keeps fields top-aligned so differing message heights preserve input
alignment. Multiline editors and documents keep the reading origin at the top.

A grid has a row gap and a column gap, both `MetricRole::ItemGap` by
default; `Grid::gap` sets both, and `Grid::row_gap` and `Grid::column_gap`
set one, the last setter winning for each. Widths, spans and the hard
minimum width use only the column gap, heights only the row gap.

A grid of equal columns (`Grid::equal`) gives every column one width, so
separate grids with the same column count, cell minimum and column gap line
up when they are given the same width. Each column is at least the cell
minimum, and widens so that every child's hard minimum width fits the
columns it spans with the column gaps between them. With a bounded width the
columns share it equally; unbounded, the widest child's intrinsic width,
spread over its span, sets the common width. The grid's hard minimum width
is the column count times that minimum column width plus the column gaps,
and its hard minimum height sums each row's tallest child minimum and the
row gaps. The cell minimum is a `ColumnMinimum`: a fixed length, a theme
role, or a role plus a fixed length, the role resolved at every layout so a
density or metric change reaches the grid without redescription. It holds
whatever children are visible, so a grid of wide controls or of hidden cells
keeps at least the columns of a grid of single cells. A grid that is itself
hidden, such as a closed collapsible section's content, takes no width, so a
card keeps its column width through a grid that stays visible. A
minimum that follows text or other content belongs in the cells: a child's
`Component::measure_limits` can read theme metrics and measure text, and
every column widens to it.
Without a visible child it keeps that width and has no height.
A child takes the columns of its `Element::with_column_span`, one by
default; it is element metadata that follows the child's key, so
redescription changes it in place and requests layout. Children fill rows
in order, and a span that does not fit what is left of a row starts the
next row, leaving the rest empty. A grid of tracks takes no spans:
`Grid::new` rejects a child with a span greater than one, and `Grid::equal`
rejects a span wider than its column count, both before the description is
adopted. A child another parent describes is not checked by the grid; an
equal-column grid lays an oversized span out across the whole row, and a
track grid lays every child out in one cell.

Containers provide flow, wrapping, grids, scroll areas, adaptive forms,
resizable splits, tab groups and regions. Nested regions share one runtime.
Inactive tabs keep local state and suspend presentation deadlines. Ordinary draw
commands clip to the recording component's own bounds; an analytic outer shadow
(`DrawCommand::DrawShadow`, recorded by `Painter::shadow_shape` or
`Container::shadow` / `Container::shadow_role`) and a coverage shadow of a
mask, path or text (`Painter::shadow_mask`, `Painter::shadow_path`,
`TextLayout::paint_shadow`, `Label::shadow`) instead clip to the component's
inherited ancestor clip intersected with any local `Painter::with_clip`, so it
extends past the box that casts it while respecting enclosing scroll areas,
containers and surfaces. A hidden or suspended component emits no shadow
([rendering-platform.md](../rendering-platform.md)). Focus moves
to a visible target when content hides and returns to a valid target on reveal.
When a parent's new description removes the focused component, focus normally
goes to its nearest focusable ancestor; a component such as `Chip` can opt into
passing focus to its next, then previous, surviving sibling of the same type.
`EventContext::request_focus_within` moves focus to the first focusable
component inside a region whose components the caller does not know, as a
tool window does when Escape returns the user to the main content. A focus
request whose target is hidden is dropped, except while the target is hidden
only until an ancestor's update still pending in the same flush shows it, as
an editor is until its owner reveals it: the request then waits for that
update and applies when the flush settles successfully, or, after a failed
flush, at the later flush that retries the update. A focus restoration in the
meantime cancels it, but a focused component containing the target, such as
the label whose editor it is, keeps focus for the transfer even though it
stopped being focusable to make it.

A tool window layout's Tab order is the center, the panels in description
order, the dividers, then the stripes, although a left or top stripe comes
first visually. Content comes before chrome, as a panel orders its own content before
its header controls: Tab from the main content reaches the tools' content
next, the order does not change when the user moves a tool window to another
edge, and each stripe's button group is a single Tab stop (followed by any
focusable controls inside horizontal `top_stripe_content` or
`bottom_stripe_content`, whose persistable descendants are addressed under the
layout's reserved `stripe-top` and `stripe-bottom` workspace segments).

A tool window layout keeps uncommitted divider, split and floating-frame drag
previews separate from committed preferences: `capture_workspace` and
`ToolWindowChange` always observe committed geometry, while controller readback
reports the live preview during a held gesture and drops it on cancel,
application write or unmount. Along each axis, opposing docked edges share the
post-stripe budget with max-min fairness (`allocate_axis`), reserving dividers
strictly from space above the baseline floor (`min(64 px, center_min)`),
yielding preferred panel extents down to 64 px to protect `center_min_*` and
hard center `limits()`, and holding the opposite panel's arranged extent fixed
while one divider is dragged. Declarative `ToolWindowLayout::group_split`
supplies an effective default without mutating the chosen split that
`group_split()`, `reset_group_split()` and workspace capture observe.
`ToolWindowController::expanded_binding` publishes the layout's current
expanded-key snapshot in delivery before queued `on_change` callbacks run,
staying synchronized across mount, pre-flush restore and `replace_root`.

A maximized tool window (`ToolWindow::maximizable`) is a temporary state of the
layout beside each tool window's mode, place and size, which it leaves alone and a
workspace leaves out. The layout hides everything else through `child_visible`
instead of covering it, so nothing behind takes focus or does work. Anything that
must be seen in the layout ends it first and is reported after it. The header's
button is the one capability a tool window has to ask for, and it always leads
back, also when its permission was revoked meanwhile.

Tab and Shift+Tab stop at focusable components whose `Component::tab_stop`
allows it; a component whose focus moves by other keys, such as menu-bar
titles in menu mode, is focusable but not a tab stop, and Tab continues from
it to the next tab stop in navigation order. A component whose
`Component::descendant_tab_stops` is false keeps its whole presentation
subtree out of traversal, up to the next surface or native window root, which
starts a scope of its own; `VirtualList::item_tab_stops(false)` uses it to make
a list with interactive rows one stop. Pointer presses, explicit focus and
focus restoration are unaffected, and traversal from a focused descendant
continues from its place in navigation order. A component may move focus on
Tab itself, as an editor moving to the next cell does; view, window and
application bindings never see an unmodified Tab ([layout and focus
hooks](component-and-host-authors.md#layout-and-focus-hooks)).

An element can opt out of native detachment; detachable tabs and explicit
runtime requests honor the same permission. Native multi-window support remains
experimental.

## User-write callbacks

Boolean controls and single-choice controls offer `on_change` after a successful
local write or remote proposal submission, not after authority acceptance; it
runs [in the input](callback-timing.md#in-the-input).
A [controlled](data-ownership.md#controlled-controls) `Checkbox`, `Toggle` or `InlineToggle` writes
nothing. Its `on_change`, like a controlled `InlineText`'s `on_save`, receives
the user's proposal where the other paths write.
Application writes, same-value choices and refused edits do not call it. Failure
propagates without rollback or replay. A redescribed handler replaces the old
one, including removal. Select closes before invoking its list-context callback;
application work queued with `EventContext::defer` runs after the list has
closed.
MultiSelect's `on_change` reports each user write of its bound value with the
values written: an EachToggle toggle, a chip removal in either mode and an
OnClose draft written by a committing close. Draft toggles, discarding closes
(Escape, hidden or removed owner, no space, modal conflict), unchanged or
conflicting drafts and refusals while denied never call it. A failing handler
keeps the write and the close, and is not replayed. Only the owner's
redescription replaces the handler; an open popup and its draft are kept.
A completed, admitted row click requests focus back to the popup search before
reporting the write, so a callback can replace that request. A callback error
keeps both the accepted write and the queued focus request; neither is replayed.
An incomplete or denied click makes no such request.
`MenuItem::on_change` on a toggle or radio row reports the row's new checked
state after its own write, once the menu has requested closure, with the
activating list's or title's context; choosing the selected radio row again
writes and reports nothing. Rows without a write of their own ignore it.
`ColorPicker::on_change` reports each committed user write that changed the
bound color, after the binding and its text fields hold it: a pointer
release, a key press or repeat, or a saved hex or channel field. Edits that
leave the color unchanged (a new hue for a color without saturation keeps the
bound value exactly), application writes, cancelled or revoked gestures and
refused text report nothing. The handler follows same-key redescription,
also in the popover form, whose retained picker otherwise keeps its binding,
options and drafts.

Parameter sinks run [at parameter delivery](callback-timing.md#at-parameter-delivery) and
cannot write to the runtime. A sink that must update bindings
sends to an application-owned `Mailbox`, whose handler runs in a later flush;
the recommended shape is a capacity-one refresh mailbox whose handler rereads
application state, sent to as the sink's last step after it recorded the
outcome, with a full mailbox meaning a refresh is already pending.
`ParameterHost::write_base` delivers the edit it ends before returning and
calls no sink otherwise; the writer forwards its own writes. No general signal
observer exists: these per-source callbacks cover user writes, outcomes and
the application's own writes.
