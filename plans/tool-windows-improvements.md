# Tool windows: layout, observation, stripe, header and lifecycle improvements

Status: **Implemented (2026-12-14) — Slices 1–7, docs, gallery, `api/` listings and independent Codex/Claude code review fixes complete per approved decisions D1–D5 and D6B.** Workspace gate checks pass except the pre-existing `log_explorer --lines 10000` debug-mode `UpdateLimit` timing issue (tracked in `TODO.md`, alongside deferred low-priority items #10, #14, #15 and Windows/macOS `NATIVE-03`).

Historical line references below are to `main` at `3129aeb` (0.3.176), when this plan was authored. Paths without a prefix are under `crates/pert-ui-widgets/src/tool_windows/`.

Both reviews were static and read-only (no builds, tests or edits). Key
disputed claims were spot-checked against `layout.rs`, `divider.rs`,
`panel.rs`, `native_windows.rs`, `docs/contracts.md` and
`crates/pert-ui/tests/surfaces/tool_windows.rs` before adoption. Per
`AGENTS.md`, rustdoc, doctests, affected design notes, regression tests,
`api/` listings and `CHANGELOG.md` entries land **in the same slice** as each
behavior or public API change (not deferred to a trailing slice).

## Motivation

Two open items in `WISHLIST.md`, an audit of how a multi-workspace application
(Pertylizer Studio) integrates `ToolWindowLayout`, and the Codex/Claude static
audits identify:

1. **Hardcoded 64 px center minimum & opposing-edge starvation**
   (`layout.rs:60`, `layout.rs:987-1037`): docked panels can crush nested
   center editors to zero height, a large first panel can starve the opposing
   edge, and the second divider can eat into the reserved 64 px center floor.
2. **No reactive observation of tool expansion across mount and workspace
   restore** (`layout.rs:1321`, `model.rs:302-304`, `layout.rs:1657-1659`):
   `restore_workspace` before the first flush updates the model silently while
   `ToolWindowController` is unattached, forcing consumers to build a custom
   deferred-notification wrapper.
3. **No inline content slot in horizontal stripes** (`stripe.rs:782-955`):
   applications wanting global bottom tool buttons on the same row as a status
   line must disable the built-in stripe (`EdgeMode::Panels`) and fake stripe
   buttons in a separate `Toolbar`, losing stripe visual consistency, context
   menus, drag reorder and keyboard navigation.
4. **No declarative initial `group_split`** (`layout.rs:39`): two expanded
   groups on the same edge always start 50/50 until dragged or updated via
   controller after mount.
5. **Docked panel header contrast and narrow-width anonymity**
   (`panel.rs:657-731`, `panel.rs:826-835`): docked headers share `Surface`
   with the body, `show_icon` is never recomputed after `actions` drops
   (leaving a panel with wide actions completely anonymous with neither icon
   nor title), and hidden tall actions still inflate header height.
6. **Hidden-owner detached-window return defect**
   (`panel.rs:401-417`, `layout.rs:1626-1640`, `native_windows.rs:714-753`):
   programmatic `collapse`, `set_mode(Docked)` or `restore_workspace` on a
   detached panel whose owning layout is hidden (e.g., inactive tab) mutates
   the model while leaving the native window open, and `WindowRequestFull`
   silently drops a return attempt.
7. **Pre-existing integrity defects uncovered during review** (Section 7):
   uncommitted drag geometry persisted by `capture_workspace`, held dividers
   retargeting replacement panels, string-keyed drag/detach identities without
   incarnation checks, no-op `reorder` mutating persisted order, toggle
   revocation leaving clicks armed, stale geometry on restore notifications,
   armed stripe presses dropped on redescription, and keyboard parity for
   stripe context menus when toggles are denied.

## Scope and non-goals

- Stay strictly within `pert-ui`'s existing architecture
  (`docs/architecture.md`) and component contracts (`docs/contracts.md`):
  domain-independent layout, explicit ownership, zero backend leakage, and full
  compatibility with existing workspace documents (`workspace.rs`).
- Do **not** break existing workspace persistence documents. Existing captured
  workspace documents must still parse and restore cleanly.
- Do **not** alter `ToolWindowLayout::bind_show_names` semantics (bound
  application state stays out of workspace persistence).
- Defer `InlineToggle::controlled`, mode/overlay reactive bindings, and bulk
  `dock_all` controller helpers to separate proposals once demonstrated.

---

## Decisions (D1–D6, approved 2026-12-14)

| ID | Topic | Decided approach |
|---|---|---|
| **D1** | Center minimum source | Per-axis `center_min_width(Length)` / `center_min_height(Length)` **and** respect the larger of explicit minimum and `MeasureContext::limits(center)?.minimum()` (hard minimum only, never natural `measure()`), with drag-stable opposing-edge reservation. |
| **D2** | Expansion observation | Add `ToolWindowController::expanded_binding(&self, owner: &impl StateOwner, key: impl Into<String>) -> Result<ReadSignal<bool>, RuntimeError>` backed by one controller-owned `Signal<BTreeSet<String>>` snapshot + `ReadSignal::map`, keeping `on_change` silent during initial mount. |
| **D3** | Horizontal stripe content API | Two replaceable builders: `ToolWindowLayout::top_stripe_content(Element)` and `bottom_stripe_content(Element)` (vertical edges unrepresentable at compile time), with explicit workspace slots, bounded stripe thickness, overlay focus isolation and foreground drop indicators. |
| **D4** | `group_split` on `EdgeMode::None` | Treat a described `group_split` on an unavailable/`None` edge as inert (so dynamic redescriptions removing the last window on an edge never fail), while keeping `controller.set_group_split` and `workspace.rs` strict. Keep chosen vs. effective split separate. |
| **D5** | Docked panel header surface & degradation | Drop `actions` before shrinking the title below a metric-derived readable width, recompute `show_icon` after dropping `actions`, compute header height from shown controls only, and paint docked headers with a distinct themed surface + `OnSurfaceContainer`. Rewrite `tool_windows.rs:1155-1259`. |
| **D6** | Hidden-owner detached return | **6B:** Relax `native_windows.rs:744` (`admit_return`) so explicit redock also honors `Component::accepts_hidden_redock`, updating `docs/contracts.md:1437`, `layout.rs`, `CHANGELOG.md` and `tool_window_modes.rs:1874`. Fix `WindowRequestFull` loss in `panel.rs:407-411` and observe return receipts from the detached panel's visible context. Defer bulk `dock_all`. |

---

## Detailed design

### Area 1: Configurable center minimum and opposing-edge allocation (Wishlist #1)

#### Findings verified

- `layout.rs:60` hardcodes `CENTER_MINIMUM = 64.0`.
- `layout.rs:989-1037` allocates `Left` then `Right` (and `Top` then `Bottom`)
  sequentially. A wide `Left` panel leaves `Right` with `maximum = 0`, the
  second edge's default `DEFAULT_SHARE` (`0.25`) is computed against the
  already-reduced axis, and the second divider can eat into the 64 px center
  floor.
- `MeasureContext::limits(index)?.minimum()` (`crates/pert-ui-runtime/src/layout.rs:212-241`)
  already propagates hard minimums through the structural `center` container
  (`containers.rs:489-505`), while `Tabs::measure_limits` currently reserves
  only tab-bar height (`tabs.rs:1144-1150`) — so both explicit builders and
  hard-minimum respect have distinct roles.

#### Design

1. **API (per-axis validated `Length` builders):**
   - `ToolWindowLayout::center_min_width(mut self, width: Length) -> Self`
   - `ToolWindowLayout::center_min_height(mut self, height: Length) -> Self`
   - Default when omitted: `64.0` logical pixels on each axis.
   - Effective center minimum on each axis (per **D1**):
     `configured.max(center_hard_min)` where `center_hard_min` comes from
     `MeasureContext::limits(center)?.minimum()`, never from natural
     `measure()`.
2. **Drag-stable opposing-edge allocation (replaces Draft 1's proportional shrink):**
   - Both reviews flagged that proportional shrink fights `EdgeDivider::resize_to`
     (which writes clamped extents back as preference, causing pointer jumps
     and drift).
   - Instead, solve each axis (`Left`/`Right` horizontally, `Top`/`Bottom`
     vertically) from the **same post-stripe axis length `L`**:
     - Compute open dividers `d_total` first; reserve them only from space
       above the center floor.
     - Compute each side's default preference (`L * DEFAULT_SHARE`) against the
       full post-stripe `L` (not after subtracting the first panel).
     - **Priority order when space is tight:**
       1. Preferred panel extents yield (down to `PANEL_MINIMUM`, or down to an
          explicit `0` preference) so the effective center minimum is
          preserved.
       2. When both opposing sides are open, each side's `maximum` reserves the
          other side's `PANEL_MINIMUM` (and during an interactive divider drag,
          holds the opposite side's current arranged extent fixed so the active
          divider tracks the pointer 1:1 without jumping).
       3. If even `PANEL_MINIMUM` panels cannot fit beside the configured
          center minimum, the center yields down to the `64.0` baseline floor
          before panels shrink below `PANEL_MINIMUM`.
       4. Only when total space cannot fit stripes + dividers + `64.0` +
          minimum panels do panels shrink further (sharing remaining space; if a
          panel must clip to `0`, ensure no `EmptyHitArea` validation false
          positive by clipping/hiding cleanly or documenting the extreme
          degenerate floor).
   - **Preference preservation:** Passive viewport shrinking never overwrites
     `window.extent` or `window.described_extent`, so regrowth restores
     preferred extents. Explicitly document that an active divider drag or
     keyboard resize step while constrained writes the new clamped extent as
     the user's preference (`divider.rs:488-491`).
   - **Overlays & floating frames:** Unchanged — overlays arrange over the
     resulting center rect; floating and pending native frames use the full
     layout rect (`layout.rs:1043-1143`).
3. **Reconcile, docs & inspection:**
   - Copy `center_min_width` / `center_min_height` explicitly in
     `ToolWindowLayout::reconcile` (`layout.rs:731-733`) and return
     `Invalidation::Layout` on change.
   - Update contract wording in `layout.rs:120-121` ("never below 64 … while
     the center keeps 64").
   - Expose configured minimums as numeric properties in `inspect()`.

---

### Area 2: Reactive expansion observation across mount and restore (Wishlist #2)

#### Findings verified

- `Model::record` suppresses change queuing while `!self.started`
  (`model.rs:577-580`); `restore_workspace_state` applies directly to `model`
  before `update_layout` attaches the controller (`layout.rs:1321-1330,
  1657-1659`).
- **Blocking bug caught in Draft 1:** Calling `cx.notifier().request()` without
  enqueuing a matching entry in `Model::deliveries` breaks FIFO notification
  ordering (`layout.rs:1146-1163`, `audit_notification_order.rs:121-205`).
- **Second bug caught in Draft 1:** Storing a permanent
  `BTreeMap<String, Signal<bool>>` on `ToolWindowController` leaks signals for
  dynamic keys, and validating output signals via `cx.read` in `update_layout`
  self-subscribes the layout to its own output.

#### Design (per D2)

1. **API & rationale (`AGENTS.md` compliance):**
   - `ToolWindowController::expanded_binding(&self, owner: &impl StateOwner, key: impl Into<String>) -> Result<ReadSignal<bool>, RuntimeError>`
   - **Why alongside `on_change`:** `on_change` is an event stream (silent
     during initial mount/adoption, carrying change origins and geometry);
     `expanded_binding` is reactive UI state for declarative bindings (such as
     `MenuItem::checked_signal`, status readouts, or `Dynamic`-wrapped
     controls) that stays synchronized across mount, `restore_workspace`,
     `replace_root`, user input, reveals and hidden-owner redocks while keeping
     workspace persistence authoritative.
2. **Bounded storage & zero self-subscription:**
   - `ToolWindowController` lazily creates **one** `Signal<BTreeSet<String>>`
     (the set of currently expanded keys) using `owner.signal(...)` the first
     time `expanded_binding` is called.
   - Each `expanded_binding(owner, key)` validates that `owner` belongs to the
     same runtime (returning `RuntimeError::ForeignRuntime` on mismatch) and
     returns `snapshot.read_only().map(move |set| set.contains(&key))` — so
     dropped observers release subscriptions automatically and unchanged keys
     never invalidate readers (`signal.rs:882-899`).
   - Do **not** `cx.read` this snapshot signal in `update_layout`; validate
     runtime ownership without subscribing (or check signal runtime identity on
     attach and on write in `deliver_notifications`).
3. **FIFO-safe delivery & exact lifecycle semantics:**
   - Enqueue a coalesced housekeeping entry (`None` in `Model::deliveries`,
     paired 1:1 with `notifier.request()`) when attaching a controller with an
     observer snapshot whose value differs from the current expanded set, and
     sync the snapshot on every `deliver_notifications` call **before**
     invoking `on_change`, with no active `RefCell` borrow on `Model`,
     propagating write errors while continuing remaining deliveries.
   - **Lifecycle table:**
     - Before first attachment: `false` until the first delivery after attach.
     - Registered after attachment: immediately initialized from the attached
       model's current expanded keys (no extra flush required).
     - Tool window in its own native window (`ToolWindowMode::Window`): reads
       `true` (a detached panel is expanded; document clearly to avoid
       confusing a detached *panel* with a detached *controller*).
     - Unknown or removed key: reads `false` (documented explicitly as
       distinct from `controller.is_expanded(key)`'s `LayoutError::UnknownKey`).
     - Controller detached / replaced in `reconcile` or layout `unmounted`:
       keeps its last published value (no signal write in `reconcile` or
       `unmounted`); publishes the new layout's settled state on reattachment
       (including across `replace_root` + pre-flush `restore_workspace`).
     - Hidden initial layout / hidden native window: deliveries wait until
       shown (`docs/contracts.md:1056`); document explicitly.

---

### Area 3: Inline content in horizontal stripes

#### Findings verified

- Both reviews recommended `top_stripe_content` / `bottom_stripe_content` over
  `stripe_content(ToolEdge, Element)` to eliminate invalid vertical edges at
  compile time.
- **Blocking issue caught by Codex (workspace addressing):** Stripes are
  `.structural()` (`layout.rs:1470-1478`). A structural-only wrapper around
  stripe content would allow persistable children with the same key in top
  stripe, bottom stripe, and center to collide with `DuplicatePath`
  (`R/layout.rs:1048-1059`, `R/runtime/workspace.rs:202-228`).
- **Blocking issue caught by both (overlay focus):** `Stripe::focus_within_changed`
  sets `model.stripe_focus = true` for any descendant focus (`stripe.rs:1351-1362`),
  which would keep every overlay panel pinned open while a user interacts with
  a widget in the status bar!
- **Implementation traps caught in `stripe.rs`:** `Stripe::reconcile` currently
  ignores `next` (`stripe.rs:597-604`), `Stripe::arrange` places every
  non-`help` child over the entire stripe (`stripe.rs:943-953`), and the drag
  insertion line is painted in `paint` *under* children (`stripe.rs:1019-1027`).

#### Design (per D3)

1. **API & validation:**
   - `ToolWindowLayout::top_stripe_content(mut self, content: Element) -> Self`
   - `ToolWindowLayout::bottom_stripe_content(mut self, content: Element) -> Self`
   - Ordinary replaceable property builders (latest call wins; redescription
     without it removes the content).
   - If the edge's mode was unspecified, setting stripe content implies
     `EdgeMode::Stripe` (just as `.window(...)` does at `layout.rs:483-485`).
     If the edge was explicitly set to `EdgeMode::None` or `EdgeMode::Panels`
     (in any builder order), `validate()` / `check_description()` rejects the
     whole description before adoption.
   - Document that stripe content keeps an otherwise empty stripe alive (which
     also makes that edge an available move destination in `options.rs:420-426`).
2. **Workspace slot addressing:**
   - Give each horizontal stripe content position a stable, non-structural
     workspace slot (e.g. `top-stripe-content` / `bottom-stripe-content` on a
     wrapper or `Stripe` child slot, without altering existing `center` or
     panel workspace paths). Test identical persistable child keys across top
     stripe, bottom stripe, and center, plus backward compatibility with
     existing workspace documents.
3. **Layout, bounded thickness & overflow:**
   - **Thickness:** Stripe height stays governed by the stripe's button/control
     metric policy (`metrics.control` / button height); `stripe_content` never
     inflates stripe height (measure `content` constrained to the remaining gap
     width and stripe height).
   - **Button priority:** Button overflow and scrolling (`stripe.rs:825-875`)
     continue to be computed from buttons alone. `stripe_content` receives the
     remaining gap between the `Start` and `End` button groups (with gap
     spacing only beside groups that have buttons).
   - When buttons fill or overflow the stripe, `stripe_content` retains its
     measured box with an empty clip (`Rect::new(x, y, 0.0, 0.0)`), matching
     `Panel`'s hidden-control contract.
   - Replace the catch-all child loop in `stripe.rs:943-953` with explicit
     branches for `help`, `menu`, and `content`, and plumb `content` through
     `Stripe::take_children` and `Stripe::reconcile`.
4. **Drag-and-drop, focus & overlay interaction:**
   - Paint the drag insertion indicator in **`Stripe::paint_foreground`** so
     `stripe_content` cannot obscure it.
   - Preserve the existing group midpoint drop logic across the content region
     (`stripe.rs:283-330`) and verify/document how nested drop targets inside
     `stripe_content` interact with stripe button drags (`R/runtime/drag.rs:527-553`).
   - **Overlay focus rule:** Track stripe button focus (`self.focused` / open
     stripe context menu) separately from `stripe_content` descendant focus so
     focusing a control in `stripe_content` does **not** set `model.stripe_focus`
     and properly dismisses open overlays.
   - **Tab order & semantics:** Update `docs/contracts.md:680-686`: each stripe
     remains one Tab stop for its button group, followed by ordinary Tab stops
     inside `stripe_content`. Stripes remain after center, panels and dividers
     in layout Tab order (explicitly documented, including for a top stripe).
     Keep `stripe_content` separate from the stripe's toolbar button items in
     `inspect()`.

---

### Area 4: Declarative initial `group_split`

#### Findings verified

- Lowest-risk addition; `split_edge` (`layout.rs:39`) is the sole arrangement
  read site.
- **Two key review catches:**
  - Keep **chosen** split (`model.split`) strictly separate from **effective**
    split (`chosen.or(described).unwrap_or(0.5)`). Do **not** alter
    `Model::split_share` to return the effective split (that would break change
    detection, explicit `0.5` persistence, `reset_group_split`, `group_split`
    getter returning `None`, and restore diffs).
  - Per **D4**, treat a described `group_split` on an `EdgeMode::None` edge as
    **inert** rather than rejecting, so dynamic redescriptions that remove the
    last tool window on an edge do not fail.

#### Design

- `ToolWindowLayout::group_split(mut self, edge: ToolEdge, share: NormalizedValue) -> Self`
- Store `described_split: PerEdge<Option<NormalizedValue>>` on `Model`, copied
  explicitly in `reconcile` while preserving `model.split` (user/controller/restored).
- `arrange` passes `model.split_share(edge).or_else(|| *model.described_split.get(edge))`
  into `split_edge`.
- `ToolWindowController::reset_group_split(edge)` clears `model.split`,
  returning the edge to its described default (or `0.5` when undescribed), and
  `controller.group_split(edge)` continues returning `Option<NormalizedValue>`
  for the chosen split only (`None` when using the default).
- `capture_workspace_state` continues writing `splits` only for chosen splits
  (exact `f64` restored values preserved); `restore_workspace_state` clears
  `model.split` for omitted edges, falling back to the described default.
- Update "equal split" wording across `layout.rs:111-112,320-321,1300-1301`,
  `controller.rs:382,404`, `mod.rs:271`, `divider.rs:571` and `workspace.rs:34-35`.

---

### Area 5: Docked panel header contrast and narrow-width degradation

#### Findings verified

- The existing title drop (`panel.rs:699-706`) is intentional and tested by
  `crates/pert-ui/tests/surfaces/tool_windows.rs:1155-1259` (asserting empty
  title whenever any part is missing and monotonic title width as width grows).
- **Two real bugs confirmed in `panel.rs`:**
  1. `show_icon` (`panel.rs:677-678`) is computed before `actions` drops and
     never recomputed — so a narrow panel with wide `actions` hides both icon
     and title, producing an anonymous header.
  2. Header `height` (`panel.rs:724-731`) takes the max height of **all**
     measured controls including hidden/clipped `actions`, so a tall hidden
     action inflates a narrow header.
- Docked headers already draw a divider line (`panel.rs:831-835`), and
  changing their fill requires switching text/icon foreground to
  `OnSurfaceContainer` (not `OnSurface`) for custom-theme safety
  (`crates/pert-ui/tests/presentation/theme.rs:398-405,457,466-470`).

#### Design (per D5)

1. **Revised narrow-width degradation policy (explicit, tested behavior update):**
   - Priority order from highest to lowest:
     1. `hide` button (when present)
     2. `options` button (while it fits)
     3. Readable title allocation (metric-derived minimum, e.g. `2.0 * control`,
        capped by the actual title's natural width so short or empty titles
        never reserve unused space)
     4. `icon` (recomputed after `actions` drops!)
     5. `actions`
   - When `actions` does not fit alongside the readable title allocation, drop
     `actions` first and recompute `show_icon` and `title_width` using the
     freed space; ellipsize the title down to `0` as width shrinks further,
     then drop `icon`, then `options`, keeping `hide` last.
   - Compute header `height` from **shown** controls only (not clipped-away
     `actions`).
   - Preserve existing inspection properties (`header`, `truncated`, `shown`)
     and hidden-control focus behavior (`tool_windows.rs:1264-1300`). Update
     `layout.rs:131-139` and rewrite `tool_windows.rs:1155-1259` in the same
     slice.
2. **Docked header surface:**
   - Paint unfocused docked/overlay headers (and decide explicitly whether
     detached native-window panel headers match) with a distinct surface:
     either a new themed `PaintRole` (paralleling `PaintRole::FloatingTitle`
     in `theme_paint.rs:95`) or `ColorRole::SurfaceContainer` paired with
     `ColorRole::OnSurfaceContainer` (and `SurfaceHover` when `focus_within`).
   - Verify contrast in built-in dark, light and seeded palettes, and refresh
     any affected gallery/README screenshots.

---

### Area 6: Detached-window return for hidden owners

#### Findings verified (Draft 1 misreading corrected)

- `EventContext::redock_window()` does **not** synchronously fail with
  `RuntimeError::Hidden`; it only enqueues `PresentationAction::Redock`
  (`native_windows.rs:1341-1355`).
- The host later calls `Runtime::redock` -> `admit_return(view, dest, closing = false)`
  (`native_windows.rs:714-753`), which returns `Err(RuntimeError::Hidden)` and
  marks the receipt `Failed`.
- Because a hidden `ToolWindowLayout` (e.g., in an inactive `Tab`) does not
  run `update_layout` while hidden, the failed receipt sits in `model.redocking`,
  `panel.rs:408` blocks further attempts, and **the detached native window
  stays open after the model already marked the tool collapsed or docked**.
- Separately, `panel.rs:407-411` clears `panel_pending` before
  `cx.redock_window()?`, so `RuntimeError::WindowRequestFull` silently drops a
  return with no retry.

#### Decision D6 — two clean options

- **Option 6A (preserve `docs/contracts.md:1435-1446`):**
  - Keep `Runtime::redock` visible-owner-only.
  - Retain the owning layout's `WidgetId` and check its effective visibility
    from the detached panel's visible presentation context.
  - Use `redock_window()` when the owner is visible, and close admission when
    the owner is hidden (for panels whose close policy is `Redock`).
  - Observe the return receipt from the detached panel's own visible `update`
    (not only the hidden layout's `update_layout`).
  - Handle `CloseRejected`, `Failed`, `WindowRequestFull` and visibility races
    cleanly without retry loops — reconciling model state (including any group
    sibling collapsed by docking) if a return is refused.
  - Preserve `child_redocked`'s distinction between an unrequested user close
    (collapses tool) and a controller-requested `set_mode(Docked)` (stays
    expanded when owner becomes visible).
- **Option 6B (update `docs/contracts.md:1437` — requires explicit sign-off):**
  - Drop `closing &&` at `native_windows.rs:744` so `admit_return` honors
    `Component::accepts_hidden_redock` for explicit redock requests as well as
    accepted closes.
  - **Pros:** Eliminates the entire close-admission hazard (programmatic
    `collapse`/`set_mode(Docked)` never invokes `App::on_close` or prompts the
    user), lets `Panel` keep a single `cx.redock_window()` path, and removes
    Studio's `request_close` vs `request_redock` branching in `recover_windows`.
  - **Cons:** Explicitly reverses `docs/contracts.md:1437`, `CHANGELOG.md:42`,
    `layout.rs:219-222` and `tool_window_modes.rs:1874`.
  - Still fix `panel.rs:407-411` (`WindowRequestFull` recovery) and detached
    receipt observation from the panel's visible context.

In both 6A and 6B, **defer** a bulk `dock_all` controller method until
single-panel return and refusal semantics are verified.

---

### Area 7: Additional verified defects & improvements from review

These concrete issues were found across `crates/pert-ui-widgets/src/tool_windows/`
during the Codex and Claude audits. High and medium items are scheduled into
the plan; low-priority items are either bundled cleanly or recorded in
`TODO.md` if deferred.

#### High priority (fix before new features)

1. **Workspace capture persists uncommitted drag geometry**
   (`divider.rs:125-163,174-190`; `panel.rs:241-259,285-310`;
   `layout.rs:1212-1221,1271-1283,1302-1317`; `docs/contracts.md:1908-1912`):
   divider and floating-frame drags mutate the persisted preference fields live,
   so `capture_workspace` during a drag that is later cancelled with Escape
   saves the cancelled value. Keep committed preferences separate or capture
   original values while a gesture is active.
2. **Held divider can retarget a replacement panel mid-drag**
   (`divider.rs:75-89,150-163,181-216,326-344`; `model.rs:547-565,744-758`):
   expanding another panel in the same group during a divider drag resizes the
   new panel while Escape/commit still operate on the original keys. Cancel
   the active drag when affected panel identities or layers change.
3. **Stripe drag payload identifies tools only by string key**
   (`stripe.rs:41-48,597-604,1120-1139,1182-1214`; `docs/contracts.md:103-108`):
   removing and recreating a tool with the same key while a drag is active lets
   the drop move the new incarnation. Carry a panel incarnation ID and validate
   it on drop.
4. **Stale native detach receipts keyed only by string key**
   (`layout.rs:734-740,1526-1535,1619-1654`; `panel.rs:331-339`;
   `model.rs:257-265`): a failed detach receipt from a removed tool can later
   force a recreated same-key tool into docked mode. Bind receipts to panel
   `WidgetId`/incarnation and retire stale entries on removal.
5. **Lost detached return on `WindowRequestFull`** (`panel.rs:407-411`):
   `panel_pending` is cleared before `cx.redock_window()?`, dropping the return
   on a full queue with no retry or rollback.

#### Medium priority

6. **No-op `reorder` mutates global persisted order**
   (`model.rs:638-668`; `layout.rs:1246-1252`; `controller.rs:176-183`):
   reordering a tool to its current within-group slot can shift its global
   position across other edges while returning `false` without notification.
   Detect no-ops before mutating.
7. **Toggle permission revocation leaves pointer click armed**
   (`stripe.rs:707-714,1080-1112`; `docs/contracts.md:402-409,521-526`):
   if dragging remains allowed when toggle permission is revoked and then
   restored before release, the old press still toggles. Track click
   eligibility separately and cancel permanently on revocation.
8. **Restore notifications carry stale pre-restore geometry**
   (`workspace.rs:321-402`; `model.rs:589-595`): placement, mode and expansion
   notifications are built before restored extents and floating frames are
   written. Apply all restored fields first, then emit ordered notifications.
9. **Armed stripe press dropped on every layout redescription**
   (`stripe.rs:597-604`): `Stripe::reconcile` unconditionally calls
   `reset_input`, cancelling a held press across a same-button redescription.
   Preserve armed state when the armed button still exists and stays allowed.
10. **Panel `actions` and content can collide in workspace addressing**
    (`panel.rs:69-74`; `R/layout.rs:1048-1059`; `R/runtime/workspace.rs:223-228`):
    the `actions` wrapper is structural, so persistable controls in `actions`
    and panel content sharing a key produce `DuplicatePath`. Address carefully
    alongside Area 3 with an explicit compatibility rule for existing workspace
    documents (or track as a dedicated follow-up).
11. **Hidden header actions inflate header height** (`panel.rs:724-731`):
    addressed directly in Area 5.

#### Low priority (bundle if cheap or record in `TODO.md`)

12. **Keyboard parity for stripe options menu when toggles are denied**
    (`stripe.rs:146-154,636-638,1259,1268-1285`; `model.rs:445-457`): allow
    stripe keyboard focus when any button has an actionable options menu even
    if toggling is denied.
13. **`ToolWindowChange::extent` uses `Option<f32>` while controller uses
    `Length`** (`mod.rs:264,326` vs `controller.rs:271,300`): consider unifying
    to `Option<Length>` while the library is unpublished.
14. **Ambiguous comma/colon inspection strings** (`layout.rs:1340-1384`):
    document as display-only summaries or use structured inspection where
    supported.
15. **Per-call `format!` allocations in hot layout/stacking/visibility paths**
    (`layout.rs:16-23,812-816,892-900,1673-1687`): replace with zero-allocation
    prefix/suffix matching.

---

## Implementation sequence

Each slice lands with its own failing-first regression tests, rustdoc, affected
`docs/contracts.md` / guide updates, `api/` listings (whenever public API
changes) and `CHANGELOG.md` entry.

1. **Slice 1 — Geometry, identity & notification integrity (Area 7: #1–#4,
   #6–#9):** Fix uncommitted drag capture, divider retargeting, stripe drag
   incarnation, stale detach receipt retirement, no-op `reorder`, toggle
   revocation arming, restore notification geometry, and armed press survival
   across redescription.
2. **Slice 2 — Center minimums & opposing-edge allocation (Area 1):** Add
   `center_min_width` / `center_min_height`, respect hard center `limits()`,
   fix opposing-edge & second-divider reservation, divider drag bounds,
   redescription, inspection, and narrow-viewport tests (including the 640 ×
   480 scaled nested-center scenario and `validation_report()` checks).
3. **Slice 3 — Declarative `group_split` (Area 4):** Add
   `ToolWindowLayout::group_split`, keep chosen vs. effective split separate,
   inert handling on `EdgeMode::None`, `reset_group_split`, workspace round
   trips and doc updates.
4. **Slice 4 — Reactive expansion observation (Area 2):** Add
   `ToolWindowController::expanded_binding(&impl StateOwner, key)` backed by
   one snapshot signal + `ReadSignal::map`, FIFO-safe coalesced housekeeping in
   `deliveries`, and tests for mount + pre-flush `restore_workspace`,
   `replace_root`, detached panels, `ForeignRuntime`, reset and FIFO ordering.
5. **Slice 5 — Panel header contrast & degradation (Area 5 + #11):** Implement
   revised degradation order (`actions` before readable title, `show_icon`
   recomputation, shown-only header height), themed docked header surface with
   `OnSurfaceContainer`, dark/light CPU renders and updated tests.
6. **Slice 6 — Detached-window return (Area 6 + #5):** Implement the approved
   D6 path (6A or 6B), fix `WindowRequestFull` loss in `panel.rs:407-411`, and
   add headless host tests for hidden owners, refusal, deferred admission,
   queue saturation, visibility races and pending detaches.
7. **Slice 7 — Horizontal stripe content (Area 3 + #10, #12):** Add
   `top_stripe_content` / `bottom_stripe_content` with workspace slots, bounded
   thickness, button-priority overflow, foreground drop indicators, overlay
   focus isolation, Tab-order contract update, stripe keyboard parity (#12),
   and gallery demonstration.
8. **Slice 8 — Final integration & workspace gate:** Run the full workspace
   gate from `AGENTS.md`, `api/generate.sh`, gallery screenshots/headless
   check, and Linux native checks (noting `TODO.md` **NATIVE-03** remains open
   for Windows/macOS).
