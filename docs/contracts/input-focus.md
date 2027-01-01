# Input and focus

Part of the [state, composition and interaction contracts](../contracts.md).

## Physical keys and held actions

Physical held-key state is distinct from committed text and IME composition.
Multiple simultaneous keys and OS repeats are represented independently.
Native numpad keys retain distinct physical identities regardless of NumLock.
`KeyboardState::control_key` captures a native key's named control meaning at
its initial press and retains it through repeat and matching release. Controls
choose actions from that meaning and retain physical event codes for gesture
ownership. Editor delivery preserves the same named meaning, independently of
the native committed-text payload. A held named control cannot start inserting
text when NumLock/layout changes its logical meaning; unchanged printable named
keys retain text delivery. Focus loss and input cancellation clear both
physical holds and their captured meanings.

Components release held actions on focus loss, hiding and unmount. The first
pointer or keyboard modality to arm an activation owns it until release or
cancellation. Pointer capture permits a gesture to finish outside its original
hit rectangle. Escape and context loss cancel temporary interaction according
to the component's contract.

With no focus, ordinary key dispatch starts at the first visible component
in navigation order that opts into `Component::receives_unfocused_keys`
and passes modal admission. This lets F10 enter a menu bar on a fresh
window. Command routing retains opt-ins at layout and rechecks them at
delivery, so an idle key need not rediscover every child surface. A component
that starts opting in requests layout. Ordinary dispatch follows composition,
capture, held input and Tab routing, without changing the command target. An
unhandled key still reaches the usual command bindings.

## Stacking and hit testing

