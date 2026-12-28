# Widget instructions (`pert-ui-widgets`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/widgets/` (optional controls in `crates/extras/` have
their own [`AGENTS.md`](../extras/AGENTS.md) referencing these rules).

Read the relevant contract under [docs/contracts.md](../../docs/contracts.md)
before changing a component family:
- Construction, redescription, permissions, adornments and user-write callbacks:
  [composition](../../docs/contracts/composition.md)
- Controlled controls, parameters and component notifications:
  [data ownership](../../docs/contracts/data-ownership.md)
- Callback timing classes:
  [callback timing](../../docs/contracts/callback-timing.md)
- Draft editing, forms and table cell edits:
  [text and draft editing](../../docs/contracts/text-drafts.md)

## Source layout

- Families have a directory each: `layout/`, `controls/`, `text/`,
  `collections/`, `overlays/`, `windows/`, `navigation/` and `files/`. The
  crate root re-exports every public name; module paths are private.
- What several families use belongs in `shared/`, which depends on no family.
  Modules have no dependency cycles: when two would need each other, move the
  common part to `shared/` or to a module of its own, as `option_list` serves
  both menus and `Select`.

## Shared building blocks

A control states what is particular to it and takes the rest from `shared/`.
Look there before writing a condition another control already has:

- `access`: what a person can do with a control (`Mode`), from its permissions
  and binding. `bound`: a value edited through a binding, with its access and
  press.
- `press`: a pointer or key press, how it ends and how its events are answered.
  `ended`: a gesture that ends where its pointer cannot be released.
  `thumb_drag`: the scroll bars' thumbs. `drag_scroll`: scrolling while a drag
  rests near an edge.
- `adopt`: taking over the fields and sources of a new description.
  `support::invalidation` turns what changed into the invalidation to return;
  `support::child_index` finds a child by its key.
- `caption`, `name`, `value_source`: text, names and values that are fixed or
  bound.
- `axis`, `shares`, `divider`: layout along one direction, space distributed by
  weight, and the lines that resize it.
- `hover`: where the pointer rests, what counts as its own motion, and repainting
  when what it rests on changes.
- `keys`: what a key means to a value, a list, a host's edit. `SetKey`: where
  the arrows, Home and End lead among a few items, some of them unavailable.
- `owner`: a controller that one mounted component presents at a time.
  `surface`: the anchor, panel, placement and delayed help of what opens over
  other content.
- `handler_slot`: an application callback that may be replaced while it runs.
- `labeled`: children presented by their labels. `change_queue`,
  `geometry_report`: changes reported once layout has settled.
- `chrome`: frames, shapes, a line of text in its area, and the color roles of
  a mode.

## Component API conventions

- Required state owners lead constructor arguments. Choice controls select
  option ownership at construction: `new` takes a fixed list, `bound` follows
  a dynamic list and `for_parameter` follows its specification. Do not add a
  second source through a builder.
- Ordinary property builders replace earlier values. Capability restrictions
  use `Permission` and compose with `Permission::and`; a same-key description
  replaces the description's permission rather than accumulating old
  restrictions. Availability stays separate from parameter edit authority, and
  parameter editability independent of application enablement. Keep the
  explicit family exceptions (retained collection controllers, editor drafts,
  geometry observation) and document any new one and its cancellation on
  revocation. Do not change authority, callback timing or cancellation merely
  for spelling symmetry.
- Explicit control adornments use replaceable icon slots, independent of bound
  caption content; accumulating spans are reserved for explicit `RichText`
  composition.
- Validate fixed descriptions before adoption where validity is locally
  knowable. A value a description carries from application data (such as a
  controlled control's value) is refused at adoption with the last valid
  presentation kept. Reactive data, including dynamic choice lists, is
  validated when observed during update, preserving the last valid presentation
  on failure.
- Never publish signals from reconciliation, except for the documented
  lifecycle cleanup, or discard a refused write; use the public event-phase
  notification contract when required. Composite controls document when
  descendants observe redescription. Component-owned selection/expansion
  changes report their origin after layout settles through the public
  notification contract.
- User-write callbacks report successful local writes, proposal submission or a
  controlled control's proposal, never remote acceptance. Failures do not undo
  accepted state or replay notifications.
- An addition that offers a new way to do something already possible names, in
  its change rationale, the way it makes advanced or retires, or says why none
  can be.
- Widgets express drawing through `Painter`, never GPU commands. Avoid
  privileged paths that prevent consumers from building equivalent custom
  widgets through the public facade.

## Verification

- Run `scripts/gate.sh consistency` after widget drawing, `ControlBox`,
  `Painter::focus_ring`, `ColorRole::OnButton` or `Shadow` changes (verified
  across scene, runtime and widgets).

## Layout review for new components

- Compare a peer in a row and grid at every density, including fractional
  display scale. Use shared control geometry and document local dimensions.
- Identify who owns each edge, gap and inset. Exercise a tight allocation,
  long content, a live metric change and restoration of the default theme.
- Compare rest, focus, selection and disabled states. Check ink, clipping,
  hit areas and keyboard focus together. Keep paint-only changes stable.
- Test geometry with distinct metric values and follow the
  [reference review](../../docs/verification.md#default-layout-reference)
  when changing shared defaults.
