# Inspection and diagnostics

Part of the [state, composition and interaction contracts](../contracts.md).

Inspection captures owned snapshots on the UI thread. A remote tool receives
snapshots through an adapter or an application-owned transport and never
retains live UI handles. Typed semantics report roles, names, values and supported actions.
A component without a name of its own is named by its element's label
(`Element::with_label`) or by a wrapping `Field`; for a composite that reports
no semantics itself, such as a `Select`, either reaches the internal part that
represents it. This also applies when the composite itself is structural.
A name that the library supplies, such as "Color picker" or a swatch's hex
value, is a default (`Semantics::default_name`): it is used when neither the
component's own `name`, the element's label nor a `Field` names the component.
A naming parent (`Semantics::names_children`) also describes
its children: a child's own description, such as an editor's unsaved-draft
note, is kept over ordinary text such as help, but an invalid parent's error
and a parent's warning (`Semantics::warning`) replace it, so a `Field`'s error
or warning reaches its control ([inspection in custom
components](component-and-host-authors.md#inspection-in-custom-components)). Snapshots carry
`InspectionSnapshot::SCHEMA_VERSION`, which advances whenever a field is added,
removed or reinterpreted; the serialized form is closed, and deserializing an
`InspectionSnapshot` or a `QueryResult` checks `schema_version` itself and
rejects every other revision ("inspection schema version N is not
supported"), so a snapshot of another revision does not decode as this one.
The version is a snapshot's first field, so an order-keeping serializer writes
it first; a tool that reads several revisions compares it before decoding.
For `ToolWindowLayout`, read the `panels` inspection property by exact tool
key for placement, mode, expansion, overlay, maximization, detachment and any
committed extent. Comma- and colon-separated summaries are display text only. Tool
keys may contain those delimiters.

`Element::expose_part` declares scoped UI-local part metadata independently of
keys, semantic names and workspace addressing. `Runtime::find_exposed_part`
and `Driver::exposed_parts` traverse internal structural/part/slot wrappers,
stop at ordinary application children and exposed parts, and skip drag previews.
An exposed part is a nested scope; duplicate names can be listed but singular
lookup refuses them. Names match exactly, without trimming or splitting `/`;
blank declarations are refused before adoption. Same-key redescription replaces
or removes the declaration without remounting or invalidating layout solely for
that metadata. Queries do not flush, reveal, focus, select a window or schedule
work. Returned `WidgetId`s remain the event targets, including when presented in
another window, which must be selected before input. `ComponentInspection::exposed_part`
is descriptive metadata since inspection schema 17, not a transport-level selector:
the owned DTO does not reproduce the scope walk. Its serialized field is required
and nullable, and a present blank name is invalid. Workspace schema 2 and its
address markers are unchanged.

`WindowInspection::title` (added in inspection schema 28) is the title last asked
for: the one a detached window opened with, or that of the latest request to
retitle. It is null for a main window that only its host has named, and does not
tell whether the window system shows it.

`ComponentInspection::help_owner` (added in inspection schema 27) reports the
incarnation whose delayed tooltip help explains a component, resolved at
`Detail::Semantics` and above from `Semantics::provides_help` (which `Tooltip`
sets for its wrapped anchor and embedded help controls such as `InlineToggle`,
`InlineChoice` and tool-window stripes set for themselves). Automatic ellipsis
help on `Label`, `DragTooltip`, `Field::help` (already in
`Semantics::description`) and `Tooltip` popups do not populate `help_owner`, and
a `Tooltip` wrapping a non-structural layout container does not mark children
inside that container. `Runtime::query` walks the same structural/composite
ancestor chain so query results agree with full snapshots.

Two kinds of components have the role `SemanticRole::Tooltip`. A `Tooltip` widget
has it for itself, around its anchor: it reports `expanded`, stays
visible while closed, and has the text as its name only while that shows. A `Label`
inside it draws the text, and `Runtime::content_search` finds the text there. The text that a
truncated `Label`, `InlineToggle`, `InlineChoice`, a tool-window stripe,
`PartTooltip` or `DragTooltip` shows has the role with the text as its name,
reports no `expanded`, and is visible only while it shows.

`Runtime::press_target` reports what a pointer press at a window-logical point
would reach first (`PressTarget`) without flushing or changing hover, focus,
capture, surfaces or the selected window, using the last committed layout and
the same surface-press classification as `Runtime::pointer_input`.

Unknown geometry remains absent until measured. `ComponentInspection::visible`
says only that presentation is enabled: a component with no visible area, such
as one scrolled out of view, has an empty clip, and neither says whether the
pointer reaches it. Profiling one isolated press or release shows it: each
component whose `pointer_input` was called has `ProfileOperation::PointerButton`
work. The rustdoc of that variant says when the answer is complete.

A record's geometry is the last successful layout's. Layout stages every
arrangement and commits bounds, clip and the view scale they were computed at
only when the whole pass succeeds; `ComponentInspection::view_scale` is that
committed scale, the one `border_box`, the clip and the item bounds are in,
and before a component's first layout the scale it will be laid out at. While
a component's committed geometry is from another window than the one it is
now presented in, after a detach or a redock until that window's layout
commits it, the record has no `border_box`, clip or item bounds, and
`view_scale` is again the scale it will be laid out at. A row a component
draws itself, a `SemanticItem`, has window `bounds` when the component gives
it a rectangle in its own local coordinates (`SemanticItem::local_bounds`),
from the geometry its painting and hit testing use: the runtime moves it by
the committed origin, scales it by the committed scale and cuts it to the
committed clip, so it follows view scaling, ancestor clipping, promoted
surfaces and detached windows exactly as the border box does. Item bounds are
absent before the first layout, while the component is not presented, when
nothing of the row is visible, and after a failed layout that arranged the
component: that arrangement already replaced the component's retained
geometry, so the runtime arranges every component a failed pass arranged
again at the next layout, which pairs the two again. A change not yet laid
out shows in neither, as for the border box; state a component changes
outside layout, such as a scroll offset, shows at once. A `VirtualList` that
reports its rows as items gives each item the visible part of the slot the
last successful arrangement placed its row in, kept by row key: a scroll
moves those rectangles at the layout it requests, a replaced source, a row
entering or leaving the requested rows and unfinished row construction drop
them, and only rows the runtime adopted as children are recorded, so a
rejected child request leaves surviving rows their rectangles and requested
rows none until the list's repeated request succeeds. A value a component
assigns to `bounds` directly is replaced, and inspection never arranges or
schedules anything for it. Development validation checks
geometry only for a native window whose latest layout ran with a viewport that
has area: before a host supplies the first viewport, and while a window's
viewport is empty, layout assigns empty boxes that are reported by inspection
but not validated. Event history is bounded,
disabled by default, and distinguishes success, failure and cancellation;
inspection itself schedules no polling. Secret input stays out of both: a
component that conceals its input (`Component::conceals_input`, as a concealed
`TextField` does) reports protected semantics without a value, and history
records none of the keys typed into it.

## Rendered capture

Capture targets an actual rendered frame of a window or widget and keeps scale,
crop and frame/state correlation. GPU readback and encoding stay outside
time-critical callbacks; image bytes stay outside event history. A whole-display screenshot
would be a separate operating-system service. Development validation and
optional profiling expose measured work without changing the ordinary
presentation schedule. Development validation classifies every `ValidationCode`
as `ValidationSeverity::Error` or `ValidationSeverity::Advisory`
(`ValidationCode::severity`, `ValidationIssue::severity`,
`ValidationReport::errors`/`advisories`/`has_errors`): `ValidationReport::issues`
carries both severities, advisory-only markers paint in amber rather than red
and log with an `ADVISORY` level. Inspection replies retain an owned `RuntimeError` when
admission's flush fails, even if the value was captured successfully. A pending
capture keeps that admission cause until its host completes the request; later
successful flushes do not erase it. Runtime/drawing capture failures remain typed,
including application error identity and downcasting. With `serde`, portable
capture outcomes retain their representation; Rust-cause variants explicitly
reject encoding/decoding. Protocol adapters define their own diagnostic DTO.
[Custom hosts](component-and-host-authors.md#custom-hosts) render and supply the frames.
