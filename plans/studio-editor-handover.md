# Handover: Studio editor proposals

2026-12-18 · Covers steps 0–2 through `df71cd6`.

Read [the evaluation and plan](studio-editor-evaluation.md) first; it has the priorities,
invariants and stop conditions. [studio-editor-gaps.md](studio-editor-gaps.md) is the
consumer's original proposal.

## Done

- Step 0: the example applications are packages in `examples/` (`50d36f5`).
- Step 1, H1: `Driver::pointer`, `click_at`, `drag`, `begin_drag` and
  `testing::PointerDrag` in `crates/pert-ui-runtime/src/testing.rs`.
- Step 1, H2: `Rect::center`, `inset`, `offset`, `from_corners`, `union` and
  `Point::offset`, `distance` in `crates/pert-ui-scene/src/`.
- Existing library code, gallery, examples, guide and tests use them where they fit.
  Facade tests share `center`, `xy`, `pointer`, `pointer_at`, `click_at` and
  `drag_between` in `crates/pert-ui/tests/support/mod.rs`.
- Step 2 added `InlineToggle::controlled(checked: bool, name, on_change)`.
  Use `Dynamic` over `ToolWindowController::expanded_binding` to follow the
  restored layout without a second writable signal.

## Evidence for step 1

- The workspace gate in AGENTS.md, the API listings and the facade's `png`, `svg`,
  `serde` and no-default-features configurations passed on Linux before the commit.
  Only the two plan files changed after that run.
- Codex reviewed the change. Its findings were fixed and have regression tests where they
  concerned the new API. The fixes themselves have not been reviewed independently.
- Not run: the native checks. `apps/gallery/src/interaction_check.rs` and
  `crates/pert-ui/src/platform/drag_smoke.rs` changed and are only compiled. Run
  `cargo run --locked -p pert-ui-native-checks` on an unlocked desktop with a hardware GPU.

## Evidence for step 2

The Linux workspace gate and API listing check passed. The [workspace
test](../crates/pert-ui/tests/surfaces/tool_windows.rs) covers restoration
before the first flush, clicks and layout reset. The [controlled control
tests](../crates/pert-ui/tests/controls/controlled.rs) cover refusal and
cancellation. Native checks and verification in Studio remain open.

## Worth knowing

- The driver settles after each event and advances the clock by 16 ms. A test that uses it
  flushes at `ui.now()` or later; `Duration::ZERO` gives `TimeReversed`.
- Keep raw `Runtime::pointer_input` in tests of input before a flush, an exact event
  sequence or an exact time. With the driver they stay green without checking their point.
  Five such places were restored after review.
- `Painter::fill_triangle` deliberately does not use `from_corners` and `union`.
- Hand-written centers remain where code has a plain `[f32; 4]`, such as inspection
  bounds, or centers one axis only.

## Next

1. Start step 3 by comparing the diagram and interval editors. Inventory
   gesture handling, selection, snapping, resize handles and viewport code.
   Consider a tone curve editor as another example.
2. Probe #1, #2, the rest of #3, #4 and captured #11 through the public
   facade. Use `PointerDrag` for headless checks.
3. In step 4, extract reusable behavior. Revisit the two-consumer
   rule for small related geometry helpers before choosing the API. Keep model edits and
   undo history in the application.
4. Try H3 and H4 in the existing examples in step 5.

The displayed working range (#7c) and badge clipping (#12) need maintainer
decisions when work reaches those proposals.