Overlapping content draws and takes pointer input in one order, which hover,
cursor, focus and drag targeting share; logical navigation, layout and retained
identity do not change with it. ToolWindows keeps center/docked content below
overlays and floating frames, and allows floating frames to raise among their
peers. Surface outside-press dismissal uses the surface root's clipped bounding
rectangle, including transparent body gaps. ToastHost uses actual toast
rectangles so transparent gaps reach content behind it. Toast selection follows
stable IDs and picks the first surviving following toast, then nearest
surviving preceding toast, then first newly visible toast. Custom stacking
parents and hit regions are [described for component
authors](component-and-host-authors.md#stacking-hit-testing-and-pointer-refresh).

## Activation and navigation keys

Default activation starts with unmodified Enter or Space. Modified activation
keys are left to command bindings while idle. The matching release of an armed
activation still completes it if modifiers changed after the press; repeats and
unmatched releases never activate it. Command repeats require that command to
own the admitted physical press; a repeated event cannot start a new command
because focus or modifiers changed while a component owned the press.

Navigation keys (arrows, Home/End, Page Up/Down) follow the same admission.
A new press acts only unmodified or with the modifiers its component documents.
Examples are Shift for fine steps or range extension, Control for moving
without selecting, and Alt for reordering or moving a frame. Other chords are
left to command bindings. Repeats and the release of a key the component
already owns keep working when modifiers change. Text editors keep their own
text chords, such as Control+Up to the start of a field.

Arrow keys wrap past either end in a short closed set, where every item is in
view: menus and choice popups, tabs, radio and segmented groups, toast
actions, tool stripe buttons and accordion headers. They stop at the ends of
lists, trees and tables, whose rows scroll. PageUp and PageDown never wrap.

Shift with an arrow is the fine step wherever a key adjusts a quantity: value
controls, and the dividers of a split, a tool window and a property grid,
which move 8 logical pixels by an arrow, 1 with Shift and 32 by PageUp or
PageDown.

A list or tree with `find_by_typing` moves to the next row whose text starts with
what is typed while it has focus. A character within a second of the one before
extends the search, and Space belongs to it while it runs. The list handles that
Space, so it neither selects nor reaches a command. Letters are only text to the
list: a command bound to one without modifiers gets its key first, and that key
then types nothing.

## Commands and modal admission

Commands have application, window or view scopes. Physical key identities and
localized text remain separate. The library's own words come from the
installed `UiStrings` table, read by components in their update, so installing
another table invalidates only its readers; developer-facing text (error
messages, inspection property names, shortcut key names) stays English, and
the library ships no locale data. Modal dialogs trap focus in their scope;
nonmodal surfaces and tooltips have different dismissal and hit rules. A
nonmodal surface closes when focus moves outside its owner, or out of the
surface after having been inside it, including to the surface's own anchor.
Escape first dismisses shown tooltip help in the window and is consumed by
that; only an Escape with no help shown reaches other surfaces, the focused
component and command bindings.

Automatic pointer-press focus first uses the nearest focusable component or
ancestor. If that walk instead reaches an admitted interactive surface root
that already contains focus, it stops there and preserves focus, including
when the root itself holds focus. This applies to popovers, menus and dialogs;
tooltips and notifications are excluded. The surface must still declare its
admitted kind. An inner surface that does not contain focus does not stop the
walk from reaching an enclosing surface that does. Explicit or queued focus
requests, Tab and outside presses keep their ordinary behavior. In particular,
a nonmodal surface with no focusable content can retain focus on its opener;
with focus already outside, an inside press can still follow the ordinary
ancestor walk and dismiss it.

Modal-blocked key bindings yield to admitted dialog input and do not own the
physical press. A disabled binding still reserves its chord, and commands
explicitly permitted in modals retain that admission. Direct and queued targeted
text commands validate the target's current modal scope before editor mutation
or clipboard access. A blocked queued request reports `ModalBlocked` from the
flush, is spent, and leaves later requests queued. A text command never moves
focus, except `TextCommand::BeginEdit`: an editor with a resting state answers
it as its own Enter/F2 does, beginning the edit and requesting focus for its
editing part, and answers `Unavailable` wherever that key does nothing. The
request settles at a flush: at the next one after the synchronous
`Runtime::text_command`, and at the end of the delivering flush for
`EventContext::request_text_command`.

### Setting a number

`Runtime::set_number` sets the number of a slider, a knob, a fader or a number
field as one complete edit, for tools that name a value rather than a gesture. The
number is in the unit of the component's semantic value. It never clamps or rounds
beyond `f32`, so a number with more decimals than the parameter keeps is refused, moves
neither focus nor pointer, and leaves a gesture or draft in progress as it is
(`SetNumberOutcome::Unavailable`), also a gesture in another view of the same parameter.
A draft typed in another view ends, as it does with every other write. Pending
changes are carried out first, so that the number meets the present bounds and
permissions. A number
that a field's normalizer would change is refused. Refusals go to the caller only:
neither `on_rejection` nor `on_range_request` runs. A custom component takes part through
`Component::set_number` when it reports a number with the action `SetValue`.

### Tooltip help

Every built-in help surface follows one set of rules: `Tooltip`, an ellipsis
label's help, and the inline segment and toggle controls' help. Help is small
and stays clear of its anchor. For a custom owner that declares
`SurfaceKind::Tooltip`, the runtime supplies the side, gap, window-edge
placement, input exclusion and the dismissals by press and Escape below; the
owner supplies the look, the delay and its child's visibility, and should
hide on `dismiss_surface` until the pointer and focus have left, as the
built-ins do. Wrapping `Tooltip` gives a custom anchor all of it; the
surfaces guide shows a custom owner.

For parts painted by a single owner, `PartTooltip<K>` provides the timing,
themed panel and measurement. The owner hit tests by stable key, supplies
the local rectangle on update and forwards every press, even before the
panel exists. A miss or an empty rectangle ends hover. Repeating a hit
does not invalidate the owner. Recompute the hit when content moves under
a stationary pointer. An eligible part waits 500 ms, including after a
drag or a change of part during the wait. While visible, help switches
directly between parts without another delay. A dismissal suppresses the
current key until the hit changes. The helper is pointer-only. Built-in
keyboard controls retain their own focus rules and delay on retargeting.
Custom timing and content remain possible through the surface contract.

`DragTooltip` uses the same surface for immediate feedback during a gesture.
The owner mounts a retained panel, starts showing it after its own drag
threshold, and supplies text and an owner-local point during events. Reuse
the point for a fixed anchor. The center stays within the owner even during
capture outside its bounds. A 10 × 10 logical pixel rectangle around that
center reserves space before the usual gap. Only the anchor is fixed.
Text width and available space can change the panel's position. No hover
timer or focus trigger applies. A forwarded dismissal suppresses further
updates until the gesture ends. The owner ends the gesture on release or
cancellation, handles Escape in `dismiss_surface` while visible, and clears
the helper during input reset. The helper owns no capture or model edits.

`Tooltip`, `PartTooltip` and `DragTooltip` have no shadow by default. The last `shadow`
or `shadow_role` sets the outer shadow. It does not change hit testing,
the panel size or placement. The window clips the shadow to the side
facing away from the anchor, above or below for diagonal placement.
A panel cut to fit keeps its allocation as its clip.

- **Look.** Help text is `TextStyle::Micro` in `ColorRole::OnTooltip`, inside
  a `PaintRole::TooltipBackground` fill (base `ColorRole::Tooltip`) with a
  `ColorRole::TooltipBorder` outline, `MetricRole::TooltipPadding` on every
  side and the theme corner radius. The three color roles follow `Surface`,
  `OnSurface` and `Divider` and the fill uses the panel surface recipe, so by
  default help looks like the other floating panels, while an application can
  restyle help alone. Text wraps at `MetricRole::TooltipMaxWidth`, or the
  window width when that is narrower; help never scrolls. Help is never
  narrower than its padding and outline, even under a smaller maximum.
- **Side.** When help is shown, the runtime picks one of eight compass
  directions from where the pointer is over the anchor, when hit testing
  finds the anchor or its content there in the layout that shows the help, so
  a sibling moved over the pointer in the same flush counts, split into
  thirds of the anchor on each axis: the upper third prefers north, the
  lower third south, the left third west and the right third east, and
  corners combine them. The middle third prefers north, and so does help
  shown for keyboard focus with the pointer elsewhere. The side help takes,
  after any fallback below, is kept while the help stays shown and still
  fits, also when the pointer or the anchor moves; showing help again picks
  it again.
- **Distance.** Help keeps `MetricRole::TooltipGap` from the anchor's bounds
  and never overlaps them. North and south center help on the anchor, east and
  west center it vertically, and a diagonal puts help's nearest corner the gap
  away from the anchor's corner on both axes.
- **Window edges.** A preferred side that does not fit inside the window is
  replaced by the opposite side, then by north, south, east, west, north-east,
  north-west, south-east and south-west in that order. North, south, east and
  west may slide along the anchor's edge to stay inside the window; a diagonal
  fits only where it is. When no side fits whole, help goes north or south,
  whichever has more room, slid inside the window and cut at its edge; help
  is clipped to that room and never paints over the anchor. An anchor that
  fills the window leaves no room, and then no help is visible.
  Placement uses the help owner's window: a detached window places help
  inside its own viewport, and zoom changes only the anchor's bounds.
- **Anchor.** The anchor is the help owner's bounds. An owner that paints
  several parts itself and shows help for one at a time gives that part's
  rectangle with `ArrangeContext::set_help_anchor` in every arrangement, and
  requests layout when the part changes; side, gap and window-edge rules then
  apply to that rectangle. `InlineChoice` anchors help to the segment it
  names and a tool window stripe to the button it names. The method is the
  whole mechanism: a custom component uses it the same way.
- **Showing and hiding.** Help shows after 500 ms of hover or of focus inside
  the anchor, with one runtime deadline. Any pointer press in the window hides
  shown help and cancels pending help on the pressed anchor. Like an unmodified
  Escape, which hides shown help and is consumed by that, a press keeps the
  anchor's help away until the pointer leaves the anchor, and keeps focus
  inside it from showing help until focus leaves. Clicking a control therefore
  never shows its help afterwards because the click focused it, even when the
  click renames the control. Each segment of a segmented control is its own
  anchor here, so moving to another segment after a click shows its help.
  Help never takes focus or pointer input, and a
  press is never consumed by hiding it: a failure to hide help is reported
  after the press reached its target.

### Native and headless key entry

A native host delivers keys through `Runtime::command_key_input`, which routes
command bindings and held-input registrations before components.
`Runtime::key_input` is the headless entry point that routes neither; a test
that claims what an application's user sees from a key must use
`command_key_input`. A menu
closes before invoking its selected action. Tooltips never take focus. For
component-specific keyboard behavior, use the guide and each component's rustdoc.

## Reveal and focus

A reveal makes a possibly hidden target visible. `Runtime::reveal` opens the
containers on the target's presentation path from the outermost inwards through
the public `Component::reveal_child` hook, settles update and layout after each
change and revalidates the same `WidgetId`, then scrolls with the focus reveal
path. For each scrolling ancestor, `Component::reveal_through` receives
the immediate presentation child's key and the target's current window
bounds. This distinguishes overlapping regions whose bounds coincide.
The default forwards to `Component::reveal`. After a placement change
the runtime settles layout and rechecks the target path.
`Runtime::reveal_and_focus` also focuses a focusable target. A
non-focusable one is revealed without claiming focus. A container changes only
state it owns, through its ordinary transition (`Tabs` selects the tab, a
`Collapsible` or `Accordion` expands the section), and the default hook
refuses. Visibility the application binds, explicit
`Runtime::set_visible` hiding and modal blocking are typed refusals, and opening
the path is not atomic: containers opened before a refusal stay open. A target
the reveal unmounts is reported, never resolved again by key. A component
queues a reveal with `EventContext::request_reveal` or
`request_reveal_and_focus`, whose receipt always reaches a terminal status, and
a target in another native window gets a requested activation, not a
guaranteed raised window. Collections reveal rows
by key and report the mounted row's identity, since a row has none before it
mounts. Search-and-jump uses one command per destination rather than a
destination registry.

Historical reveal refusal Debug records immutable runtime-local identity,
omitting the handle's live mounted state. The same formatting propagates through
outcomes, terminal statuses/receipts and driver errors after unmount or runtime
drop; standalone WidgetId Debug remains live. A host-hidden native window
returns the operational `RuntimeError::Hidden`, including through queued reveal
receipts and content jumps. Retry once the host reports the window visible;
this differs from an explicit `set_visible` refusal.

## Content search

Content search reads what components already report: their semantic names and
values, the names of their semantic items (`Semantics::items`), such as a
toast stack's toasts, a menu's commands or an unselected tab's title, under
the inspection phase. A grouped choice value or item is matched and reported
as a dropdown shows it, its group and name joined as "LFO 1 › Out", so equal
names in different groups give distinct hit texts; the item hit keeps the
item's index. It also reads the rows a collection such as `VirtualList`
offers beyond its mounted children ([content search
hooks](component-and-host-authors.md#content-search-hooks)).
An item hit (`ContentField::Item { index }`) targets its component: the index
is the item's position when the search visited the component, not an
identity, and a jump reveals and focuses the component, not the item. Each
component's items are copied once, when it is visited, so a continuation
neither repeats nor skips one and a later change is seen by a new search; the
copy is charged as the visit, whatever its size. Order within a component is
its name or value, its items, its unmounted rows and then its children.
Search keeps every report: distinct components that report the same text give
distinct hits, with no merging of equal labels, since different options may
share a label and the hits have different targets. A `VirtualList` that
reports its rows as items (`VirtualList::report_items`) gives an item hit for
every matching row of its source, mounted or not, beside its mounted rows' own
hits and, for a source that also offers `ListItems::text`, an unmounted row's
`Row` hit; so an open `MultiSelect` option can be found as its trigger's item,
its popup list's item and its row. Lists expose their current bound
source even when hidden after an earlier presentation, and search reads
current source rows without updating, laying out or mounting presentation.
After a requested reconciliation of a collection's rows fails, search skips
its retained row children until a later child request succeeds.
Unavailable bound rows propagate their typed read error, rather than exposing
obsolete children. It keeps no index and schedules nothing; a held cursor retains
the owned row sources it has visited until it is dropped. A search is
a cursor whose every step is bounded by a work budget (one unit per component
examined while finding the window roots, per component visited, per item
examined, per mounted row indexed and per row examined) and a result limit, so a search with no
matches over a large tree is bounded per call; a mount, unmount, changed
searchability or a replaced source of any collection the search has started on
makes the next step `Stale` instead of returning results from a tree that no
longer exists. Modality is judged in each component's own window, and a
collection a modal surface blocks offers no rows. A subtree excluded with `Element::with_searchable`,
the value and items of a protected component, the items of a component that
names its children, components a modal surface blocks and rows a source does
not describe are never found.

A jump reuses the reveal path and reports its typed outcome; a row is revealed
by key through the collection
first.

## Command palette

A command palette lists an owned snapshot of the commands its captured context
reaches and ranks it with a pure, replaceable matcher. Choosing a row closes
the palette before the command is queued with the captured context, so a modal
palette never blocks its own command or hides the destination it reveals;
invocation revalidates scope, modality and enabled state when it runs. A
command that did not run, including a destination whose reveal was refused
and reported as the action's error, reopens the palette with its outcome
instead of being skipped, and the controller keeps the receipt.

## Drag and drop

Pointer focus on a tool stripe preserves the enclosing scroll offset
during a button press. Explicit keyboard focus still reveals its target.

An armed tool window stripe button starts a permitted drag when the
pointer distance reaches `DRAG_THRESHOLD`, including equality.

Drag and drop is a runtime session between components in one window. A source
publishes an application-typed payload and allowed operations. The runtime finds
the target while the source holds capture; both sides receive a terminal
outcome. A refused drop, cancellation (including removal) and a release that
nothing claims, over no target or outside the window, are distinct outcomes.
Built-in list, tree, tab and table reordering build on this contract; the
application still owns its collection order. Dragging to another
application is not part of this contract.

## Closing a window

Returning a detached view to a hidden destination (whether through explicit
redock or an accepted close with `DetachedClosePolicy::Redock`) is allowed only
when its logical parent opts in through `Component::accepts_hidden_redock`;
otherwise redock requires a visible destination. The runtime checks admission
before and after input cleanup. It retires the detached window once, calls
`child_redocked` and skips focus restoration for a hidden return. A visible
return focuses what was focused last in the detached window, or what was
focused when the view was detached if nothing was since. Owners must
handle that return without revealing a view or claiming focus.
`ToolWindowLayout` accepts its panels: an unrequested close collapses them to
the stripe, while a controller-requested dock or collapse keeps the requested
state. The containing tab stays inactive and retained state survives. Other
parents, including `Tabs`, keep the default refusal.

A close request, from the window system or `Runtime::request_close`, is
admitted before `App::on_close` runs, so the close policy sees what the user
typed. The windows an accepted close discards are affected: a detached
window's own, or every open window for the main window, which ends the
application. Admission releases each affected window's focus through
`HostIntegration::clear_focus`, as a deactivation does, and selects the previously
selected window again; each recipient's `focus_lost` runs and queues its error
in its window, and the runtime-wide held keys and held-input registrations end.
Each focused editor makes the [draft policy](text-drafts.md#draft-policy)'s focus-loss
save attempt, which closing does not change: a local draft its rules accept is
saved, a refused one stays, a parameter draft is cancelled, and an
`EditorSession` reports `FocusLeft` with the outcome unless the edit already
ended. Drafts kept elsewhere, such as by a disabled or unfocused field, are
untouched; the editors' `on_modified` reports them, so a close policy can
count them.

When no window is in component-error backoff, admission then flushes the
affected windows: the detached window alone, or every window through
`HostIntegration::flush_windows`. A failed `focus_lost` aborts the close through `on_error`,
without replaying the request; a hidden window is not flushed. While any window
backs off nothing is flushed, so closing never requires a failing update to
succeed first, and `App::run` returns the pending error when the application
ends. A detached window closed while it waits to retry keeps that error for
`run` to return at exit.

The policy runs with the closing window selected. On a synchronous `KeepOpen`,
each affected window whose focus admission released focuses that component
again when nothing in the window holds focus after the callback and
`Runtime::can_focus` still admits it; a hidden, unmounted, unfocusable (such as
disabled) or modal-blocked component leaves focus cleared. The affected windows
are flushed again first, so what the policy changed applies before that check;
since that flush and focusing's reveal can retry a failing update, nothing is
restored during backoff. `Defer` and
`Close` restore nothing. An accepted close that the runtime refuses, because the
view holds an open modal dialog or its destination is hidden, leaves the window
open, restores focus as a synchronous `KeepOpen` does, fails its receipts with the
refusal and reports it through `App::on_window_error`, as a refused redock
request; after a `Defer` nothing is restored. A failure in one window request
leaves the ones queued after it for when error recovery continues.
Whatever the decision, the native
host forgets the component an affected window recorded to focus on
reactivation. `HeadlessApp::admit_close` runs the same admission without a
window; coalescing repeated requests while a decision is deferred, the
receipts and applying the decision stay with the native host. A host other
than `App` follows [its own steps](component-and-host-authors.md#custom-hosts).

## Runtime shutdown

Runtime shutdown cancels adopted sessions and accepted pending requests while
participants are mounted. Targets and observers receive Leave before the source's
Cancelled outcome. Replacement drags are refused during teardown. Cleanup
continues after failure; its first error per cancellation operation and previously
queued cleanup errors remain typed in `HostIntegration::take_shutdown_errors`, including
when their native window is retired. Outside shutdown, retirement appends queued
cleanup causes to a surviving window rather than discarding them. Terminal
OwnerRemoved failures are queued individually and do not retry the removed owner;
an earlier coalesced surface-dismissal cause remains observable. Within a window,
focus/terminal-removal errors keep FIFO order before that stored surface cause.
A visible surviving window stays due until delivery; no global chronology across
windows or error kinds is promised. The native App host drains that report even after initialization or event-loop
dispatch failure, and [custom hosts](component-and-host-authors.md#custom-hosts) drain it themselves. If
cleanup failed,
AppError::Shutdown retains the original terminal result and all cleanup causes
in report order; otherwise the original result is preserved. Terminal cleanup
does not enter component retry policy after the runtime has closed.

Shutdown stops interval timers and discards background results still on their
way, without waiting for running work, and drops values kept with
`Runtime::keep_alive` last, after components have unmounted and parameters have
ended their edits, in the reverse order of keeping.

## Calling the runtime from callbacks

Components never receive the `Runtime`: their callbacks get an
`EventContext`, `UpdateContext` or a paint or layout context, and a signal
write during update, layout, paint, inspection or delivery fails with the
matching `WriteDuring…` error. These callbacks do receive the runtime:

| Callback | Access | May call |
|---|---|---|
| Deferred task (`EventContext::defer`, `EventContext::defer_while_shown`, `Runtime::defer`) | `&mut Runtime`, during the next flush | Any operation, including those that flush |
| Command action (`Runtime::register_command`) | `&mut Runtime`, during invocation | Any operation, including those that flush; invoking itself is a `BorrowConflict` |
| Interval tick (`Runtime::start_interval`) | `&mut Runtime`, in a flush at or after its due time, or in `HostIntegration::service_application` | Any operation, including those that flush; a flush nested in a tick does not run that tick again |
| Mailbox handler (`Runtime::mailbox`) | `&mut Runtime`, in the next flush or `HostIntegration::service_application` after its value arrives | Any operation, including those that flush; a flush nested in a handler delivers no further mailbox values, and the window selected before it is selected again afterwards |
| Command enabled predicate (`Runtime::command_enabled`) | `&Runtime` | Read-only queries; it cannot change state |

`App`'s initializer and policies also receive `&mut Runtime`, always outside
a flush, as their rustdoc describes. The initializer (`App::new`) runs before
the native event loop starts, or in `App::headless`; `on_close`, `on_error`
and `on_window_error` run from the native event loop, and `on_close` also
from `HeadlessApp::admit_close`, which has no event loop. The three policies
also receive the application state the initializer returned, by `&mut`
after the runtime, one call at a time; none runs when the initializer
failed. The state is opaque to the library, which keeps it and never reads
it, and it is dropped after the runtime has shut down, on every path.

These operations flush internally, settling update and layout before they
return: `flush` and `HostIntegration::flush_windows`; the input entry points
`key_input`, `command_key_input`, `text_input`, `HostIntegration::text_preedit`,
`text_input_to`, `text_input_if_focused`, `text_preedit_to` and
`pointer_input`; `focus`
when it scrolls an ancestor to reveal the target, and `focus_next`; `reveal`,
`reveal_and_focus` and `reveal_child`; and `invoke_command`, which flushes
every window before admission. A flush nested in a deferred task delivers no
further deferred tasks: tasks queued before delivery started run in order
after the current one, and tasks queued during delivery wait for the next
flush. Likewise, commands queued while queued commands are delivered, and
reveals queued while queued reveals run, wait for the next flush. A flush
nested in a task does deliver due timers and mailbox messages; one nested in a
mailbox handler delivers due timers but no mailbox messages, which wait for
the next delivery. A nested flush may advance the runtime's time; the outer
flush, and `flush_windows` for its remaining roots, then continue at that
later time rather than reporting it reversed.

The three calls share one queue, delivered in enqueue order, with
`Runtime::MAX_TASKS` places across them. They differ in what cancels a task
before delivery and in the window selected while it runs:

| Call | Cancelled before delivery when | Window selected while it runs |
|---|---|---|
| `EventContext::defer` | the runtime shuts down | its widget's window while the widget is mounted, wherever detaching or redocking moved it; once the widget is gone, the window it was queued in while that window is open; otherwise unchanged |
| `EventContext::defer_while_shown` | its widget is unmounted or not effectively visible (hidden itself or through an ancestor, on a closed surface, in a hidden native window), or the runtime shuts down | its widget's window at delivery |
| `Runtime::defer` | the runtime shuts down | unchanged: whichever window the delivering flush has selected |

`EventContext::defer` is the deferral for application callbacks, including
those on surfaces that close before the next flush (a `Select` change, a menu
row, a picker's choice, a dialog's Save button) and in detached windows that
the callback closes or redocks: the work runs after the closure, and an
operation whose targets are gone reports their error, such as `Unmounted`,
from the flush instead of disappearing. `defer_while_shown` serves a
component's work on itself, which ends with the component as its timer does.
Its `ShownTaskReceipt` is `#[must_use]`, since nothing else reports that
cancellation; the `TaskReceipt` the other two calls return may be dropped, as
`cx.defer(...)?;` does.
Routing never cancels a task or fails; a window that is not open is skipped,
and after the task the earlier selection is restored while its window is
open. Work that must address the window the event came from captures
`EventContext::native_window` and selects it in the task.

These rules decide only whether a queued task is delivered. Once delivered, a
task is executing and nothing cancels it: if its action calls
`Runtime::shutdown`, the shutdown cancels the tasks still queued and refuses
new ones, and the executing task records its own result, `Succeeded` or
`Failed`, when the action returns. If the action panics, its receipt reads
`Cancelled` as the task unwinds, and the tasks behind it stay queued until the
next delivery or shutdown. From the moment shutdown begins, every call refuses
with `Closed`, including from cleanup callbacks that shutdown runs, so no
queued task's receipt is left `Pending` after `Runtime::shutdown` returns. A
task whose action is executing, and calls `shutdown` itself, keeps `Pending`
until its action returns and records its own result.
