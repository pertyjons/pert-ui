# TODO

Verified deviations from [AGENTS.md](AGENTS.md) or the design notes, and
concrete improvements, found outside the scope of the task that noticed them.
See "Reporting deviations and improvements" in AGENTS.md for the entry format
and lifecycle. Entries are suggestions for the maintainer to prioritize.

## Open on the development platform

Work that can be done on the Linux development machine (Fedora,
GNOME/Wayland).

- [ ] 2026-12-09 `crates/pert-ui/src/svg_images.rs` `parse` — Dependency
  improvement (`resvg 0.51`): `usvg` now supports a custom `FontResolver`
  trait with `fontdb` kept opt-in. If SVG `<text>` support is added later,
  implement `usvg::FontResolver` over `pert-ui`'s existing font registry
  rather than pulling `fontdb` into the dependency graph.
- [ ] 2026-12-09 `crates/pert-ui-wgpu/src/lib.rs` `Renderer::render_offscreen` —
  Dependency improvement (`wgpu 31`): `render_offscreen` currently pads every
  readback row to `COPY_BYTES_PER_ROW_ALIGNMENT` (256 bytes) and strips the
  padding after mapping. Request `wgpu::Features::UNRESTRICTED_BYTES_PER_ROW`
  when the adapter supports it and fall back to 256-byte padding otherwise,
  reducing readback buffer size and row-padding overhead on supporting GPUs.
- [ ] 2026-12-09 `crates/pert-ui-runtime/src/text/raster.rs` `uses_autohinter`
  and `HintingCache` — Dependency improvement (`skrifa 0.50`): `skrifa`
  introduced `Font`/`ScalerFont`/`AutohintContext` and `read-fonts`'
  hint-reliant font check. Evaluate whether adopting them simplifies
  `uses_autohinter` and `HintingCache` while remaining compatible with the
  shared font data passed from Parley/swash.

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
  both platforms and record the results in `docs/verification.md`.

### Windows, macOS, Fedora KDE and Ubuntu

- [ ] **NATIVE-01** 2026-09-20 `docs/verification.md` — Verification and
  review: the native gallery save/restart/restore passes on Fedora
  GNOME/Wayland (last on 2026-12-08, 0.3.152), but Windows, macOS, Fedora KDE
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
