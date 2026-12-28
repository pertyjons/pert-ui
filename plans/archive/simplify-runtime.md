# Simplify the runtime

Status: Done

Goal: go through all of `crates/runtime`, and replace special cases with one
rule, a shared helper or a better type wherever that makes the code simpler, and
split long source files by what they do. Behavior stays; the changelog names
every exception.

Rules for each step:

- A shared helper needs at least two real users. A condition that states a real
  difference stays where it is.
- Prefer a type that cannot express the wrong state over a check for it.
- The public API stays, unless a step names the change.
- After each step: targeted tests, then a review by Codex and agy, which read
  `AGENTS.md` first. Fix what they find, commit, and go on. The full gates run
  once, after the last step.

## Steps

| Step | Files | State |
|---|---|---|
| 1. State and live data | `signal`, `serde_float`, `strings`, `permission`, `transition`, `error`, `live_data/`, `parameter_binding/`, `runtime/shared` | done |
| 2. Look and layout | `theme/`, `layout/`, `painting/`, `runtime/theme`, `runtime/settings`, `runtime/fonts` | done |
| 3. Text | `text/`, `text` | done |
| 4. Input | `input/`, `runtime/input`, `pointer`, `drag`, `held`, `focus`, `commands` | done |
| 5. The mounted tree | `runtime/tree`, `component`, `context`, `node`, `flush`, `notify`, `tasks`, `reveal`, `compose`, `application`, `content_search` | done |
| 6. Windows, surfaces and the workspace | `runtime/surfaces`, `overlay`, `native_windows`, `presentation`, `workspace/`, `runtime/workspace` | done |
| 7. Hosts and tests | `host/`, `testing` | done |
| 8. Tooling | `tooling/`, `runtime/inspect`, `capture`, `diagnostics` | done |

## What each step found

**1. State and live data.**

- Six registries each kept weak references and removed the dead ones in their own
  way: `WeakList` does it once.
- Eighteen guards put the runtime in a phase, and six more marked a delivery that
  must not run inside itself. `Shared::hold` sets a value until a guard drops;
  `enter`, `begin` and `answer_boundary` name its uses.
- A signal had several paths that stored a value, compared it and woke its
  readers: `Inner::store` is the only one. A receipt kept its status twice, in a
  cell and in a signal; `ReceiptStatus` is the signal.
- `Observed` carried two variants of read and publish, and a check that every
  caller had already made.
- A series source counted the reasons to run in three places: `State::eligible`.
- A parameter's operations repeated the same sequence of check, transition,
  record, publish and delivery: `change`, `apply`, `admitted` and `track`. An
  external authority is given at construction, so "local or remote" is one field
  that never changes.
- The three delivery callbacks were taken out and put back with a serial number to
  notice a change meanwhile. A `Sink` is shared and called in place.
- A type-erased parameter matched on the four families seven times: `Family` does
  it once.
- The float encoding had a module per shape of field, and four copies of the check
  that rounding keeps a value within its range: the `Exact` trait and `narrow`.
- A library string was named in four lists: `string_roles!` and `messages!` take
  the name, documentation, default and arguments in one place.
- Split: `signal`, `parameter_binding` and `live_data/series`.
- Accepted differences: a parameter that is released while its sink fails shows the
  failure in both of its views, a sink that panicked stays registered, a serialized
  float is no newtype to formats that mark them, and `ReceiptStatus::binding` and
  `same` need no `Clone + PartialEq`. A receipt status equal to the current one is not
  recorded, so `get` and the binding always agree.

**2. Look and layout.**

- Each table of roles named a role several times: in the enum, in a list, and in the
  tables of defaults and masks. `roles!` takes the name, documentation and value in
  one place.
- Four registries knew which components read fonts, metrics, colors and motion, each
  with its own way to add, remove and notify. A mounted component is now in one
  list, and its `Reads` say what each callback read. `invalidate_readers` judges all
  of them before it invalidates any.
- The theme had one path for each of its setters: `ThemeManager::change` compares the
  look before and after, whatever changed.
- Dark and light were two fields and a match in four places: `PerMode`.
- A presentation setting was a value, a signal and the same three methods written out:
  `Setting`.
- Six preparations of text built the same request: `request` in each context.
- Three drawing scopes restored the clip and the layer in their own way: `within`.
- A change of scale and a change of extent invalidated in separate loops.
- A structural element carried a flag that only it could use: `Addressing::Structural`
  holds it.
- Split: `painting/painter` into the painter, its errors, scopes, fills, images and
  text.
