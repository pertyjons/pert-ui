# TODO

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
- [ ] 2026-09-15 `crates/pert-ui-runtime/src/example.rs` `Example::new` — Rust
  and data invariants: clamps a non-finite input instead of rejecting it. Return
  an error from a fallible constructor and add a rejection test.
```

## Open on the development platform

- [ ] 2026-12-15 `crates/pert-ui-runtime/src/runtime/compose.rs`
  `Runtime::paint_scene` — the documented pending-update check misses queued
  derived computations. A write through a mapped binding can compose stale
  drawing before a flush. Settle computations before checking pending readers
  and test both changed and unchanged mapped results.
- [ ] 2026-12-16 `crates/pert-ui-extras/src/document/control.rs`
  `Control::arrange` — State and interaction contracts: a caret inside the
  spaces hanging past the left edge of a wrapped right-to-left line gets a
  negative x (-178 for byte 60 of two words with 80 spaces between them at
  300 px). The reveal clamps the horizontal offset to zero, so the caret is
  clipped while the IME rectangle is clamped into view. Clamp the drawn caret
  as the IME rectangle is, and test it.

- [ ] 2026-12-18 `crates/pert-ui-widgets/src/tool_windows/stripe.rs` — The
  armed stripe starts dragging only above `DRAG_THRESHOLD`. Other sources
  and `DragTracker` start at equality. Test the exact boundary and align the
  comparison so the same motion gives the same result across sources.
- [ ] 2026-12-18 `crates/pert-ui/tests/foundation/component_module.rs`
  `every_name` — The promised import coverage omits existing component
  exports including `ClickCounter`, `Easing` and `Transition`. Check the
  list against the public module so removing an export fails the test.
- [ ] 2026-12-18 `crates/pert-ui/src/platform/drag_smoke.rs`
  `check_preview` — The native verification check expects opaque magenta,
  but the source leaves the preview at `DragPreview::DEFAULT_OPACITY`
  (0.85). On Fedora 45 Wayland the interior pixel was [241, 48, 241, 255],
  stopping the check before later cursor assertions. Set
  `.opacity(Opacity::OPAQUE)` on this placement fixture and rerun the native
  drag check.
- [ ] 2026-12-21 `apps/gallery/src/gallery.rs` `Gallery::mount` — The status
  bar marks both the hint and zoom controls as essential. At 320 × 640 the
  initial hint pushes Reset zoom and the percentage outside the visible
  strip in both themes. Let the hint collapse first so zoom stays usable.
  Check all zoom controls at that width with the initial and longer hints.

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
  review: the diagram editor, log explorer and inventory example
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
  inner shape shadows and the squared coverage fixtures for gradient masks and blurred shadows.
  The same run covers capture read-back without row padding (0.3.157), which DX12
  offers only with `UnrestrictedBufferTextureCopyPitchSupported`; record
  whether the adapter had the feature.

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

- [ ] **NATIVE-04 (macOS)** 2026-10-08 `apps/gallery/src/interaction_check.rs`
  — Verification and review: on macOS 26.7, activating Finder during
  `--interaction-check` previously stalled for an unidentified cause. Since
  0.3.152 a probe whose window stops painting frames reports an
  interruption, confirmed by a hand minimize on Fedora 45 GNOME/Wayland
  (2026-12-08); run the interaction check there, activate another
  application during it and record whether it ends with that cause.
