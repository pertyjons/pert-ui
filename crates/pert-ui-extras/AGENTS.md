# Optional controls instructions (`pert-ui-extras`)

These rules supplement the repository root [AGENTS.md](../../AGENTS.md) for
`crates/pert-ui-extras/`.

## Conventions and boundaries

- Optional controls in `pert-ui-extras` follow the same component API
  conventions as built-in widgets: read
  [`crates/pert-ui-widgets/AGENTS.md`](../pert-ui-widgets/AGENTS.md) and the
  relevant [contracts](../../docs/contracts.md) before changing a control
  family.
- Keep `pert-ui-extras` free of unwanted desktop feature unification and
  verify that `pert-ui` has no reverse dependency edge to `pert-ui-extras`.
- Test optional feature configurations (`--no-default-features`, `document`,
  `document-serde`) via `scripts/gate.sh feature-matrix`, including import
  rejection doctests for disabled modules.
