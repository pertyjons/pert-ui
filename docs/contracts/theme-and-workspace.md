# Theme palettes and workspace persistence

Part of the [state, composition and interaction contracts](../contracts.md).

## Theme palettes

A `Palette` is an owned value with a base and an optional override per
`ColorRole`. The base is a built-in mode's defaults or, from
`Palette::from_seeds`, those defaults recolored once at construction from seed
colors, or, from `Palette::from_base`, values solved once around given colors. A role resolves to its override, otherwise its base value, and a role
that follows another (`ColorRole::follows`) takes its source's current color;
following copies and never computes. An override is kept exactly, and
`Palette::with_default_color` removes it: a follower resumes following its
source's current color, which may itself be overridden, and any other role
returns to its base value, the generated value on a palette from seeds or a
base and the built-in value otherwise.

Three fills mark a chosen item, by how long the mark lasts. `Primary` with
`OnPrimary` marks the row a menu or a choice popup would act on, which moves
with the pointer and the arrow keys. `Selection` marks selected rows in lists, trees,
tables and file browsers, whose content keeps its own colors. While such a
collection has keyboard focus its selected rows take `SelectionFocused`
instead. The two fills have nearly the same luminance, so the fill alone does
not show focus: the active row also gets one `OnSelection` band when it is
selected and the focus ring when it is not. Once a column is
active, a table outlines its active cell in the same two ways instead of its
row, whether or not it has focus. `SelectionFocused` with
`OnSelection` also marks the highlighted row of a quick pick, where match
highlights stay readable. `TabSelected`
with `OnTab` marks the chosen segment and an expanded tool window's stripe
button. A tab strip fills nothing: its selected title is joined to the
content beneath it by a `Divider` outline that the baseline leaves open, with
a `Primary` accent along its upper edge, and its titles are `OnTab` text. `SurfaceHover` is the pointer over an item none of
them marks.

Seeding keeps every generated role's built-in WCAG relative luminance and
alpha, so the built-in luminance contrasts hold; it does not measure hue, and
a seed near a status hue makes the accent resemble that status.

`Palette::from_base` starts from an application's own background, text and
accent instead. It measures levels, WCAG luminance plus 0.05, from `Surface`:
fills keep their built-in quotient to it, the framed button fills share what
the text leaves, the hover moves in where selected text needs the room, and each ink moves out until it reads on every fill it is
drawn on. The only failure is too little contrast between text and background;
`Palette::MINIMUM_BASE_CONTRAST` leaves room for every step. Background and text
are kept exactly; the accent moves only when it would not stand out from
`Surface`.

Equality compares the base, including the seeds or base colors, and the overrides, not resolved
colors. `ThemeManager` stores one palette per mode and repaints only the
readers of roles whose resolved color changed; a changed resolved
`Background` also marks every window's scene for presentation, since the
scene carries it, even without a component that reads the role.

### One theme value

A `Theme` holds what an author sets: a palette and paint recipes per mode and
metrics per density. What a person chooses stays outside it: the selected mode
and density, fonts, icons, zoom and motion. `ThemeManager` stores one `Theme`,
and every narrower setter changes a part of it, so all of them share the same
comparison and invalidation. Replacing it publishes each observed binding at
most once and invalidates only readers of values that differ in the active mode
and density. `palette_binding` and `metrics_binding` report the active part;
`theme_binding` reports every stored change. A `Theme` is not a persisted
document.

### Theme paints

Each mode stores its group and role recipes separately from its palette.
Enabled Button, Select and MultiSelect frames share `ControlSurface`. Disabled
frames have separate roles and use solid Surface by default. The inline Select
toolbar highlight keeps its own palette treatment. Decorated floating headers
share `HeaderSurface` across the base and hovered drag area. Both resolve
against the entire header, with the hover paint composited over the base inside
the drag area. An explicit window title paint owns both states.

Groups and opted-in containers use `PanelBackground`, and shared transient panel
frames use `PopupBackground`. Both inherit `PanelSurface` and fall back to
the Surface palette color. A container stays transparent by default. A fixed
background, a palette role or binding, and a surface role replace each other.

A role override takes precedence over a group recipe. Resetting it reveals the
current group recipe, or the role's solid palette color if the group is unset.
Base stops follow the role's state-specific palette color. Tone stops adjust
Oklab lightness and preserve alpha. Literal stops keep their authored color.
A mode switch or palette edit refreshes readers of changed treatments at paint
granularity. Applications reinstall recipes on startup.

## Workspace persistence

`Workspace` captures deterministic arrangement separately from application
project data. It uses a separately versioned, closed document. Stable addressable
paths identify participating views; structural wrappers do not change those
paths. Capture includes user arrangement and component-provided view state, not
hover, pointer capture, transient gestures or application content. Restore
validates schema, identities and numeric ranges. Unsupported formats fail;
missing or changed views are reported and may be skipped. Revision 2 of the
document changed how an `Each`'s default container addresses its items (it
adds no segment), so a revision-1 document is rejected with
`WorkspaceError::UnsupportedVersion`, never reinterpreted, and the host falls
back to its default workspace as for any unsupported document. Layout clamps saved
sizes to current usable bounds without rewriting the preference merely because
the current window is smaller. The host chooses storage and I/O policy.

A tool window's header uses `Element::workspace_collision_slot` for
revision-2 compatibility. Capture, restore and delayed restore group
mounted components by their logical paths. For an ambiguous pair with
only one marked branch, the marked component gains its nearest fallback
wrapper key at the wrapper's position if the resulting path is free. In a
tool window this inserts `actions` after the panel key. Unique paths stay
unchanged even below identically keyed parents. Unresolved collisions
follow the usual duplicate-path rules. Inspection and lookup retain their
logical paths. New containers should use fixed slots. Legacy containers
must mount competing branches together, and hosts changing which paths
overlap must migrate affected entries before restore.

A `Dialog`'s content is addressed under its documented `dialog` segment, which
is therefore part of the path of content that has workspace state. It is the
one segment `Dialog` itself adds to such paths; the rest of its structure is
structural and adds none. Components inside the content, such as a
`FileDialog`'s picker and browser, add their own documented segments.

Capture is complete or fails: a participant that cannot build its state, for
example because a key it must record is not storable workspace text, fails
the whole capture (and an explicit restore) with an error naming its path,
rather than being left out of a document that reports success.

Capture and restore see the actual mounted children, hidden and detached
ones included, without flushing updates or emitting callbacks. Accordion
records only open sections whose children still exist, and Tabs the surviving
docked selection its next update would show, omitting the selection when no
docked child remains; that empty selection can be restored. A rejected entry
leaves its preferences unchanged, and a table's entry restored while the
runtime is closed or forbids writes is rejected as `RestoreRejection::Runtime`.
Custom components take part through the [workspace hooks](component-and-host-authors.md#workspace-hooks).

### Restore and active gestures

Restoring changed zoom or density that affects visible layout cancels captured
gestures, focused held-key actions and registered edits when geometry next
settles. Density affects layout when a visible reader uses a changed metric.
An active drag ends with a terminal cancelled outcome. Unchanged settings
preserve gestures.