- Accepted differences: a color toned from a base role may differ in its last
  bits, and a control frame that is not disabled no longer depends on the border
  width.

**3. Text.**

- What decides how a run looks (font, size, weight, style and lines) was copied field
  by field through resolving, caching, fitting and shaping: `Typeface`.
- Plain text, fitted text and paragraphs each had a key and a check of the request of
  their own: `TextService::plain_key`, `PlainKey` and `TextRequest::checked_scale`.
- A font at a size, with its variation and skew, was passed as five arguments and
  hashed in four ways: `FontInstance` and its `InstanceKey`.
- Two entry points shaped text and repaired missing glyphs. `TextService::shape` does
  both for a layout and a paragraph, and `Repairs` holds what it tried.
- Four places joined masks pixel by pixel, and rounded their bounds: `Canvas`,
  `MaskPart` and `bounds`. A mask's place is in whole pixels until it is drawn.
- `TextLayout` and `ParagraphLayout` snapped text to pixels and drew its lines in their
  own way: `Painter::snap_text` and `DecorationLine::paint`.
- The registry treated each role and each kind of family apart. Headings follow Body in
  one place, `add_family` adds every family, and `HeldBuffers` counts bytes for all
  three limits.
- The two checks of a family's faces were the same code twice: `faces`.
- A fallback family that was already the source's was handled in a branch that could not
  run.
- Split: resolving, repair, highlighting, bounds, faces and a paragraph's ink have
  files of their own.
- Accepted differences: an invalid scale, width or gap is reported before other errors,
  a mask or a line may move in the last bits of its position, and a paragraph on an
  exact half pixel rounds as other text does. Text with lines under or through it also
  uses the plain cache.

**4. Input.**

- More than twenty places walked from a component to its root by hand, on screen or by
  ownership: `runtime/ancestry` has both paths as iterators, and `descendant` and
  `owns` ask them.
- The focused component, the command target and the requested focus were each kept as a
  serial number, a weak reference or both: `NodeSlot` and `FocusRequest`.
- Losing focus was written out three times, each with a slightly different order:
  `leave_focus`. What can take focus was judged four times: `takes_focus`.
- A cancellation and a loss of focus forgot the held keys and buttons in two copies:
  `forget_physical_input`.
- Three of the loops that offer a key outwards were the same but for the callback:
  `bubble`. The text phase of a key existed once for each of the two key routers:
  `text_phase`. The routers themselves stay apart, because they differ in order.
- A press, a release and a drag kept the held buttons in two copies: `note_buttons`.
  The three rules for who owns a transition shared most of their conditions.
- Held keys were one set and two maps, which every change had to keep in step: one map
  of what was so at the press.
- Each setter of a command checked the phase, the identity and the lookup:
  `command_mut`. The two queries selected and restored the window: `inspect_commands`.
- A drag told a participant that it left in four copies, and the source that it ended in
  two: `leave_drag` and `end_drag_source`.
- Split: `commands` into chords, registry, routing and queue, and `traversal` out of
  `pointer`.
- Accepted differences: focus that a view had asked for does not keep the opener of a
  surface from getting focus back once the view is gone, the native key router also
  notes whom a key reached, and what a host sees after it caught a panic from a
  callback may differ.

**5. The mounted tree.**

- A component's place was kept in eight cells that a layout pass compared and wrote one
  by one: `Geometry` is one value, set once per pass.
- What a description says beside its component (label, growth, span and more) was copied
  field by field from the element, to the entry and to what a failed update restores:
  `Metadata`, `Label` and `LabelText`.
- Deadlines and timers were two maps with the same operations, and each had a loop that
  took out what was due: `Schedule`.
- Hiding and unmounting took a component out of focus, hover, help and scheduled work in
  two copies: `withdraw`. Losing focus did so in four: `drop_focus`.
- Mounting checked the same description twice, so every mount could fail halfway.
  `admit` checks it once, and the only thing left to undo is a callback that panics:
  `or_unmount`.
- A path of keys to a refused description was threaded through six functions:
  `Refusal` carries it.
- The three searches for a component walked the tree in their own way: `walk_below`.
- The drawing, composition and navigation orders were one function with two flags:
  `Purpose`.
- Eight places selected a window, did their work and selected the first one again:
  `in_window`. Five told an application callback's error apart from an input's:
  `call_application`.
- Three queues of requests kept the rest after a failure: `apply_requests`. A frontier
  of notifications did it by index.
