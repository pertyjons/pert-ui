# Text and draft editing

Part of the [state, composition and interaction contracts](../contracts.md).

Literal U+0009 remains canonical text: shaping and Unicode analysis receive its
original bytes, preserving advance, wrap/bidi fields, grapheme/word boundaries
and valid offsets. Tab-only atoms produce no ink; a registered font's atom that
combines tab with printable text keeps its inseparable coverage. There are no
aligned tab stops, and keyboard Tab navigation is unchanged. Other unsupported
characters keep fallback/missing-glyph ink.

TextLayout's canvas keeps the logical box and retained positive-area raster
bounds. A zero-width or zero-height raster is skipped after ordinary cache
lookup/admission and before placement/bounds; its cache entry remains reusable.
Removing old tab ink or empty-raster pen points can shrink width and translate
public caret/selection coordinates through the changed origin. Hit/word testing
uses that same mapping; logical analysis is unchanged. This dimensions-only
rule does not scan alpha pixels: positive-area space ink from a custom font
remains, and a transparent positive-area phase raster can still form a blank
phase mask without changing default layout size/origin. Space/tab equivalence
requires zero-area space plus matching shaping, line breaking and other glyphs.
Changed mask extents/partition can change fractional-edge resampling even where
positive glyph placements are preserved.

Raw hanging-whitespace geometry can fall outside size(). Wrapping TextArea pins
its displayed caret x to [0,max(box.width-caret.width,0)] for paint, reveal and
IME anchoring, where box.width=max(layout.width,wrap width). Canonical offsets,
selection fill, preedit underline and hit/word testing stay unpinned and clip
normally. Several hanging offsets can share a drawn x; a hit there need not
recover the hanging offset. Position and wheel use the same stored nonnegative
interval: max(box.width-inner.width,0) for wrapping and
max(layout.width+caret.width-inner.width,0) for single-line/numeric/draft editors.
Outward physical-pixel rounding can cause a bounded shift below one physical
pixel; repeated spaces do not grow it. An unbreakable wider word still scrolls.
Tiny viewports retain end-wins reveal with unavoidable clipping. Arrangement
still reveals even unfocused, and a wheel before the next paint can cancel an
edit's pending reveal. Prepared-layout/input-state freshness is unchanged.

