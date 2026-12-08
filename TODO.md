# TODO

Verified deviations from [AGENTS.md](AGENTS.md) or the design notes, and
concrete improvements, found outside the scope of the task that noticed them.
See "Reporting deviations and improvements" in AGENTS.md for the entry format
and lifecycle. Entries are suggestions for the maintainer to prioritize.

- [ ] **NATIVE-01** 2026-09-20 `docs/verification.md` — Verification and review:
  the native gallery save/restart/restore passes on Fedora 44 GNOME/Wayland
  (last on 2026-11-05, 0.3.101), but Windows, macOS, Fedora KDE and Ubuntu
  26.04 GNOME/KDE from the [native evidence](docs/verification.md#native-evidence)
  matrix have no restart check. Run `cargo run --locked -p pert-ui-native-checks
  -- workspace_restart` on each and record the results before shipping support
  for those platforms; headless checks do not replace native execution.
- [ ] **NATIVE-02** 2026-09-21 `docs/verification.md` — Verification and review: Fedora 44
  GNOME/Wayland has the injected-pointer native check and a hand check
  (2026-09-26), but Windows and macOS have no native evidence for the drag
  session or the tab drag-out: run `platform::drag_smoke` and the hand check on
  the gallery's Drag & drop page there and record the results in the evidence record.
- [ ] **NATIVE-03** 2026-10-05 `docs/verification.md` native evidence — Verification and review: floating tool-window frames and own native windows now have Linux evidence (Fedora 44 GNOME/Wayland, 2026-10-05) through the native gallery interaction check, but Windows and macOS have none. Run `cargo run --locked -p pert-ui-native-checks -- interaction` and the hand check listed in the evidence table there and record the results.
- [ ] **NATIVE-04** 2026-10-08, narrowed 2026-11-19
  `apps/gallery/src/interaction_check.rs` and
  `apps/gallery/src/workspace_check.rs` — Verification and review: the probes
  report a hidden window immediately and the native runner ends that process
  with the reported cause. A Wayland minimize can go unreported (winit
  0.30.13 delivers no `WindowEvent::Occluded` there and the surface did not
  report `Frame::Occluded`, Fedora 44 GNOME, 2026-11-05); the probes' and the
  runner's module documentation say so since 0.3.122, and that such a run
  ends by an unrelated failure, the timeout or an unaware pass. Still open:
  on macOS 26.7, activating Finder during `--interaction-check` previously
  stalled for an unidentified cause; that platform needs its own
  interruption check. A separate interruption cause for a window that
  presents no frame within a bound after an action would also cover Wayland,
  and needs a minimize by hand to verify.
- [ ] **TEXT-01** 2026-10-18 `crates/pert-ui-runtime/src/text_fields.rs`
  `TextArea` — Improvement (plan slice 6, large-buffer editing): an editor's
  text is limited to `TextEditError::MAX_TEXT_BYTES` (16 KiB) and is prepared
  as one `TextLayout`, which `TextLimit::MAX_RASTER_SIDE` also bounds (about
  400 lines at scale 1), so a document editor cannot hold a real document.
  Decide between extending `TextArea` and a separate document editor, then
  prepare text per paragraph and rasterize only visible paragraphs, carrying
  selection, caret, IME and movement across paragraph boundaries (the public
  `TextSelection` is built on one `TextLayout`). Measure edit latency and
  memory on a defined corpus before choosing a capacity; see
  `plans/app-author-improvements.md` slice 6. The editor capacity must also
  become separate from the other text limits that share `MAX_TEXT_BYTES`
  today: labels, toasts, IME preedit, combined rich text, ellipsis fitting and
  label help tooltips. A compile-time check (`text/tabs.rs` `MAX_STYLES`) ties
  it to Parley's style limit, so it cannot exceed about 32 KiB.
  `UiStrings::MAX_TEXT_BYTES` (1024) is a separate limit. The design plan is
  [plans/document-editor.md](plans/document-editor.md) (2026-11-04, accepted
  as direction, not scheduled; its raster admission and memory guarantees are
  open items OD1–OD6).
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
- [ ] 2026-10-27 `Cargo.lock` `clipboard-win` — Rust and data invariants
  (dependencies): the yanked `clipboard-win 5.4.1` (Windows clipboard, through
  `arboard`) was updated to 5.4.3 on 2026-11-04 (0.3.100), and the Linux
  dependency gate passed. The Windows native clipboard check of the update is
  still missing; run it on Windows and record the result.
- [ ] **RENDER-05** 2026-11-12, narrowed 2026-12-01
  `crates/pert-ui-wgpu/src/shapes.wgsl` — Improvement (performance): the
  gallery's card workload pans and zooms 4 to 5 % slower on the GPU than at
  0.3.103 (0.08 ms of 2.1 ms on Intel UHD Graphics 770, read-back included),
  and zoomed out further 4 % faster. The entry's CPU and present parts are
  resolved in 0.3.128. Ruled out on the GPU
  (`plans/rendering/render05-probe/README.md`): flat varyings instead of the
  storage record, a solid box for every rectangle, lazy record reads, quads
  without the span's margin and skipping the corner loop. Before trying more,
  find where the time goes with GPU timestamp queries: the read-back in the
  measured time hides the shape pass's own share.
- [ ] 2026-12-07 `crates/pert-ui-runtime/src/drawing.rs` `Painter::focus_ring`
  — Improvement (contrast): the single-color inward ring is hard to see on
  fills close to `FocusRing`, and `FocusRingContrast` is not drawn by any
  built-in control. Draw a two-band ring as one shape so both renderers agree,
  and decide keyboard-only focus with it (`plans/layout-consistency.md`).
- [ ] 2026-12-07 `crates/pert-ui-runtime/src/choice_controls.rs`, `select.rs`,
  `inline_controls.rs` — Component API conventions: text editors take an
  `editable` Permission while signal-bound choice controls have no read-only
  state; only a read-only parameter gives them one. Add `editable`/`read_only`
  builders with a stated rule for a permission that changes on redescription.
- [ ] 2026-12-07 `crates/pert-ui-wgpu`, `crates/pert-ui-cpu` gradients —
  Verification: no test compares a gradient's GPU output with the CPU
  renderer's; add a native check on a hardware GPU.
- [ ] **THEME-01** 2026-12-07 `crates/pert-ui-runtime/src/runtime/theme.rs`
  built-in light palette — Improvement (read, not rendered): `SurfaceHover`
  (0.78, 0.83, 0.90) and `SurfaceContainer` (0.78, 0.82, 0.88) are nearly the
  same color, so a hover fill over a container surface, such as
  `PaintRole::FloatingTitleHover` over `FloatingTitle`, is close to invisible
  in the light palette. Render the pair, then separate the two roles with a
  contrast test between them.