- A step of a content search was one loop of two hundred lines: each stage has a
  function, and `Step` holds the budget.
- Six receipts wrote their own `Debug` and equality: `show_status` and `ReceiptStatus`
  have them.
- Split: `tree` into lookup, mounting, reconciliation, moving, visibility, drawing order,
  view scale and arrangement, and `context` into update and event.
- Accepted differences: children described for a component that manages its own are refused
  before anything is mounted, and in the order of the description among other refusals.
  A component that is hidden is not asked which children it shows. An ambiguous lookup
  visits the whole subtree, as documented. A panic while mounting drops the new
  descriptions of kept components before it unmounts the new ones.

**6. Windows, surfaces and the workspace.**

- The eight sides of help were matched by name in four functions. `HelpSide` is a step
  across and a step down, and the opposite is their negation. The three tables of sides
  that a window kept are `HelpSides`.
- What a modal surface blocks was told by its kind in five places:
  `SurfaceKind::modal_scope`, and `open_modals` for the ones that block now. Whether a
  modal blocks a point had two answers; the one that `press_target` gives is left.
- Synchronizing surfaces was one function of three hundred lines with three copies of the
  same refusal: stages, and `modal_conflict`.
- Focus after a surface ended and focus into a new one searched for a target in their
  own way: `focus_target_in`.
- A press that dismissed everything and one that dismissed a submenu ran the same
  code: `SurfacePress::Dismiss` says who consumes the press. Escape and presses share
  `dismiss_and_settle`.
- A window's data was made twice for one detachment, and the first half thrown away:
  `WindowShared::new` and `WindowData::new`.
- The components of a moved view were listed by six loops: `subtree_of`.
- Restoring a workspace and applying what waited for its view reported entries in two
  copies: `offer_workspace_entry` returns an `EntryOutcome`. The index of mounted
  addresses says what each `Place` holds.
- Workspace values are checked where they are made, so documents and states no longer
  check them again, and reading with serde goes through the same constructors.
- Split: `surfaces` into help, placement, modal reach, routing and synchronization,
  `native_windows` into state, movement, requests and flushing, and the serde
  representation out of `workspace`.
- Accepted difference: in a serde document with several invalid values in one map, another
  of them may be reported.

**7. Hosts and tests.**

- The driver's actions on a component checked its window and the keyboard, and revealed
  it, in two or three copies: `target` and `reveal`.
- A press with its release was sent three ways, and an action's error was joined with
  its cleanup's in two: `tap_in`, `released` and `with_cleanup`.
- A drag selected its window in a copy of `Runtime::in_window`, which now takes the
  action's own error type.
- Painting after a flush asked whether work waits in two places, and its loop had the
  case without a flush apart: `work_is_due`.
- `HostIntegration` only forwards, and is left as it is: its text is the documentation.
- Split: `testing` into errors, lookup, pointer and keys.
- Accepted difference: a drag driven while the test has another window selected no
  longer fails when that window was retired during the step; there is nothing to
  select again.

**8. Tooling.**

- A snapshot and a query described components on two paths, and a query first worked out
  which parents could matter. One `describe` serves both, and asks a wrapping component
  for its report only when a described one needs it (`Wrappers`).
- Naming parents and tooltip help each built sets and trees of the whole interface to
  walk up once; they now walk the mounted components.
- Every selector filtered and collected on its own; the depths of a query differed only
  in how far up an owner may be.
- A capture target was resolved in three branches with the same checks, and each refusal
  answered its request itself. The host's job is stored instead of copied from parts.
- Every client request made its handle, queued and returned in a copy; captures were
  registered apart, and closing was mirrored in a flag for them. A request that has left
  the queue is now cancelled through its own reply.
- The channel's waits had a loop each, twice for the web. A command could not be a read
  by its type, so the reads had an arm for it.
- Validation compared values in eight ways to ignore a repeated NaN: `Same`. Each setter
  compared and marked the validator dirty by hand: `set` and `change`.
- All checks were one function of three hundred lines that measured each rectangle anew,
  on a copy of every component when a window was not measured. A `Subject` holds what a
  check may see of a component, and each rule is a function.
- Rows and components normalized names and actions in copies.
- Split: `service` into queries and replies, `inspect` into selectors and wrappers,
  `validation/development` into nodes, subjects, checks, overlap and log,
  `compose/placement` into the placer and bounds, and four long test files by subject.
- Accepted differences: a query asks fewer parents for their reports; the application
  provider may install its successor while it runs; a component whose geometry was
  already withheld starts no new validation pass.
