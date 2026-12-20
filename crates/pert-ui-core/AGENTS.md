# Core instructions (`pert-ui-core`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/pert-ui-core/`.

## Scope and boundaries

- Core quantities, identities, parameter contracts and edit transitions must
  stay free of window, GPU and OS-service dependencies and remain testable
  headlessly.
- Give domain quantities and identities validated types with private
  invariants. Keep IDs distinct from indices, labels, display order and
  samples/ticks.

## Real-time producer boundaries and live data

- Time-critical producer callbacks must not allocate, lock, panic, log, perform
  I/O, wake the OS event loop or destroy heap-owned data.
- Producer endpoints need preallocation, bounded work and explicit
  overflow/reclamation behavior. A generic channel or atomics alone do not
  prove real-time safety. Keep callback-safe endpoints separate from ordinary
  UI senders.
- Telemetry may be lossy with explicit freshness/gap semantics. Committed edits
  and terminal gesture outcomes must not silently disappear. Test full queues,
  removal, shutdown and conflicting updates.
- State precisely which operations are measured or proven bounded; do not claim
  zero CPU or cross-platform safety from compilation.

## Verification

- Any change to the live-data protocols in `src/live/` must run their `loom`
  models via `scripts/gate.sh loom`. The models are the memory-ordering
  evidence; a stress test alone is not.
- Read [data and edit ownership](../../docs/contracts/data-ownership.md) before
  changing producer, parameter or mailbox contracts.
