# TODO

[Plan for pert-ui-mcp](plans/pert-ui-mcp.md)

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

- [ ] **GALLERY-01** 2026-12-30 `apps/gallery/src/pages/tools.rs`, the Themes
  page's color roles — In a window of 900 by 600, the tiles are too narrow for the
  word "Secondary", and its last letter is cut in half. `ui_check` of
  `pert-ui-gallery-mcp --page theme --size 900x600` reports both labels as
  `text_overflows`. Give the tiles a minimum width that holds the word, so that
  they wrap to more rows instead.
- [ ] **OVERLAY-01** 2026-12-31 `crates/widgets/src/windows/tool_windows/model.rs`
  `Model::set_overlay` — An overlay tool window hides when focus leaves it, and
  `focus_entered` remembers that focus was there since it expanded. A docked panel
  sets it too. So when focus has visited a docked tool window and is elsewhere, and
  the application makes it an overlay (`ToolWindowController::set_overlay`), it
  hides at once instead of showing as an overlay. Set `focus_entered` in
  `set_overlay` to whether focus is in the panel now, and test it with focus in
  the center.
- [ ] **INPUT-01** 2027-01-01 `crates/runtime/src/runtime/pointer.rs`
  `host_dispatch_pointer` — Rust and data invariants: recreation must not retarget
  stale events. The cleanup after a failed pointer event finds the component to cancel
  by its serial alone. When a deferred operation replaces the runtime and then fails
  during that event, serials start over, and an unrelated component of the new
  runtime gets `cancel_input`. Keep the owner as a `WidgetId` and use `entry_of`, as
  `key_input` does, and test it like
  `a_failed_key_does_not_cancel_input_in_a_runtime_that_replaced_its_own`.
- [ ] **GALLERY-02** 2027-01-01 `apps/gallery/src/code.rs` `Syntax::item_end` — An
  item ends at its first closing brace, so a constant whose value is a block or a
  struct loses its final `;`. The Keyboard page's source listing shows `KEY_ROWS`
  without it, and the copied code does not compile. Let a `const` or `static` end at
  the `;` after the brace, and test it in `code/tests.rs`.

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
