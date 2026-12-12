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
- [ ] 2026-12-10 `crates/pert-ui-runtime/src/controls.rs` `Label::prepare`
  and `crates/pert-ui-runtime/src/file_browser/view.rs` `EntryRow` —
  presentation regression from the file browser's columns (0.3.158): a label
  with `TextOverflow::Ellipsis`/`MiddleEllipsis` and an icon slot counts as
  rich content and is clipped at its edge without "…". Every entry row has an
  icon, and the name column is now narrow, so in the gallery's File browser
  "Latest project" shows as "Latest proje" with its trailing link icon cut
  off, and an unreadable entry's failure text loses its ending. Fit plain text
  with icon slots by measuring the slots, cutting the text to the remaining
  width and composing the slots around the fitted text, so both ellipsis
  modes keep the icons; test it on a narrow label with leading and trailing
  icons and on the file browser's rows. Then add a File browser screenshot to
  `docs/screenshots`.
- [ ] 2026-12-11 `crates/pert-ui-runtime/src/shapes/shadow/coverage.rs`
  `derive` — Rendering improvement: derived shadow coverage is quantized to
  8-bit linear steps, so over a very dark background the faintest tail of a
  light glow jumps from 0 to 13/255 in sRGB at its first step, where the
  analytic box shadow fades smoothly (measured in
  `crates/pert-ui/tests/presentation/coverage_shadows.rs`
  `rounded_mask_shadow_agrees_with_the_box_shadow_in_both_tones`). Quantize
  with a deterministic ordered dither, or store derived coverage in a
  perceptual encoding both renderers decode, and tighten that test's
  light-on-dark bound to encoded bytes.
- [ ] 2026-12-12 `crates/pert-ui-runtime/src/text_fields.rs`
  `TextField::counter` — Usability improvement: the counter is in the Error
  role whenever the draft is below a nonzero minimum, including an empty
  field nobody has typed in, so the gallery's Sign-in form opens with "0/20"
  and "0/8" in red. A required field already reports emptiness through its
  own status when it saves. Keep the counter Muted while the draft is empty
  and before the first edit, turning it to Error once a draft below the
  minimum exists, and test both states.
- [ ] 2026-12-12 `crates/pert-ui-runtime/src/text.rs` `TextStyle::metric` —
  Custom widgets through the public contract: the mapping from a text style
  to its size metric is `pub(crate)`, so a custom component that sizes or
  annotates text by style (the gallery's type specimen ladder) must repeat
  the match and drifts when a style is added. Make it a documented public
  `const fn` and use it in the gallery's `StyleSize`.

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
  both platforms and record the results in `docs/verification.md`. The same
  run covers capture read-back without row padding (0.3.157), which DX12
  offers only with `UnrestrictedBufferTextureCopyPitchSupported`; record
  whether the adapter had the feature.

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
