# TODO

Verified deviations from [AGENTS.md](AGENTS.md) or the design notes, and
concrete improvements, found outside the scope of the task that noticed them.
See "Reporting deviations and improvements" in AGENTS.md for the entry format
and lifecycle. Entries are suggestions for the maintainer to prioritize.

## Open on the development platform

Work that can be done on the Linux development machine (Fedora,
GNOME/Wayland).

- [ ] 2026-12-14 `crates/pert-ui-widgets/src/tool_windows/panel.rs`
  `Panel::new` — Workspace addressing: the `"actions"` wrapper is marked
  `.structural()`, so a persistable control inside `ToolWindow::actions` that
  shares a key with a persistable control in the panel's body collides with
  `DuplicatePath` during workspace capture/restore. Give the header actions slot
  a non-structural workspace segment (with an explicit compatibility rule for
  existing workspace documents) and add a collision test.
- [ ] 2026-12-14 `crates/pert-ui-widgets/src/tool_windows/layout.rs`
  `ToolWindowLayout` — Performance hygiene: hot layout, stacking and
  visibility queries allocate `format!("divider-{}", edge.name())` /
  `format!("stripe-{}", edge.name())` strings on each pass. Replace those
  comparisons with zero-allocation static strings or prefix/suffix matching.
- [ ] 2026-12-14 `crates/pert-ui-widgets/src/tool_windows/layout.rs`
  `ToolWindowLayout::inspect` — Inspection diagnostics: comma- and
  colon-separated inspection summaries (`expanded`, `overlay`, `extents`, etc.)
  do not escape keys containing `,` or `:`. Document them as display-only
  summaries or migrate to structured inspection values when supported.
- [ ] 2026-12-14 `crates/pert-ui/examples/log_explorer/session.rs`
  `tail_interval` — Verification and review: `cargo run --locked -p pert-ui
  --features png,svg,desktop-cpu --example log_explorer -- --lines 10000`
  reproducibly hits `RuntimeError::UpdateLimit` during the live-tail follow
  phase in debug builds because `tail_interval` (10 ms) pushes new tail batches
  faster than a 10,000-line debug flush completes, re-triggering the mailbox
  within the same flush (`--lines 1000` passes with 4.39 ms worst flush). Bound
  per-flush mailbox draining or increase `tail_interval` / gate follow batches
  per frame so `--lines 10000` settles deterministically in debug builds.
- [ ] 2026-12-14 `docs/screenshots/floating-windows.png`, its `.webp` copy
  and `docs/screenshots/gallery-tour.webp` — Public API and documentation
  are one deliverable: the captures show tab strips as filled cards with an
  accent underline, which the joined tabs of 0.3.177 replaced. Capture the
  `windows` page again with `--screenshot` and rebuild the lossless WebP copy
  and the tour; the development machine has no WebP encoder installed
  (`cwebp`, `img2webp`), so the PNG alone would leave the copies out of step.

## Needs another platform

Native evidence that cannot be produced on the development machine. Each
entry names the platforms it needs; run it there and record the result in
the [native evidence](docs/verification.md#native-evidence) record.

### Windows and macOS

- [ ] **NATIVE-02** 2026-09-21 `docs/verification.md` — Verification and
  review: Fedora 44 GNOME/Wayland has the injected-pointer native check and a
  hand check (2026-09-26), but Windows and macOS have no native evidence for
  the drag session or the tab drag-out: run `platform::drag_smoke` and the
  hand check on the gallery's Drag & drop page there and record the results
  in the evidence record.
- [ ] **NATIVE-03** 2026-10-05 `docs/verification.md` native evidence —
  Verification and review: floating tool-window frames and own native
  windows now have Linux evidence (Fedora 44 GNOME/Wayland, 2026-10-05)
  through the native gallery interaction check, but Windows and macOS have
  none. Run `cargo run --locked -p pert-ui-native-checks -- interaction` and
  the hand check listed in the evidence table there and record the results.
- [ ] **NATIVE-05** 2026-10-20 `docs/verification.md` — Verification and
  review: the `diagram_editor`, `log_explorer` and `inventory` example
  windows, `SelectableText`, table cell editing and Tab traversal scopes have
  Linux hand-check evidence (Fedora 44 GNOME/Wayland, 2026-10-28 and
  2026-11-05) but none on Windows or macOS. Run them by hand there (the
  examples' main tasks, pointer selection and copying into another
  application, double-click and F2 editing with commit and cancel, Tab
  through a scoped table, IME into a cell editor) and record the results.
  IME composition into a cell editor has no native evidence on any platform:
  the maintainer deferred it on Linux on 2026-11-05 together with script
  coverage beyond the bundled fonts (`plans/follow-ups.md`).

- [ ] 2026-12-09 `crates/pert-ui-wgpu/src/cpu_parity.rs` — Verification and
  review: Phase 2 (sweep gradients, gradient masks/vectors, alpha strip) and
  Phase 4 (isolated layers, rounded/cut clips, group opacity) CPU/GPU parity
  passed on Linux Vulkan (Intel UHD Graphics 770), but Windows (DX12) and macOS
  (Metal) have no native parity evidence yet. Run `native_cpu_gpu_parity` on
  both platforms and record the results in `docs/verification.md`, including
  the squared coverage fixtures for gradient masks and blurred shadows.
  The same run covers capture read-back without row padding (0.3.157), which DX12
  offers only with `UnrestrictedBufferTextureCopyPitchSupported`; record
  whether the adapter had the feature.

### Windows, macOS, Fedora KDE and Ubuntu

- [ ] **NATIVE-01** 2026-09-20 `docs/verification.md` — Verification and
  review: the native gallery save/restart/restore passes on Fedora
  GNOME/Wayland (last on 2026-12-13, Fedora 45), but Windows, macOS, Fedora KDE
  and Ubuntu 26.04 GNOME/KDE from the [native
  evidence](docs/verification.md#native-evidence) matrix have no restart
  check. Run `cargo run --locked -p pert-ui-native-checks --
  workspace_restart` on each and record the results before shipping support
  for those platforms; headless checks do not replace native execution.

### Windows only

- [ ] 2026-10-27 `Cargo.lock` `clipboard-win` — Rust and data invariants
  (dependencies): the yanked `clipboard-win 5.4.1` (Windows clipboard, through
  `arboard`) was updated to 5.4.3 on 2026-11-04 (0.3.100), and the Linux
  dependency gate passed. The Windows native clipboard check of the update is
  still missing; run it on Windows and record the result.

### macOS only

- [ ] **NATIVE-04 (macOS)** 2026-10-08 `apps/gallery/src/interaction_check.rs`
  — Verification and review: on macOS 26.7, activating Finder during
  `--interaction-check` previously stalled for an unidentified cause. Since
  0.3.152 a probe whose window stops painting frames reports an
  interruption, confirmed by a hand minimize on Fedora 45 GNOME/Wayland
  (2026-12-08); run the interaction check there, activate another
  application during it and record whether it ends with that cause.
