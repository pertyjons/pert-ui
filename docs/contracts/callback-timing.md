# Callback timing

Part of the [state, composition and interaction contracts](../contracts.md).

A callback the runtime calls later, or during an event, runs on the UI thread
at one of a few moments: its timing class. The class says only when the
callback runs. What it may do, whether changes are coalesced, what cancels it
and what a failure leaves behind are [separate
properties](#properties-beside-the-class), which vary within a class; each
callback's rustdoc names its class and states those properties.

| Class | When it runs | For example |
|---|---|---|
| [In the input](#in-the-input) | inside the input or focus change that caused it | a button's action, `on_change`, `on_save`, `on_activate` |
| [After settling](#after-settling) | in an event phase once the flush's updates and layout have settled | `Tabs::on_select`, `on_selection_change`, `on_scroll`, `on_modified`, `Table::on_edit_end` |
| [At the next flush](#at-the-next-flush) | at the start of a later flush, before components update | deferred tasks, mailbox handlers, background results, interval ticks |
| [At parameter delivery](#at-parameter-delivery) | when the runtime delivers a parameter edit's event | `ParameterHost::on_outcome`, `RemoteHost::on_submit` |
| [Evaluation](#evaluation) | whenever the runtime needs the value it computes | `ReadSignal::map`, `Dynamic`, filter rules, number formats |

## In the input

The callback runs synchronously, in an event phase, inside the call that
delivers the input or focus change that caused it, before that call returns:
a pointer, key, text or composition entry point, `Runtime::event`, a focus
change (`Runtime::focus` and its relatives, `HostIntegration::clear_focus` as a
window deactivation or a close admission calls it), where the component losing focus
may save a draft, or a component's own timer, such as a held step button's
repeat, in the flush that reaches its deadline. Its error propagates from that
call, except where the call has no error path for it: `clear_focus` queues a
`focus_lost` error, such as a failing save callback's, in its window and a later
flush returns it, and a timer's error comes from the flush that ran it. A
control's callback runs after the control's own
write or proposal submission; a [controlled](data-ownership.md#controlled-controls) control
writes nothing and calls it with the user's proposal at the moment the
signal-bound form would write. A `Select` list and a menu row call it once
their surface has started to close, and a picker closes right after its
choose callback answers, so work that must outlive the surface is queued with
`EventContext::defer`, which runs after the surface has closed ([calling the
runtime from callbacks](input-focus.md#calling-the-runtime-from-callbacks)).

`VirtualList`, `Tree` and `Table` deliver `on_row_press` in the input for
each primary press reaching a visible row, including modified presses, both
presses of a double-click and a press that starts a reorder. The callback receives the row key after any
immediate selection write. It replaces a row wrapper for actions such as
recentering a view. Children that consume the press keep it. A deferred
selection can still change on release. Enter uses `on_activate` and
`on_selection_change` still reports only actual changes after settling.

## After settling

The callback runs in an event phase once the update and layout waves of the
flush that follows the change, or of the flush in progress, have settled,
through `Component::deliver_notifications` ([component
notifications](data-ownership.md#component-notifications)), so it sees the settled state.
Callbacks run in the order the changes happened, across components. An input
entry point or a reveal operation settles a flush of its own, so a change it
causes is delivered before it returns while its window is visible; a hidden
native window holds the callbacks until it is shown.

## At the next flush

The callback runs at the start of a later flush, before components update:
work queued with `EventContext::defer`, `EventContext::defer_while_shown` or
`Runtime::defer`,
the start of `EventContext::spawn` and a command invocation queued with
`EventContext::invoke_command` run in the next flush; a mailbox handler or a
`Runtime::spawn` result runs in the first flush after its value arrives; an
interval tick runs in the first flush at or after its due time. While no
window can flush, because every window is hidden or the window system
withholds a redraw, `HostIntegration::service_application` delivers the same
application work instead: deferred tasks, due interval ticks and mailbox
values. The native `App` calls it on every event-loop turn after scheduling
its windows, and `HostIntegration::flush_windows` when every root is hidden,
before it runs the queued commands, so this work never waits for a window to be shown. A flush nested in a
deferred task delivers no further deferred tasks, and one nested in a mailbox
handler no further mailbox values ([calling the runtime from
callbacks](input-focus.md#calling-the-runtime-from-callbacks)).

## At parameter delivery

The callback runs when the runtime delivers a parameter edit's event, after
the parameter has published the edit's new state: inside the call that
previewed or ended the edit when a delivery may run there, otherwise at the
next safe point, which is the next operation on that parameter or the next
flush. A remote host's submission callback runs at the same point for a
proposal.

## Evaluation

The function runs whenever the runtime needs the value it computes: while it
settles derived bindings, updates or measures a component, prepares a
control's text, or answers a query, a command availability check or an
inspection. Unless its rustdoc says how often, it may run at any of those
moments, so it must be pure: deterministic for its inputs, bounded, free of
I/O and side effects, and it writes nothing; during update, layout, paint or
inspection the runtime rejects a write. Binding derivations (`ReadSignal::map`,
and `ReadSignal::combine` over two to twelve bindings), description factories (`Dynamic`, `Show` and `Each`, a
collection's row builders and `Table::cell_editor`), filter and ranking rules,
number formats, command enabled predicates and inspection providers are
evaluation callbacks, and so are a numeric editor's normalizer and its number
format's parser, which the editor runs whenever it evaluates its draft. A text
editor's normalizer is pure as well, but runs in the input, at the save it
checks.

## Callbacks outside the classes

A few callbacks keep a moment of their own, which their rustdoc states:
`App`'s initializer, `on_close`, `on_error` and `on_window_error` run from the
native host's event loop outside a flush, and the three policies receive the
application state the initializer returned after the runtime; a command action runs at its
invocation, which is in the input for a routed chord, at the next flush for a
queued invocation and inside `Runtime::invoke_command` for a direct call; a
held-input registration's cancellation runs wherever its input is cancelled;
`Popover::on_dismiss` runs in the input that closes the surface or where the
runtime closes it (a hidden or removed owner, lost window focus, no space);
and a file browser's request callback runs during the controller's calls and
the browser's update. Host-integration callbacks, such as
`HostIntegration::set_wake_delivery`'s, which runs on the notifying thread, keep
their own threading contracts, and the `Component` hooks are placed by their
own documentation.

## Properties beside the class

Each callback's rustdoc states these properties besides its class:

- **Access:** callbacks with an `EventContext` or `&mut Runtime` may write
  bindings, and [calling the runtime from
  callbacks](input-focus.md#calling-the-runtime-from-callbacks) lists those that receive
  the runtime; parameter sinks and a remote host's submission callback may
  not write, and evaluation callbacks write nothing.
- **Coalescing:** `Tabs::on_select` reports each settled change, a
  collection's `on_selection_change` merges the writes between two of its
  updates, [geometry notifications](composition.md#geometry-notifications) report the last
  value once per flush for each component (each divider of a `RegionLayout`),
  and `on_modified` reports each change in order.
- **Cancellation:** what discards a callback or its pending payload before it
  runs, such as a redescription without the callback, the component's
  removal, or the component a `defer_while_shown` task is bound to.
- **Failure and replay:** what a failing callback leaves behind. As a rule
  the change it reports stays and is not reported again ([user-write
  callbacks](composition.md#user-write-callbacks), [component
  notifications](data-ownership.md#component-notifications)); the exceptions, such as a
  parameter sink's failed delivery kept for an explicit retry or an editor's
  pending end of a refusal, are documented on the callback.
