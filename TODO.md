# TODO

[Draft plan for pert-ui-mcp](plans/pert-ui-mcp.md)

Verified deviations from [AGENTS.md](AGENTS.md) or the design notes, and
concrete improvements, found outside the scope of the task that noticed them.
Entries are suggestions for the maintainer to prioritize — do not fix them
without instruction.

## Entry rules

- Record verified findings, not hunches: a lint, `rg` or `ast-grep` hit is a
  lead until you have read the code and the governing rule.
- Name the file, item or document, the rule or design decision involved, the
  deviation or improvement and its benefit, and a suggested fix.
- Search this file before adding an entry and update an existing one instead of
  duplicating. Append newest items last within their section.
- Organize entries in two sections: work that can be done on the Linux
  development machine (`## Open on the development platform`), and native
  evidence needing other platforms (`## Needs another platform`, grouped by
  the platforms needed).
- Remove an entry when a change resolves it (the changelog and Git history
  record what was done). Resolving an existing entry is in scope only when the
  user includes it or the task needs it.
- Keep this file for deviations and missing platform evidence — not a
  changelog, feature backlog or design proposal (those belong in `docs/`).
  Do not leave a `TODO`/`FIXME` comment in shipped code as the sole record.
- Format:

```markdown
- [ ] 2026-09-15 `crates/runtime/src/example.rs` `Example::new` — Rust
  and data invariants: clamps a non-finite input instead of rejecting it. Return
  an error from a fallible constructor and add a rejection test.
```

## Open on the development platform

- [ ] 2026-12-23 `crates/widgets/src/collections/virtual_list/behavior.rs`
  `VirtualList::arrange` — Layout of estimated lists: without overscan, an
  estimate far above the real extents mounts only a few more lines in each
  pass, so a flush can fail with `UpdateLimit` after `MAX_FLUSH_WAVES`. With
  3000 rows of 10 in a 1000-pixel viewport, mounting, `reveal` and the wheel
  fail at an estimate of 200, and also End at 1000. An estimate of 100, or the
  default overscan with any of these, settles. Size the next window from the
  lines measured so far, or document the bound on `VirtualList::estimated`.
- [ ] 2026-12-24 `crates/extras/src/range_slider.rs` `RangeSlider::paint` —
  Look of the controls: the track and the selected band are twice
  `MetricRole::BorderWidth` thick, so a theme with border width 0 shows only the
  handles. Give both a minimum thickness, and check the other sliders alike.

- [ ] 2026-12-24 `crates/widgets/src/controls` `Button`, `InlineToggle`,
  `Checkbox` — State feedback: a control that becomes enabled while the pointer
  rests on it keeps its resting look until the pointer moves, since it ignored
  the move while disabled. Set the hover state from `UpdateContext::hovered`
  when a control becomes interactive, and test it with a bound permission.
- [ ] 2026-12-24 `crates/runtime/src/theme/palette.rs` `COLOR_SOURCES` —
  Readability of the built-in palettes: in the dark one, `TextSelection` is only
  1.06:1 against `SurfaceHover`, so selected text in a hovered field is marked by
  hue alone, and a file browser's `Error` text on a selected row reaches only
  3.4:1 (4.3:1 in the light palette). Adjust the values and add both pairs to
  `assert_readable` in `crates/ui/tests/presentation/readable.rs`.
- [ ] 2026-12-24 `crates/widgets/src/controls/choice.rs` and `select` —
  Readability: a closed grouped `Select` draws its group prefix in `Muted` on its
  button fill, which under the pointer is `ButtonHover`: 3.2:1 in the built-in dark
  palette, below 4.5:1 for text. Use the button's own foreground for the prefix
  while hovered, or change the fills, and add the pair to `assert_readable`.
- [ ] 2026-12-28 `crates/widgets/src/shared/caption.rs` `fit_line`, and the
  `measure` of `Button`, `OptionList` and the other controls with a caption —
  Error handling: a caption is measured whole before it is shortened, so one
  wider than the raster limit fails the flush with `TextLimit::RasterSide`
  although its shortened form fits: 2000 letters "W" in a `Button` in a 120-pixel
  `Wrap`. Measure plain captions with `fitted_text` at the offered width first.

## Needs another platform

