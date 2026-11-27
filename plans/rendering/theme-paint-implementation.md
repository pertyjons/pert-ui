# Theme paints for component fills

Design dated 2026-11-26, implemented 2026-11-27. The [gradient design](gradient-spec.md)
covers the renderer. The [palette contract](../../docs/contracts.md#theme-palettes)
governs color lookup and mode switching. The [theme paint contract](../../docs/contracts.md#theme-paints)
records the implemented semantics. The milestone ends when an application can theme Button and choice anchors together, style a
decorated FloatingWindow, and a custom component can reproduce their fill.

## Authoring and resolution

Give each independently themeable component part and state a typed PaintRole.
Its library definition selects its default ColorRole and an optional PaintGroup.
Authors normally set a recipe once per group and mode. The first consumers
share ControlSurface across Button, Select and MultiSelect frames and use
HeaderSurface for floating titles. PanelSurface now serves group and container panels and shared transient frames.
AccentSurface remains reserved for future consumers such as progress fills and active slider tracks. Membership is explicit, so a
shared ColorRole or drawing helper alone never enrolls another surface.
For example, notification actions, number-field step buttons and toggles keep
their palette fills in this milestone. The custom-widget example reproduces a
built-in treatment by choosing its role, including its base color.

Expose non-exhaustive PaintRole and PaintGroup through the facade. For each
ThemeMode, ThemeManager stores sparse tables beside its Copy Palette. Provide
group_paint_override/set_group_paint/reset_group_paint for group recipes and
paint_override/set_paint/reset_paint for individual roles. Each getter returns
the owned optional explicit entry at that level. Both setters take a ThemePaint.
Mutations follow set_palette's thread, phase and shutdown checks and report
whether storage changed. Replacing a palette preserves both tables. Applications
reinstall overrides on startup. Workspace preferences persist the mode only.

For a drawn part, choose its explicit role description, then its group's
description, then a solid of its default ColorRole. An explicit solid can
therefore suppress a group gradient. Resetting a role reveals the current group
recipe. Resetting a group reveals palette defaults for roles that inherited it.
Keep explicit default-equivalent entries across subsequent group and palette edits.
An existing per-instance treatment takes precedence within its documented scope.

ThemePaint is a solid source or a linear or concentric elliptical gradient.
Alongside literal Color and named ColorRole sources, allow Base and
BaseTone(amount). Base resolves the current part/state's default ColorRole
through the active palette, including follower overrides. BaseTone accepts
finite signed Oklab lightness deltas in [-1, 1]. Convert the straight base
color to Oklab, add the delta to L and clamp L to [0, 1]. Keep a and b,
convert back to linear sRGB and clip RGB to gamut. Preserve base alpha.
Zero returns Base exactly. Equal positive and negative steps have the same
lightness magnitude before clipping. This lets authors reuse a recipe across
modes. Literal stops and named palette stops independent of Base can produce
identical source colors across states. Use Base or BaseTone
where the component's own state color should remain visible. Compute stop colors before
ordinary ramp preparation and interpolation. Sources cannot reference another
paint role or group. Reuse GradientSpace,
GradientExtend, defaults, stop count, offset validation and hard-stop
ordering from Gradient. Share private validation and prepared-stop storage
with Gradient. Never encode a role as an RGBA sentinel.

Define ThemeCoord::new(fraction, offset) with finite inputs, and
ThemePoint::new(x, y) with independent ThemeCoord axes. Provide
ThemePoint::fraction(x, y) for the common zero-offset case. An axis
resolves as low edge + fraction × extent + offset in logical pixels.
The final 40 pixels start at (1, −40) on the horizontal axis. The
first 40 run from (0, 0) to (0, 40). Positive x always points right.
A radius uses a fraction of its axis extent plus a logical offset,
both nonnegative and at least one positive, so it is positive for all
positive boxes. Perform placement in f64. Reject identical linear
endpoint descriptions and invalid radii, stops or inner fraction at
construction. At a particular size, distinct endpoint expressions may
coincide. On a positive box, collapse or unrepresentable local geometry
resolves to a solid of the last stop, including its alpha. This is a
documented total presentation mapping over validated inputs. When a resize
reverses a linear axis through collapse, a solid frame can appear between
the two ramp directions.

For a positioned theme gradient also carry the last-stop fallback policy
through composition, resource interning (include policy in equality and
the content key), detached scenes and captures. Add shared public
Gradient::prepare_paint(mapping) returning a prepared solid or mapping.
Expose the policy with Gradient::range_policy() (Strict or LastStop).
Backend authors use prepare_paint for recorded paints. Keep prepare as the
advanced strict coefficient query for callers that require a mapping or a
numeric error. Include the policy in positioned identity only. ramp_key
continues to describe the stops and interpolation space.
The backend entry point wraps existing prepare and converts only GradientError::OutOfRange on
a theme-generated gradient to that solid. Gradients constructed by Gradient::linear or Gradient::radial retain
strict behavior, including when passed to title_paint. CPU and wgpu
must consume the shared decision at the actual frame size, including
fill and border separately. On wgpu encode a constant color for such a
gradient record and bypass gradient dithering. Do not swallow backend
capacity or device errors. Exercise one retained scene at two mappings,
one valid and one out of range, on both backends.

Painter::resolve_paint(role, rect) returns Option<Paint>. Resolution is infallible for validated inputs.
An empty rectangle yields None and emits no command. For positive bounds,
return a positioned paint in component-local coordinates, resolved against
the original rect before clipping, transforms or device scaling. Drawing a
partial track can use a smaller destination than the resolution rectangle.
This operation supplements Painter::color for shape fills and borders.
Keep literal Paint available for per-instance drawing.

Caller sketch for a raised control surface with a flat pressed Button.
The runnable custom-component example is on `Painter::resolve_paint`.

```rust
let raised = ThemePaint::linear(
    ThemePoint::fraction(0.0, 0.0)?, ThemePoint::fraction(0.0, 1.0)?,
    [(0.0, ThemeSource::base_tone(0.08)?), (1.0, ThemeSource::base_tone(-0.12)?)],
)?;
ui.theme().set_group_paint(ThemeMode::Dark, PaintGroup::ControlSurface, raised)?;
ui.theme().set_paint(ThemeMode::Dark, PaintRole::ButtonFramePressed,
                     ThemePaint::solid(ThemeSource::BASE))?;
```

## Consumer contract

| PaintRole | Group | Default ColorRole | Reference rectangle and selection |
|---|---|---|---|
| ButtonFrame | ControlSurface | Button | Entire enabled framed button at rest |
| ButtonFrameHover | ControlSurface | ButtonHover | Same rectangle, hovered and unpressed |
| ButtonFramePressed | ControlSurface | ButtonPressed | Same rectangle, pressed by pointer or keyboard |
| ButtonFrameDisabled | None | Surface | Entire disabled button when it draws a frame |
| SelectFrame, MultiSelectFrame | ControlSurface | Button | Each focusable framed choice anchor's own frame at rest |
| SelectFrameHover, MultiSelectFrameHover | ControlSurface | ButtonHover | Same frame when hovered |
| SelectFrameDisabled, MultiSelectFrameDisabled | None | Surface | Each non-focusable anchor's frame, including when no option is available |
| FloatingTitle | HeaderSurface | SurfaceContainer | Entire rounded-top header, including the space above the title slot |
| FloatingTitleHover | HeaderSurface | SurfaceHover | Resolve against the entire header on hover, draw only into the rectangular title drag area |

Key membership and defaults by typed role with exhaustive compile-time validation.
Keep outlines, focus rings, foregrounds, hit targets and frame visibility governed
by each existing state machine. A frameless resting button has no fill. The inline Select uses a separate toolbar presentation.
Its hover highlight stays outside the frame roles. Resolve
each caller's chosen role before drawing the shared frame silhouette. Disabled
roles stay solid by default and accept explicit role overrides. A Button-only
override never changes either choice anchor. set_color still edits a palette
token wherever read. set_group_paint supplies the ordinary shared treatment,
and set_paint is the advanced part/state exception. Additional components
document their role, group eligibility, base color and bounds as they opt in.
An opaque default hover overlay covers the themed title base inside its drag
area. A translucent overlay composites over the base, so even identical
source stops can change the visible result inside the drag area. Evaluate
range fallback independently for each recorded draw, as for fill and border.
If one layer falls back, a visible edge at the drag area is permitted.
Demonstrate overriding that overlay independently in the gallery.
In windows.rs keep title_paint as the per-instance override for the whole title. Its presence suppresses both
theme reads and the hover overlay. Same-key removal restores both roles on
the next paint. Undecorated windows skip both title reads.

## Runtime ownership and repaint

In runtime/theme.rs keep immutable, cheaply clonable paint descriptions.
Store at most one shared prepared stop list per mode and role, replacing it
when effective stops or interpolation change. Placement belongs to the draw.
Give Painter an Rc snapshot of the active resolved table. Each entry contains
its description, effective colors and prepared stops. Build the table outside
paint on the UI thread. Resolve follower ColorRoles via Palette::color.
Ordinary color reads and paint-role reads use separate capacity-checked masks.

On set/reset, palette replacement, color edit or mode switch, compare previous
and next active entries. A changed description (including literal versus
role identity) or changed effective source color marks its PaintRole dirty.
Derive dependencies from the winning description, including each role’s own
base for Base and BaseTone. Group edits compare effective entries for their
members. A masked group edit causes no repaint of that role.
Painter::resolve_paint subscribes only to that PaintRole, including empty
bounds. Painter::color subscribes to ColorRole as today. In runtime/compose.rs
commit both masks from both paint callbacks together after successful recording.
Preserve the existing window-clear dependency on Background.
Invalidate only readers of changed roles, at paint granularity. Coalesce
repeat changes, drop obsolete reads after successful repaint and remove
subscriptions at unmount. An inactive-mode edit schedules no frame. Hidden
readers refresh when shown. Do not hold a theme-state borrow across a user
paint callback or trigger a signal write from it.

## Last-painted inspection

Migrate BoxModelInspection.background and BorderInspection.color to optional
background paint and required border paint plus its existing width. Foreground
continues to report uniform RGBA. Use InspectionSnapshot schema 20, replacing schema 19. Use a tagged owned solid/linear/radial DTO,
with straight linear RGBA, original ordered resolved stops, space, extend
and local endpoints or center, radii and inner fraction. Include the
range policy on both gradient variants. Document coordinates
as component-local logical pixels so retained paints remain meaningful after
ancestor movement. Keep border_box in window coordinates. For tools needing
window placement, apply view_scale and the committed border_box origin.
Inspection describes the recorded local paint. Frame-specific fallback is
observable in the capture at that frame mapping. A missing value
continues to mean unobserved or unpainted. Keep the whole window frame's
box background distinct from its title subregion. Verify title base and
overlay via display-list order and frame pixels. They are not singular
whole-node background values.

Migrate controls.rs Painted and every box-model producer, facade export,
serde reader/writer and snapshot consumer in the same slice. Cover
color_swatch.rs, containers.rs, toolbar.rs, views.rs, select.rs and
validation/development.rs (runtime comparison and validation). Migrate the
gallery inspector in pages/tools.rs and the assertions in tests/layout.rs.
Replace Copy-based reads of owned paint records with borrowing or cloning.
Include facade inspection assertions in toolbar, colors, bound_background
and composition tests. Update QueryResult schema checks together with InspectionSnapshot.
Preserve the previous successful record across failed painting and replace it after successful painting, including clearing stale fields.
Use checked deserialization for finite coordinates, legal colors, radii,
stops and variants. Reject unknown fields and older or future versions.
Snapshots own their data without live role handles or display-list IDs.

## Delivery and evidence

1. Add validated descriptions, typed defaults and manager storage in the
   runtime. Test constructor errors, equality, literal/role mixtures, hard
   stops, reset, palette replacement and independent light/dark overrides.
2. Implement positioned resolution and subscription tracking. Test two
   differently sized readers, nonzero origins, clipping, RTL, empty bounds,
   mixed-unit collapse, failures, mode swaps, follower overrides, hidden
   and unmounted readers. Assert repaint counts and stable layout/text work.
   Render one retained scene at a valid and a near-collapse mapping. Check
   fill and border independently against an ordinary solid last-stop draw. Use
   the same shape, coverage and backdrop on the same backend and require
   byte-for-byte equality with gradient dithering bypassed.
   Include a short diagonal Pad ramp with a narrow positive stop interval.
   Choose two frame sizes and assert that strict preparation accepts the
   smaller one and rejects the larger on phase uncertainty (gap / 1024)
   without endpoint collapse. Compare the themed capture to the last stop
   on the larger frame. This fallback also applies to literal recipes and
   therefore requires no palette base in the recorded scene. Verify direct linear,
   radial and per-instance strict title gradients still report range errors,
   and GradientRecords capacity errors still propagate. At a valid mapping,
   colocated strict and themed gradients with identical geometry and stops
   must get distinct IDs and share one stop upload. With only a theme
   gradient, a valid-to-fallback mapping change updates its paint record
   without uploading stops.
3. Land the inspection schema migration first with solid-only producers. Round-trip
   solid, gradient and absent values, reject malformed schemas, and test
   retained inspection after movement. Then adopt the roles in Button, Select, MultiSelect and
   FloatingWindow. Exercise disabled, pressed, hover,
   frameless, focus, title override removal and both choice controls.
4. Add a runnable facade-only custom-widget doctest and a gallery example
   switching modes, sharing one control recipe and overriding one title.
   Test distinct hover/pressed bases, preserved alpha, tone clipping, equal
   opposite lightness steps on in-gamut gray, fixed literal stops across states
   and rejection of invalid amounts. Capture shared controls and a role-only flat
   exception. Edit the group while masked, reset the exception, then reset the
   group. Verify resolved pixels and repaint counts at each step.
   In headless CPU captures verify a title transition 40 logical pixels
   wide across resizing, dragging, clipping and fractional scale. Check
   the button's relative ramp. Sample a nonuniform title ramp on hover inside
   and outside the drag area with room reserved for title actions. Assert that
   both layers use the same header coordinates and only the drag area changes
   when its state-specific base changes. Compare translucent hover pixels to a
   source-over reference with both layers in their recorded order.
   Require identical solid display-list commands and captures for built-in
   defaults. Run the same scenes through native CPU/wgpu parity on available platforms.
5. Update the contracts, manual, rustdoc, changelog and API listings with
   implementation. Direct external renderer authors from prepare rustdoc and
   the changelog to prepare_paint for policy-aware replay. Apply the public API/workspace and affected example gates
   in [AGENTS.md](../../AGENTS.md). Record measured solid-path timing and
   uploads on the [integration workloads](gradient-probe/integration.md),
   exercise shared ramps during resizing, record native platform gaps and
   obtain independent review before merge.

The color picker's alpha strip, additional themed components, gradient text
or masks, a contrast-analysis API and conic rendering are separate changes.

## Implementation review

Claude Code reviewed the runtime, inspection and renderer changes on 2026-11-27.
The review led to explicit inactive-outline selection and per-mode retention of
prepared stops across placement and extension changes. A second read-only
review confirmed both repairs. Tests check stop allocation identity, checked
inspection decoding and the two renderer fallback cases. For the local platform
and the limits of the timing comparison, see the
[integration measurements](gradient-probe/integration.md#shared-theme-recipes).
