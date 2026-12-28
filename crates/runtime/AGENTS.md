# Runtime instructions (`pert-ui-runtime`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/runtime/`.

## Scheduling, invalidation and input

- Retain layout, text and drawing data for unchanged widgets. Binding changes
  invalidate only their dependencies. No unconditional redraw loop, hidden-view
  polling or whole-root rebuild merely because a live-data update occurred.
  Visibility must stop unnecessary presentation work, and unmount must release
  subscriptions.
- Keep physical pressed-key state separate from committed text and IME
  composition. Support simultaneous keys without a single-key shortcut model.
  Classify OS repeats and reset component-owned held actions on focus loss,
  hiding and unmount.
- Never publish signals from reconciliation except for the documented lifecycle
  cleanup in [component redescription](../../docs/contracts/composition.md#component-redescription).

## Callback-facing endpoints and real-time boundaries

- Callback-facing endpoints in `src/mailbox.rs` and `src/parameter_binding/`
  must uphold the real-time producer rules in
  [`crates/core/AGENTS.md`](../core/AGENTS.md): no allocation,
  locking, panics, logging, I/O, OS event-loop wakes or heap drops on
  time-critical producer threads, with bounded work and explicit overflow/
  reclamation semantics.

## Inspection and diagnostics

- Keep inspection and diagnostic contracts independent of rendering and of any
  tooling transport. MCP belongs in the optional `pert-ui-mcp` adapter, and
  other protocols belong in the application.
- Capture owned snapshots on the UI thread; remote tooling must not hold live
  UI handles, and hosts expose additional app state explicitly.
- Unknown sizes/styles stay absent until measured. Event history is bounded and
  disabled by default, with success/failure/cancellation distinguished;
  inspection must not schedule polling.
- Do not claim a working cross-thread inspection path from headless DTOs alone.
- Read [inspection and diagnostics](../../docs/contracts/inspection.md),
  [callback timing](../../docs/contracts/callback-timing.md) and
  [input and focus](../../docs/contracts/input-focus.md) before changing those
  areas.

## Verification

- Run `scripts/gate.sh consistency` after changing shared drawing,
  `ControlBox`, `Painter::focus_ring`, `ColorRole::OnButton` or `Shadow`
  primitives (verified across scene, runtime and widgets).