Native evidence that cannot be produced on the development machine. Each
entry names the platforms it needs; run it there and record the result in
the [native evidence](docs/verification.md#native-evidence) record.

### Windows and macOS

- [ ] **NATIVE-02** 2026-09-21 `docs/verification.md` — Verification and
  review: Fedora 44 GNOME/Wayland has the injected-pointer native check and a
  hand check (2026-09-26), but Windows and macOS have no native evidence for
  the drag session or the tab drag-out: run `platform::smoke::drag_smoke` and the
  hand check on the gallery's Drag & drop page there and record the results
  in the evidence record.
- [ ] **NATIVE-03** 2026-10-05 `docs/verification.md` native evidence —
  Verification and review: floating tool-window frames and own native
  windows now have Linux evidence (Fedora 44 GNOME/Wayland, 2026-10-05)
  through the native gallery interaction check, but Windows and macOS have
  none. Run `cargo run --locked -p pert-ui-native-checks -- interaction` and
  the hand check listed in the evidence table there and record the results.
- [ ] **NATIVE-05** 2026-10-20 `docs/verification.md` — Verification and
  review: the diagram editor, log explorer and inventory example
  windows, `SelectableText`, table cell editing and Tab traversal scopes have
  Linux hand-check evidence (Fedora 44 GNOME/Wayland, 2026-10-28 and
  2026-11-05) but none on Windows or macOS. Run them by hand there (the
  examples' main tasks, pointer selection and copying into another
  application, double-click and F2 editing with commit and cancel, Tab
  through a scoped table, IME into a cell editor) and record the results.
  IME composition into a cell editor has no native evidence on any platform:
  the maintainer deferred it on Linux on 2026-11-05 (see `plans/follow-ups.md`,
  "Script coverage and Linux IME composition hand check").

- [ ] **NATIVE-06** 2026-12-21 `crates/system-fonts`, `docs/verification.md` —
  Verification and review (F4/F5 cross-platform checkpoint): Linux Fedora 45
  verified `pert_ui::system_fonts()`, dynamic `libfontconfig.so.1` absence,
  32 MiB `.ttc` extraction, Vulkan GPU/CPU parity, and external minimal release
  binary size, but Windows 11 25H2 (DirectWrite startup, mixed-script fallback,
  `msyh.ttc` sizing, and upstream `fontique 0.14.0` `backend/dwrite.rs:54`
  init-unwrap disposition) and macOS Tahoe 26 (CoreText startup, `Menlo`
  preference, `PingFang.ttc` sizing) have no execution evidence yet. Run the
  system-fonts tests and native gallery (`pert-ui-gallery`) on both platforms
  and record results in `docs/verification.md`.

- [ ] 2026-12-09 `crates/wgpu/src/tests/cpu_parity.rs` — Verification and
  review: Phase 2 (sweep gradients, gradient masks/vectors, alpha strip) and
  Phase 4 (isolated layers, rounded/cut clips, group opacity) CPU/GPU parity
  passed on Linux Vulkan (Intel UHD Graphics 770), but Windows (DX12) and macOS
  (Metal) have no native parity evidence yet. Run `native_cpu_gpu_parity` on
  both platforms and record the results in `docs/verification.md`, including
  inner shape shadows and the squared coverage fixtures for gradient masks and blurred shadows.
  The same run covers capture read-back without row padding (0.3.157), which DX12
  offers only with `UnrestrictedBufferTextureCopyPitchSupported`; record
  whether the adapter had the feature.

- [ ] 2026-12-25 `crates/wgpu` `SceneShared`, `SceneRenderer`, `v30` —
  Verification and review: embedded `SceneShared`/`SceneRenderer` sub-viewport
  rendering (`native_scene_renderer_sub_viewport_and_shared_targets`) and
  `DrawExternalTexture` CPU/GPU parity
  (`native_external_texture_gpu_lifecycle_and_cpu_parity`, both `wgpu` 31 and
  `v30` on `wgpu` 30.0.2) passed on Linux Vulkan (Intel UHD Graphics 770), but
  Windows (DX12) and macOS (Metal) have no native execution evidence yet. Run
  both ignored `pert-ui-wgpu` tests and
  `native_referenced_external_textures_follow_preparation` (with
  `--features wgpu30`) on Windows and macOS and record the results in `docs/verification.md`.

### Windows, macOS, Fedora KDE and Ubuntu

- [ ] **NATIVE-01** 2026-09-20 `docs/verification.md` — Verification and
  review: the native gallery save/restart/restore passes on Fedora
  GNOME/Wayland (last on 2026-12-15, Fedora 45), but Windows, macOS, Fedora KDE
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

- [ ] **NATIVE-04 (macOS)** 2026-10-08 `apps/gallery/src/checks/interaction.rs`
  — Verification and review: on macOS 26.7, activating Finder during
  `--interaction-check` previously stalled for an unidentified cause. Since
  0.3.152 a probe whose window stops painting frames reports an
  interruption, confirmed by a hand minimize on Fedora 45 GNOME/Wayland
  (2026-12-08); run the interaction check there, activate another
  application during it and record whether it ends with that cause.
