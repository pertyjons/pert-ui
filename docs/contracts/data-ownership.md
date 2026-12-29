# Data and edit ownership

Part of the [state, composition and interaction contracts](../contracts.md).

## Ownership paths

The paths are distinct:

| Path | Owner and behavior |
|---|---|
| `Signal<T>` / `ReadSignal<T>` | UI-local observable state. Reads register component dependencies; writes invalidate those readers. |
| `Parameter<T>` with a host | An authoritative application value with validated metadata and begin, preview, commit or cancel gestures. The host accepts or rejects edits explicitly. |
| Live data sources | Bounded, possibly lossy producer data for presentation. Consumers observe freshness, sequence and gaps; it is never an edit authority. |
| Described value with a change callback ([controlled controls](#controlled-controls)) | The application's model. The value arrives in the control's description and changes only by a new description; the control reports each user change as a proposal through its callback and never changes what it shows on its own. |

**Display controls.** A control that presents one application value and
writes nothing chooses the value's source at construction, as a choice
control chooses its options' ([choice sources](composition.md#choice-sources)): `new`
takes the value, which applies when the description is adopted and
changes only with a new description, so a collection row describes its
record's value directly; `bound` follows a `ReadSignal` from the
control's next update, and a same-key description with the same binding
keeps what was read. `ProgressBar`, `Spinner`, `ColorSwatch` and `Image`
have both. A control that presents text takes a `TextSource`, which
covers fixed and bound text (`Label::new`, `InlineReadout::new`);
`InlineReadout::formatted` formats a bound number. A presentation builder
takes the fixed value under its own name and a binding under its
`_signal` name (`Field::status` and `Field::status_signal`,
`Property::status` and `Property::status_signal`,
`Container::background_role` and `Container::background_role_signal`),
each replacing the other. `Permission`-typed builders follow the
permission rules instead; bindings that switch presence or work
(`View::visible_signal`, `ToolGroup::visible_signal`,
`Banner::visible_signal`, `LevelMeter::running_signal`,
`Trace::running_signal`) and an action row's mark
(`MenuItem::checked_signal`, `selected_signal`) have no fixed form.

## Shared records and line data

A `DataSource` view orders the records a projection visits. Project from the
application's chronological view before sorting the table. Apply a shared
filter before creating either presentation. The plot adapter retains only
numeric pairs. A filtered view forms a continuous line unless the host
supplies separate runs. Each series has its own x positions.

Publish a fresh `PlotData` when coordinates or their row identities change.
Clones share its identity. Guard pending point hits with this snapshot and
the series ID before looking up an original sample position. Selection uses
stable row keys. Offscreen rows remain eligible. The application decides
whether a selection affects highlighting or membership.

A `PlotEvent::Point` carries a shared snapshot, the series ID and original
coordinates. Check that snapshot against the current projection before
using an application-owned lookup. Local callbacks report successful
gestures once. An error propagates without undoing completed writes.

`Plot::bound` adopts a complete validated snapshot. Keep the same series ID
across changes in order, and assign a new ID on recreation. Series captions
belong to a snapshot. Rebuild sample annotations from the current record
key after an edit or filter. A fixed plot annotation stays at its domain
coordinates independently of changes in series membership. Shared links
store x in domain units. Cursor and window changes are separate signal
writes, and each panel owns its y window and local series visibility.

## Controlled controls

`Checkbox::controlled`, `Toggle::controlled`, `InlineToggle::controlled` and
`InlineText::controlled` take an application-owned value and a callback. They suit
data the application changes synchronously in its own model, such as the
records behind a list's rows or a table's cells, whose descriptions carry no
state owner. A controlled control has no host, revision or pending state, as
a parameter has, and no binding, as a signal-bound control has: nothing is
written by the control, and the callback is the only effect of a user change.

Presentation: the control shows the described value only. A user toggle or
save does not change what it shows; a new description with a different value
does. When the callback writes the application's model and that write
describes the control again, as a list's source replacement or a `Dynamic`
does, the next successful flush reconciles the new description before layout
and paint. A raw input call does not promise to settle the redescription its
own callback caused; painting is refused while presentation work is pending,
and the desktop host flushes before every paint, so no presented frame shows
the old value after the model accepted the new one. An application that
confirms later shows the old value until it describes the new one, and shows
a pending state from its own model if it wants one. Inspection and semantics
report the described value: `checked` for a checkbox or toggle, the resting
text for `InlineText`.

Refusal: the application refuses by not changing the value it describes.
Nothing is rolled back or replayed, because the control already shows the
model's value. An `InlineText` save ends the session before the callback
runs, so a refused save closes the editor and the typed text is gone. To
refuse while keeping the draft open, `InlineText::normalize` refuses with an
`InputRejection`, which runs before the callback exactly as with a bound
label; for `InlineText` its normalizer may read application state, never
write it, is deterministic and idempotent for a given draft and unchanged
observed state, and creates no dependency, so a refused draft is checked again
at the user's next save. A `bool` is always valid. Described text the editor
does not accept (`TextField::check` fails) is refused at adoption, as a
refused bound value is: the label keeps its previous text (empty if it never
had a valid one), draws the error outline, reports `binding_error` in
inspection, marks its semantics invalid, ends an open session unsaved and
cannot begin editing, and the next acceptable description ends the refusal.
This is the exception to validating descriptions up front that
[component redescription](composition.md#component-redescription) names.

Callback timing: the callback runs at the moments a signal-bound control
writes. `Checkbox`, `Toggle` and `InlineToggle` call `on_change` at a matched
primary release inside and a matched unmodified Enter or Space release, with
the negation of the value shown. Two activations before the next description
propose the same value twice. `InlineText` calls `on_save` at Enter and when
focus leaves the label, after the normalizer, with the normalized draft, only when it
differs from the described text. A new description, Escape, hiding, removal,
revoked permission, a refused draft and an inspection read never call it.
A callback error propagates from the input call, with nothing to roll back;
`InlineText` keeps its rule that a failing rejection report cannot swallow a
save report.

Redescription: the same value changes nothing, so a pending activation stays
armed and an open draft stays open; a collection may describe its rows as
often as it likes without disturbing an edit. A changed value is shown at
once: it cancels a boolean control's pending activation, so a press made against
one value never releases into a proposal against another, and ends an open
`InlineText` session unsaved, as an application write does with a bound
label. Changing the path under the same key, such as from `new` to
`controlled`, is a change of binding: a pending activation is cancelled and
an open draft ends unsaved. The callback follows each
description, including the constructor's, and a later `on_change` or
`on_save` builder replaces it.

A `Badged` wrapper reserves the theme item gap around its child. Each
corner has one replaceable indicator. Visibility and role changes affect
paint only. The margin stays inside the allocation. A dot has no input,
tooltip or focus behavior. Provide the meaning in nearby text.

The optional `RangeSlider` edits one local `SliderRange` signal. The
validated pair includes its scale and minimum separation. A drag retains
its starting interval, travel, part and signal revision. A different
binding or revision, loss of input, Escape or revoked permission cancels
the preview. Release writes both endpoints together. The retained tooltip
and focus survive same-source redescription. Each arrow step writes once.
`RangeSlider::on_change` runs [in the input](callback-timing.md#in-the-input)
after a release or key step (including repeat) writes a changed interval.
Previews, cancellations and external writes are silent. Errors propagate
without rollback or replay. Same-key redescription replaces or removes
the handler.
The slider has one tab stop. Space switches ends and Shift moves both.
Its track, handles and hover follow the standard slider theme.
`SliderRange::with_endpoints` validates an external replacement against
the stored scale, step and gap without writing or snapping either endpoint.

The tooltip and semantic text abbreviate continuous values by default.
`RangeSlider::format` replaces that presentation for the whole interval.
It is an evaluation callback and can also format the saved signal through
`map`. A new description replaces or removes it. A visible tooltip refreshes
in the event phase of the settling flush without restarting the drag.
Inspection properties preserve both exact endpoints.
Two host parameters would require a separate atomic edit protocol.

The optional `Gauge` displays the latest sample of each series on a shared
scale. The sources need not be time-aligned. Each quiet deadline uses the
runtime receipt time. Pausing freezes the display and releases subscriptions.
Missing and disconnected readings have distinct inspection states and no
pointer. The series rejects nonfinite samples before delivery, so they do
not replace or refresh the last accepted reading. Warning latches and reset
actions belong to the host.

## Parameters and gestures

Parameter identities are independent of labels, order and numeric value.
`ParameterSnapshot::preview_or_base` borrows the active preview or, until
one exists, the base. An effective overlay may lie outside the editable
domain and never changes this choice. An unavailable snapshot retains
only last-known data.
`ParameterSpec<T>` defines a validated domain and default. Normalized positions
are finite values in `0.0..=1.0`; presentation formatting does not change the
canonical value. Backspace on a numeric control and double-click on a knob or fader
preview and commit the typed default directly, even for nonlinear mappings.
`NumberFormat::display_text` runs the same display and dynamic unit callbacks
as the resting control. It joins a nonempty unit with one space. Literal
units belong to the individual control. Editable fields still keep the unit
outside the draft. Formatting application text uses neither editing nor
parsing callbacks.
Cloning a `NumberFormat` preserves its callback identity: an
unchanged clone on a numeric control retains layout during redescription. New
callbacks or changed format metadata request new measurement. This is an
invalidation contract, not a measured rendering-speed guarantee.
Boolean, continuous, stepped and choice families retain their
own value semantics. A continuous value keeps every digit the application writes.
What a person enters is rounded, by the same rule in every control: to the decimals of
`ParameterSpec::with_decimals` or, without them, to those that the drag or the step can
tell apart, while a typed number is saved as it is. The bounds and the default stay exact,
and a gesture that ends without a change leaves the value untouched.
An external base change may supersede a local preview;
rejected or stale host edits use the explicit resynchronization path. A gesture
reserves its terminal outcome at admission, so commit or cancellation is not
silently dropped when delivery fills.

## Component notifications

Application-relevant selection and expansion state a user can change inside a
component is observable: either the
application binds it with a `Signal`, or the component reports each change
through a callback with a `ChangeOrigin` (user, reveal, workspace restore,
re-description, presentation or application), so an application can tell user
navigation from changes it caused itself. `Tabs::on_select` and
`Accordion::on_change` follow this rule. A `ListSelection` is bound state the
application can read, and `VirtualList`, `Tree` and `Table` also report each
change of it through `on_selection_change`, with both the active item and the
selected keys: a collection observes its selection when it updates and reports
the origin of the latest write, `User` for a click or a key on any collection
sharing the selection and `Application` for a write through the selection or a
controller, including a filter moving the active item off a hidden row, so writes between two updates of one collection
arrive as one change. `ListSelection::set_mode` changes the mode for every
clone; narrowing to a single selection that drops keys is such an application
write, and a mode change that alters no key is not reported. The two names mark that difference: `on_select` reports
each settled tab change; `on_selection_change` reports a collection's bound
selection as observed at its update, coalescing writes between updates.
Committed geometry is observable too:
scroll offsets, split, region and label-column preferences and floating-frame
placement report through `on_scroll`, `on_resize`, `on_frame` and
`ToolWindowChangeKind::Geometry`, besides inspection and workspace capture.
See [permissions](composition.md#permissions-and-availability) and
[geometry notifications](composition.md#geometry-notifications).

These callbacks run [after settling](callback-timing.md#after-settling): in an event phase
once the update and layout waves of the flush that follows the change (or of
the flush in progress) have settled. They see the new state, run in the order
the changes happened, across components too, and may write bindings, which
the same flush settles. A custom component reports its own changes the same
way ([reporting component
notifications](component-and-host-authors.md#reporting-component-notifications)).

Input entry points and reveal operations settle in a flush of their own, so a
change they cause is delivered before they return when its current presentation window is
visible and preparation succeeds.

A failing callback never undoes the change; the remaining notifications are
still delivered and the first error is returned from the flush. A component
removed before delivery reports nothing. Removing a callback discards
its pending payloads but retains request positions, so reinstalling one cannot
move newer changes ahead of another component's notifications.

`ListController::mounted_count` publishes the adopted row count after layout,
including overscan and rows pinned by focus, capture or `keep_mounted`.
A released row can change this count without changing `scroll_position`.
Intermediate layouts coalesce. The first successful report replaces `None`
even for zero rows. The last report remains available while hidden or detached.

### Delivery order and hidden windows

Ready requests follow global FIFO order across visible presentation windows.

Hidden native windows retain requests without blocking visible windows or keeping
a deadline due; showing them resumes delivery. Hidden components in visible
windows still receive callbacks. Presentation settles again after callback
writes, without delivering mailbox values, deferred tasks or timers a second
time in that flush. Callback failures consume their request once; preparation
failures retain undelivered requests.

Reentrant requests join the next frontier. It runs in the same flush if the
preceding frontier settled presentation work, including recipient preparation;
otherwise requests wait for the next flush. Notification followups share the
update-wave budget. An exhausted notification budget is not restarted for pending
reveals; ordinary queued reveals use their normal flush budgets, so independent
requests and path depth do not count as feedback.

ToolWindows reports interleaved layout changes in request order, separately from
its housekeeping. The [implementation notes](../internals.md#notification-delivery)
record how delivery is prepared.

### Failures and input cleanup

A failing input callback, or a failing notification that its dispatch caused,
cancels that input, as `HostIntegration::cancel_input` does. Errors from older or
unrelated work, such as a request an earlier input caused, still propagate,
but without cancelling another event's focus, capture or drag. An ordinary
update failure during the native-key preflush, including in another visible
window, prevents the key's dispatch and cancels input in the selected window;
older and external notification failures keep their own preservation policy.
Which component's input a failure cancels, and when cleanup is not repeated, is
[described for component authors](component-and-host-authors.md#failure-cleanup-in-components).

Command actions retain their explicit failure boundary: an error returned by
the action cancels input, including a nested runtime error the action chooses
to propagate. An action
can catch an unrelated nested delivery error and remain successful. Deferred
application callbacks have the same explicit returned-error boundary; caught
nested flush errors do not classify subsequent work. Parameter delivery runs
without the current input's provenance, so a failing sink cancels no input.

## Producer data and mailboxes

A time-critical producer may use only the endpoint documented for callback-safe work.
Its bounded, preallocated path has explicit overflow and reclamation behavior.
Ordinary UI senders and worker mailboxes have different thread and failure
contracts. Mailbox handlers, background results and interval ticks run [at the
next flush](callback-timing.md#at-the-next-flush), or in the application service while no
window can flush. A mailbox handler receives `&mut Runtime` with each value, so
a tool or worker command can change the application's data, reconcile its
views and answer from the result in one UI-thread operation. A delivery
captures all mailbox frontiers before invoking any handler; values sent
between handlers wait for the next delivery regardless of registration order.
Concurrent worker sends join the current delivery only when accepted before
their inbox's frontier is captured. In a flush, handlers run after live
sources drain. In the application service with every root hidden, no source
has a presented subscriber, so samples stay queued for a root's flush. A
source's first visible subscriber discards what was published before it, as a
returning one does, so a value published only once belongs in a mailbox. While a
shown root waits for a withheld redraw, its pending wake is kept for the
runtime's next flush and handlers read what the last drain left. Sources are
shared by the runtime, so that flush may be another root's or one a handler
runs. Either way the service consumes the wake that brought it, so the next
send wakes the host again. Closing or dropping a mailbox immediately cancels
its undelivered values, including a captured delivery frontier.
An `App` initializer returns a mailbox or other application-lifetime value in
its application state, which `App` keeps until the application ends;
`Runtime::keep_alive` owns one until shutdown for code that has only the
runtime, such as a custom host, so neither needs to find another owner for it.

`Runtime::spawn` runs one unit of work per call on a new thread and delivers its
result to a UI-thread callback through a runtime-owned mailbox, in arrival
order with the other mailboxes. At most `Runtime::MAX_BACKGROUND_TASKS` tasks
wait at once; each holds a reserved place in that mailbox, so a worker's send
never finds it full. Cancellation discards an undelivered result but cannot stop
the thread; a panicking work delivers nothing and fails the flush or
application service that receives its outcome with `BackgroundPanicked`. The work holds no UI handle, and the
helper is not a callback-safe endpoint. `EventContext::spawn` queues the same
call from a callback with `EventContext::defer`: the start belongs to the
application and runs at the next flush, or application service, whatever happens to the widget or its
window, its receipt reports the start rather than the result, and only
shutdown cancels it before it starts.

`Runtime::start_interval` repeats an application callback on the UI thread. It
belongs to the application rather than a window or component, so focus loss,
input cancellation and hidden windows do not stop it; the native host runs a due
timer even while a window's redraw is withheld. A late tick does not catch up,
a failing tick keeps its timer, and at most `Runtime::MAX_INTERVALS` timers run.

Live telemetry revisions also report loss/rejection changes, but freshness and
receipt time describe accepted values: loss alone cannot refresh an old value,
and clearing retained data resets its receipt time. Notified sources may drain
again at the same runtime time when a new wake arrives; resuming a suspended
source may also change its revision without advancing time.