`TextField` and `TextArea` edit UI-local text with selection, clipboard and IME
composition. `DraftEditor` embeds a text session within an existing component;
numeric and inline controls can show formatted values while keeping the same
mounted identity during an edit. Typing an unclaimed numeric starter character
(ASCII digits, `+`, `-`, plus `.` and `,` for decimals, and the locale's
decimal separator or Unicode minus `−` for `NumberFormat::localized_*`) while
a resting editable `InlineInteger`, `InlineDecimal` or `InlineSlider` holds
focus opens text mode immediately with the typed text replacing the resting
value as an undoable edit; bound command shortcuts keep priority at rest. Preedit is separate from committed text.
Escape cancels a draft; confirmation parses and validates it before committing.
External binding changes, focus loss, revocation, hiding and close admission
follow the [draft policy](#draft-policy).

An editor's `on_rejection` reports each refused save with an `InputRejection`,
whatever refused it: the application's normalizer, a `TextField` or
`TextArea` length limit, or an integer or decimal editor's own parse, range or
step check. The library's own refusals take their messages from the installed
`UiStrings`. `None` follows once when a reported refusal ends.

A field refuses a value the application writes that it cannot hold, keeps its
previous text and accepts no edits until the binding holds acceptable text
again. `on_binding_refusal` reports such a refusal and its end in an event
phase after the flush settles, as `on_modified` reports a draft's state; it is
never a user-write callback, and refused typing and normalizer rejections do
not call it.

`TextArea` also validates an external write at its allocated wrap width
and raster scale. A `TextEditError::PreparationLimit` refusal keeps the
last accepted value on screen if it fits. The area is empty if even that
value no longer fits. A later layout retries the binding. This policy
does not discard a local draft on resize or apply to single-line fields.

In a wrapped `Document`, a caret in hanging spaces to the left of a
right-to-left line draws at the paragraph's left edge before scrolling.
This keeps the revealed caret aligned with its IME anchor, including beside
line numbers. Text offsets and hit testing retain the original geometry.

A typed or committed character can join its neighbours into one grapheme
cluster, where no caret fits. The caret then draws at the cluster's start, but
the editors keep the byte after the insertion, and typing, preedit and deletion
continue there until the caret moves or the text changes from outside. Undo and
redo restore it.

## Draft policy

These rules bind the built-in editors: `TextField`, `TextArea`,
`SearchField`, `InlineText`, `IntegerInput`, `DecimalInput`,
`InlineInteger`, `InlineDecimal`, `InlineSlider`, and the `Table` as a
session host. A custom component that owns a `DraftEditor` keeps its own
policy: `DraftEditor` keeps its session when hidden, and an owner may, for
example, discard on focus loss a draft it refuses on Enter.
`DraftEditorController::set_read_only` lets such an owner follow its own
editing permission without ending the session.

A **draft** is text or a value the user changed in an editor that the editor
has not written, saved or proposed; it may arise without focus, through a
text command. A **local** editor is bound to a signal or shows a controlled
value; a **parameter** editor is bound to a `Parameter` (see [parameters and
gestures](data-ownership.md#parameters-and-gestures)). A **built-in in-place** editor shows
its value at rest and a draft only while an editing session is open:
`InlineText` and the text mode of `InlineInteger`, `InlineDecimal` and
`InlineSlider`.

A **save attempt** is the editor checking a draft and then writing, saving,
proposing or committing it, or refusing it. These inputs initiate one, and
nothing else does:

- **Enter**, a fresh press outside IME composition, in `TextField`, the
  number fields, `InlineText` and an inline row's text mode. In `TextArea`
  Enter inserts a line break and initiates nothing; a `TextArea` saves only
  on focus loss.
- **Tab and Shift+Tab** in a field with an [editor session](component-and-host-authors.md#editor-sessions).
- **Focus loss**, including window deactivation and close admission.
- **A step** of a local field without a session (a step button, held or not)
  and an inline row's resting step or drag release, each a save of the
  stepped value.

With a session, Enter and Tab while a composition or a selection drag is
active are kept without a save attempt and without a report, and Escape ends
only the composition or drag. Without a session, Enter during a composition
commits the composition, not the draft.

1. **Saving.** A save attempt saves a changed local draft its rules accept;
   focus loss cancels a parameter draft instead, which commits only on an
   explicit commit. Nothing else saves, commits or proposes: no revocation,
   re-enabling, hiding, removal, description or text command.
2. **Refusal.** A save attempt the editor's checks or the normalizer refuse
   writes nothing and keeps the draft for correction, with the error
   outline, whichever input initiated it; `on_rejection` reports it where
   the editor has one, and a session receives `Refused`. A built-in in-place
   editor keeps its session open after a refused focus-loss attempt. A
   parameter's protocol refusal is not this rule: it replaces the draft with
   the authoritative value (below).
3. **Application writes win.** A changed bound value, a changed controlled
   value or a parameter base or metadata change discards a draft unsaved; a
   session's next completion reports `Unchanged`. Writing the value the
   editor already shows changes nothing. The draft stays; an application
   that must end it, such as a form's Revert after writing the applied
   values, sends `TextCommand::DiscardDraft`, to every field of a form with
   `FormFields::discard_drafts`.
4. **Revoked editability** keeps focus, selection and copying, cancels a
   composition and editing gestures (a selection drag, a held step, a pressed
   stepper), keeps the draft unsaved and refuses every save attempt, with
   `Refused` to a session. An open built-in in-place session becomes
   read-only and editable again when editing is allowed, keeping its draft,
   selection and undo history; ending a held step keeps a typed or stepped
   draft.
5. **Revoked enablement** releases focus, if held, as cancelled input, not as
   focus loss, and cancels a composition and gestures. A local editor that
   shows its draft at rest (`TextField`, `TextArea`, `IntegerInput`,
   `DecimalInput`) keeps the draft unsaved, whether or not it held focus;
   re-enabling makes it editable and replays nothing; a session receives
   nothing and its edit stays open. The exceptions: a parameter draft is
   cancelled (authority); a built-in in-place session ends unsaved, as Escape
   ends it, since at rest the editor shows the value and has no disabled
   editing state; `SearchField` discards a pending query, since its owner
   shows results for the committed query.
6. **A revoked editor reports nothing to a session**, also when a focus loss
   reaches a field a description disabled before the next flush applied it.
7. **Hiding and removal** discard a draft unsaved and cancel a parameter
   draft, focused or not; a session receives nothing, since its host hid or
   removed the editor or is hidden or removed with it. Cancellation of input
   for any other reason (a pointer gesture's loss, an input failure, a
   geometry change) never discards a local draft.
8. **A pending search query exists only while the field holds focus.** An
   edit a `SearchField` receives without focus, such as a text command, is
   written at once, as without a debounce, when editing is allowed; focus
   loss writes a pending query when editing is allowed and otherwise
   discards it. So no `SearchField` holds an unwritten query without focus.
9. **Close admission adds no rule.** It is a focus loss for each affected
   window's focused editor (rule 1); drafts kept elsewhere (rules 2, 4 and 5)
   are untouched, which rule 10 makes visible to a close policy.
10. **Every built-in editor that can keep a draft without focus reports it.**
    `on_modified` on `TextField`, `TextArea`, `InlineText`, `IntegerInput`,
    `DecimalInput`, `InlineInteger` and `InlineDecimal` reports `true` when a
    draft starts to differ from the value the editor shows at rest and
    `false` when it stops, after settling. `SearchField` (rule 8) and
    `InlineSlider` (rule 1) cannot keep one. Every completion an editor
    reports to a session, Escape included, requests its modified report
    first, so a host that closes the edit and removes the editor in its
    delivery does so after the editor's report: the terminal `false` of a
    save, an unchanged confirmation or Escape always reaches the application.
    A draft that removal ends reports nothing, as for every removed
    component's notifications; an edit the `Table` ends itself is reported by
    the table (rule 11).
11. **The `Table` reports every edit's end.** Besides the editor's own
    completions, it ends edits itself: Escape on its body while the editor
    does not hold focus, another edit beginning, the edited row leaving the
    rows by deletion or a filter, a failed cell editor callback and the table
    hiding. Each end, of either kind, reaches `Table::on_edit_end` once,
    after settling, through a notification request of its own, so ends keep
    their place in the global request order. An end recorded while no
    callback is installed is not reported later, and removing the callback
    discards ends not yet delivered. Removing the table itself reports
    nothing: it is the application's own act.

`TextCommand::DiscardDraft` is how an application drops a kept draft without
touching application data: the editor discards it as Escape does, also
while disabled or read-only, reports `on_rejection(None)` within the
command where a refusal was reported and `on_modified(false)` after
settling, and a session's edit stays open (its next completion reports
`Unchanged`). It is aimed at the control that owns the draft; a
`DraftEditor` answers it `Unavailable`. `FormFields::discard_drafts` queues
it for every field a form shows, in registration order. A draft that a
changed write ended before the command arrived is reported by that write's
route: the command finds no draft and answers `Unavailable`, and a reported
refusal ends at the editor's next save or Escape.
Describing a field with another binding also discards a draft, at the cost
of a second signal holding the same value; describing it under another key
remounts it, losing focus, undo and retained layout.

For the built-in editors:

| Event | Local draft | Parameter draft | In-place session | Session report |
|---|---|---|---|---|
| Save attempt by Enter, Tab or a step | saved if accepted, else kept | the parameter outcomes below; `InlineSlider` its own | saved or proposed, else kept open | `Saved`, `Unchanged` or `Refused` |
| Save attempt by focus loss | saved if accepted, else kept | cancelled | as a local or parameter draft | `FocusLeft` with the outcome |
| Enter in `TextArea`; Enter or Tab while busy | no save attempt | no save attempt | no save attempt | nothing |
| Application write of a changed value | discarded | discarded | ended | `Unchanged` at the next completion |
| Editability revoked | kept, save attempts refused | kept, save attempts refused | read-only, save attempts refused | `Refused` at a confirmation |
| Enablement revoked | kept unsaved, focused or not | cancelled | ended unsaved | nothing; the edit stays open |
| Hiding, removal | discarded | cancelled | ended | nothing |
| Close admission | as focus loss when focused, else untouched | as focus loss | as focus loss when focused, else untouched | as focus loss |

A parameter number field can install `on_range_request` to let the host
consider a finite typed value outside the current bounds on Enter.
The callback replaces a separate host text editor for that request.
When installed, typed decimals are compared and reported at the bound
parameter's precision using the shortest decimal for the nearest finite
`f32`. Parameter bindings ignore editor sessions.
It runs before validation of the save, never during draft evaluation,
steps, dragging or cancellation. The current revision must still be editable
and idle. A host declines by leaving the specification unchanged. To accept,
it replaces the specification once, preserving the base and including the
previous bounds and the requested value. This synchronous response is the
one metadata change that can carry the draft forward. The editor checks the
new lattice and uses the new revision for normal edit admission. Metadata
and submission are separate operations. A callback error propagates and
a later refusal cannot undo the host's change. Gestures always use the
current specification. `InlineSlider` already owns an edit in text mode,
so replacing the specification would terminate that edit.

A parameter number field's save attempt has five outcomes:

| Outcome | Draft afterwards | Callbacks and host |
|---|---|---|
| Validation refusal: does not parse, out of range, off the step lattice | kept with the outline | `on_rejection`; no `on_save`; no edit reaches the host, or a gesture ends as `Cancelled` |
| Refused admission: the edit cannot begin (busy, stale, read-only, unavailable, delivery fault) | replaced by the parameter's value; an inline row leaves text mode | `on_rejection(None)` clears a shown refusal; no `on_save`; no host outcome |
| Terminal refusal of an admitted edit (conflict, rejection) | replaced by the parameter's value | no `on_save`; the host's outcome event reports the refusal |
| Unchanged: the draft equals the base | replaced by the equal value | no `on_save`; no host outcome, or a gesture's `Cancelled` |
| Accepted: committed, or submitted to a remote authority | replaced by the committed or submitted value | `on_save` with the value; the host's outcome event |

`InlineSlider` begins its parameter edit when text mode opens (a refused
admission opens no text mode), keeps unparsable text with the outline and the
edit open, commits on Enter even when the value is unchanged, ends text mode
on a terminal refusal, and cancels on Escape, focus loss, revocation, hiding
and removal; it has no `on_rejection` or `on_save`, and the host's outcome
events are its report.

| Session completion | `Table` |
|---|---|
| `Saved`, `Unchanged`, `Cancelled` | closes the edit; after Enter, Tab or Escape focus goes to the body or the next cell; after a departure focus stays where it went |
| `Refused` | keeps the edit open; after Enter focus stays in the editor; after a departure the editor stays unfocused until its cell is activated again |
| Ended by the table (body Escape, replacement, row left, failed callback, hiding) | the editor is removed without a report of its own; `on_edit_end` reports the reason |

## Frozen table columns

`Table::frozen_columns(n)` requests up to the first `n` display positions,
default zero. Like row height it belongs to the mounted description. Repeated
builder calls replace the count. Changing the setting on a mounted table
requires a new key. The workspace stores the existing column order and width
preferences, so the restored order determines which keys occupy those slots.
Movable runs and resize permissions still govern both regions.

Compute widths for the entire table before freezing. Keep at least one
column outside the prefix, and release trailing frozen positions until at
least `TableColumn::MIN_WIDTH` logical pixels remain for scrolling. Below
that width all columns scroll. Widening the table restores the requested
prefix as space permits. Inspection reports the effective count in
`frozen_columns`. The horizontal offset still ranges from zero to the total
overflow. Only the scrolling pane carries the horizontal scrollbar.

Each cell retains its full layout bounds. The pane clips drawing, focus
outlines, header items and hits. A frozen target keeps the offset unchanged.
For a scrolling descendant the row uses the immediate column key from
`Component::reveal_through` to distinguish a cell behind the prefix from
one inside it. The table's vertical list still owns row reveal and mounting.

## Table cell ranges

`Table::cell_ranges(true)` opts a mount into one inclusive rectangle. The
default is off. A same-key description keeps the original setting. This
replaces application-side drag tracking and interpreting Shift for cell
selection. Interactive descendants keep first refusal. The virtual list
owns capture so the starting row can leave the viewport. The table owns
column geometry, including the split shared with header dragging.

A primary press or plain navigation to a cell starts a rectangle. Shift-click,
Shift navigation and a drag extend it in displayed order, including read-only
cells. The active cell follows the end. In multiple selection, extension
keeps the existing selected row keys. In single selection the active row
is the selected row. Control-click and Control navigation leave the rectangle
unchanged. Existing row callbacks and commands continue to use
`ListSelection`. A cell rectangle never expands into a set of row keys.
Escape clears the rectangle after children, editors and header gestures
have had first refusal. Shift inside an editor continues
to belong to the editor.

`TableController::cell_range` is a UI-local signal of two keyed corners with
display indices. An application move of the active cell leaves this snapshot
alone and changes the starting point for the next extension. Release, focus
loss, hiding and unmount end the drag and keep the last rectangle. Publishing
a new list source clears it and ends capture, including after a filter,
column move or mounting an editor. A workspace does not store the rectangle.

## Table cell edits

A `Table` with a cell editor edits one cell at a time and hosts the editor
through an [editor session](component-and-host-authors.md#editor-sessions), so a parameter-bound editor,
which ignores sessions, is not a cell editor. The table owns the open cell
edit rather than the cell: the edited row stays mounted for the whole edit,
and the table acts on the result after the save callbacks. Tab and configured
Enter movement start at the edited key in the resulting displayed order.
An edit that ended after focus left the editor never moves focus. An edit
closes when its row leaves the rows,
when another edit begins (discarding a refused draft), and when the table is
hidden or unmounted. Disabling the editor, a text or a number field alike,
leaves its draft unsaved and the edit open until the table ends it, which it
does on Escape on its body. `Table::on_edit_end` reports each edit's end with
a `CellEditEnd`, whether the editor completed it or the table ended it, as
the [draft policy](#draft-policy) states (rule 11 and the completion table);
removing the table reports nothing.

`Table::enter_advance` follows the latest description even during an open
edit. The default `Stay` returns to the edited cell. For an Enter completion
of `Saved` or `Unchanged`, `NextRow` and `PreviousRow` search the same column
in the indicated direction. `NextCell` and `PreviousCell` use the Tab and
Shift+Tab traversal respectively. Both skip ineligible cells, open the
destination with its value selected and stop at either end without wrapping.
If there is no destination the body takes focus on the edited cell. Removal
of the edited row prevents advance. Escape, refusal, choice completion and
focus departure keep their existing rules.

## Search field

`SearchField` is the editor an owner presenting results embeds, such as a
palette or chooser. Its query is committed text, never preedit. Escape
clears a non-empty query and is otherwise left to the owner. On both input
paths a fresh Escape reaches the focused editors before an open popup, menu
or dialog closes on it: `command_key_input` through its text phase, and
`key_input` by running that phase for Escape while a surface is open. A
search field with a query inside a popup therefore clears on the first
Escape and the popup closes on the second. Shown tooltip help comes before
both: on both paths an unmodified Escape first dismisses it. Navigation keys
and Enter are reported to the owner without moving focus. An optional
debounce is one runtime deadline that each edit restarts, never a polling
loop.

## Document completion

`Document::completion_provider` opts into suggestions. The last provider
wins. The synchronous callback runs in the input after committed typing and
its change callback, on Backspace with suggestions visible, or on Ctrl+Space
(also Command+Space on macOS if delivered). It receives the current snapshot,
a collapsed caret and a `CompletionTrigger`. A configured last character
takes precedence over word input. Backspace checks the newly exposed character
before the caret and never reopens a dismissed list. Preedit and its commit
suppress requests.

The application can replace a token around the caret or use
`word_completions` to adapt a word lookup. This adapter offers case-sensitive
suffixes at a word end. An explicit request or trigger character also allows
an empty prefix. It skips invalid labels, exact matches and invalid edits.

Every `DocumentCompletion` belongs to the revision used to construct it.
The replacement uses absolute UTF-8 byte endpoints in that revision.
The caret uses an insertion-relative byte offset checked against grapheme
boundaries in the resulting text, including the joins. Invalid proposals
return `CompletionError` before they reach the list. Only accepting a
suggestion builds the replacement document.

The editor keeps the first eight distinct current-revision labels in provider
order by default. `Document::completion_limit` sets the retained count and
`Document::completion_visible_rows` optionally caps the whole rows that fit
above or below the caret. Each setting accepts 1 through 255 independently.
Up and Down wrap across all retained items. The visible range follows the
selection and only its labels are laid out.

The editor arranges suggestions inside its viewport and keeps keyboard and
IME focus. Only a visible list takes unmodified Up, Down, Enter and Escape.
Enter or a primary press accepts through the same revision, permission,
change callback and undo path as typing. Undo restores the original caret
and redo restores the proposed caret. Escape dismisses without editing.
Preedit, a source or selection replacement, permission loss, redescription,
scrolling and focus loss discard the list. If no row fits, the list is
dismissed and resizing alone cannot reopen it. Inspection reports the selected
index while visible and omits suggestion text.

## Document decorations

`Document::fixed_decorations` accepts a batch directly and
`Document::decorations` follows a signal. Both replace the same property.
A fixed batch needs no subscription and follows the same visibility rules.

The optional editor and its custom layout draw the host's latest batch only
on the exact snapshot used to validate it. Equal text from a new document
has a different revision. Undo can restore the old identity. No decoration
history is kept. Composition hides marks until it ends. An application
publishing asynchronous results checks revision before replacing its batch.

Foreground and underline ranges use half-open UTF-8 bytes at grapheme
boundaries. Each layer accepts adjacent, disjoint ranges. Resolve competing
diagnostics in the host. A range crossing paragraphs decorates their text,
skipping LF and empty lines. Visual rectangles determine tint even where
glyphs overhang. Selected ink takes priority and underlines retain their
theme role. A zero-based paragraph can have one gutter mark and one line
background. The gutter mark occupies the leading gap beside the number when
available. The background covers every wrapped row, including empty lines,
from the left edge through the text area up to the scrollbar lane. The
caret line, gutter marks, selection and text paint over it. Neither validation
nor painting changes selection or layout.
