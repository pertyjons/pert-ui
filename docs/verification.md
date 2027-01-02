# Verification and evidence

This record states what the current checks establish, the native evidence per
platform and what is still missing, and local measurements with their limits.
The commands follow [AGENTS.md](../AGENTS.md) and `.github/workflows/ci.yml`;
that workflow is the authoritative current gate. It is not a history: what
each release changed is in the [changelog](../CHANGELOG.md), and earlier
versions of this record, with the per-plan evidence of completed plans, are in
Git history (this file at commit f5fde76).

## Workspace gate

During active development, run only targeted tests covering what changed so
iteration stays fast. Before pushing, run the full pre-push gate
(`scripts/gate.sh dev-local` plus any extra profiles required for the change).
The change-to-gate table is in
[AGENTS.md](../AGENTS.md#verification-and-review), and both local runs and
`.github/workflows/ci.yml` execute the shared profiles in
[`scripts/gate.sh`](../scripts/gate.sh) (local prerequisites: Bash, Python 3
and `ast-grep`): formatting, Clippy, the workspace tests, the facade examples'
and example applications' headless sessions, the doctests, strict rustdoc, the
diagnostics snapshots, structural consistency (`scripts/consistency-guard.sh`
and `scripts/test-placement.py`),
documentation hygiene (`scripts/doc-hygiene.sh`) and the API listing gate
(`scripts/gate.sh api-update` regenerates listings locally for review;
`scripts/gate.sh api` verifies a clean committed baseline, as CI runs). The
`dev-local` profile runs `workspace-dev`, `diagnostics`, `consistency` and
`doc-hygiene`. This page explains those checks rather than repeating the
command list, so the list stays in one executable place.

The `pert-ui-diagnostics` package (`tests/diagnostics`, never published)
holds `trybuild` snapshots of the compiler messages pert-ui shapes with
`#[diagnostic::on_unimplemented]` on its extension traits and the seals of
`StateOwner`, `ParameterValue` and `LiveItem`, and with
`#[diagnostic::do_not_recommend]` on `AppError`'s blanket conversion. rustc's wording changes between releases, so the
snapshot test is ignored in the runs above, which compile it and skip it;
CI's `diagnostics` job runs it on Linux with the toolchain
`rust-toolchain.toml` pins:

```sh
cargo test --locked -p pert-ui-diagnostics -- --ignored
```

A changed message or a toolchain update regenerates the snapshots with
`TRYBUILD=overwrite` and the same command, and the `.stderr` diff is reviewed
like the `api/` listing. The contract in a snapshot is what pert-ui writes:
the `message`, `label` and `note` texts of its diagnostic attributes. The rest
of rustc's output around them is reviewed as evidence but is not a promise.
In particular, several snapshots (the `Component` cases `c01` and `c06` among
them) include rustc's list of the first implementors of a trait. A new
built-in type that sorts early changes that list without any change to a
pert-ui message. That churn is expected: regenerate the snapshots and check
that the diff touches only the implementor list. A `compile_fail` doctest is different evidence: on
stable Rust, rustdoc does not check the error code a `compile_fail,E0XXX`
block names, so the doctest passes for any compile error, a typo included. It
proves a type-level restriction that must hold on every toolchain, such as
`StateOwner` being sealed, not the message.

The same package holds the `testing` module's closure check
(`tests/testing_closure.rs`). It reads the committed API listings under
`api/` for the runtime and for the facade's default, `cpu`, no-default and
`desktop-cpu` configurations, starts from the types `testing` exports and the
`Runtime` methods its names exist for, follows their methods, associated
constants, fields and variant payloads across the pert-ui packages, and fails
for every reached type that is neither in `testing`, nor in the prelude, nor
on its reviewed exclusion list; it also fails on a listing line it does not
recognize and on an unresolved or ambiguous type name. It is not ignored, so
it runs in `cargo test --locked --workspace`. It does not run
cargo-public-api: the API listing gate keeps its input current, so a change
that forgets to regenerate the listings fails CI's `api-listing` job, not
this test.

Changes to the core live-data protocol additionally run the release-profile
Loom models named in AGENTS.md. Dependency, feature, platform and release
changes also need the release tests, feature configurations, headless gallery
and packaging steps of `.github/workflows/ci.yml` (`workspace-dev`,
`workspace-release`, `feature-matrix` and `packaging`), the MSRV check AGENTS.md
names and the [package and consumer checks](#package-and-consumer-checks). A passing headless
gate is evidence for contracts that do not require a native session; it is not
evidence for GPU output, focus routing or platform integration.
CI splits dev, release, feature-matrix and packaging into parallel cached jobs
on Linux and Windows, runs the same four gates sequentially in one cached
`macos` job on macOS (to avoid macOS runner queue timeouts), and builds the dev
and test profiles without debuginfo or incremental caches; it retains every
check. The facade's integration tests are grouped into a few
area binaries under `crates/ui/tests/<area>/main.rs` (with feature-gated
tests in `tests/features`), so feature configurations run `--lib --test features`
alongside full `--all-targets` Clippy rather than re-running feature-independent
widget suites for every feature flag.

### Text engine and toolchain

The toolchain and declared minimum Rust version are 1.101.0 (updated from 1.100.0, which replaced 1.99 at 0.3.116).
The 1.101.0 update adds `core::str::FromStr` alongside `TryFrom<&str>` on
`ChoiceId`, enables `trim-paths = "object"` in `[profile.release]`, adopts
`Vec::try_remove` in tab notification delivery, resolves the new Clippy lints,
and refreshes the `i03` E0599 diagnostic headline. Parley is at 0.14.0 (since the 0.12.0 upgrade that added grapheme-sized shaped clusters, CSS-like line-box and whitespace behavior, vertical alignment for spans and inline boxes, CJK line-break control and the lower-level `parley_engine`). The runtime keeps Parley's paragraph layout because
its current text controls need Parley's line breaking, alignment and editing
geometry. It uses the new vertical alignment for icon spans while continuing to
center icon ink on neighboring text; current plain and rich text preserve their
spaces, so the new `TreeBuilder` whitespace-collapse modes are not enabled.
Explicit CJK line-break policy and lower-level line breaking need a demonstrated
consumer requirement. Parley's grapheme, shaping and line-break fixes apply
through the existing text service; no new application API is required.

### System font discovery (F4) and upstream backend disposition

- **OS-free runtime boundary:** `pert-ui-runtime` keeps `parley/system` and
  `fontique/system` disabled in its manifest (`cargo tree -p pert-ui-runtime`
  shows no OS font-service dependencies). Operating-system discovery lives in
  `pert-ui-system-fonts` (wired into `pert-ui` via the `system-fonts` feature,
  implied by `native`, while `--no-default-features` and bare `cpu` stay
  OS-service-free). `scripts/consistency-guard.sh` structurally enforces that
  `pert-ui-runtime`, `pert-ui-wgpu` and `pert-ui-cpu` never construct a default
  or system-enabled `parley::FontContext` / `fontique::Collection`.
- **Reference-test tripwire (`PERT_UI_FORBID_SYSTEM_FONTS`):** Setting
  `PERT_UI_FORBID_SYSTEM_FONTS=1` causes `pert-ui-system-fonts`'s session
  factory to fail with `FontDiscoveryError::Unavailable` before touching OS
  font APIs. `crates/ui/tests/features/system_fonts.rs` runs both a
  fixed-font reference subprocess (proving isolation under Cargo feature
  unification) and a positive-control subprocess (proving the tripwire fires).
- **Session stability vs. upstream enumeration/metadata `mmap`:** Admitted faces
  (including `.ttc`/`.otc` faces extracted by `pert-ui-system-fonts`) are
  pinned in memory via bounded file reads, so shaping and rasterization of
  admitted faces retain no path-backed files and never reload from disk.
  Upstream `fontique 0.14.0` still performs short-lived `mmap` calls both
  during initial catalog enumeration and during lazy family metadata lookups
  (`font.rs:33–38`, `backend/fontconfig.rs:729–825`, `backend/dwrite.rs:86–130`,
  `scan.rs:167`); that remains an explicit upstream limitation.
- **Upstream `fontique 0.14.0` unwrap disposition (no blanket `catch_unwind`):**
  - `backend/dwrite.rs:54` (`DWriteSystemFonts::new(false).unwrap()`) — fallible
    DirectWrite initialization; track/report upstream and prioritize before F5.
  - `backend/coretext.rs:181` (`CFDictionary::new(...).unwrap()`) and
    `backend/fontconfig.rs:678` (`Pattern::new().unwrap()`) — allocation-failure
    unwraps; record explicitly without masking panics via `catch_unwind`.
- **F4→F5 evaluation evidence (2026-12-21, Fedora 45 Workstation):**
  - Deterministic unit tests in `pert-ui-runtime` and `pert-ui-system-fonts`
    cover lazy role resolution, role-error latching, resumable fallback past
    the 32-candidate window, multi-weight static family ordering, covered-blank
    repair reuse across subsequent strings/paragraphs/evictions, `.ttc`/`.otc`
    extraction, and I/O error propagation.
  - **Linux Fedora 45 (kernel `7.3.9-300.fc45.x86_64`, GNOME/Wayland,
    `fontconfig-2.18.4-1.fc45`, Intel UHD Graphics 770, Mesa 26.3.2, Vulkan,
    rustc 1.100.0, winit 0.30.13, wgpu 31.0.1) — verified:**
    - `ldd` on the `pert-ui` `features` binary shows no `DT_NEEDED` link to
      `libfontconfig`. Running under `bwrap --ro-bind /dev/null
      /usr/lib64/libfontconfig.so.1.17.0 --unsetenv FONTCONFIG_FILE` confirms
      that a dynamically missing/unreadable `libfontconfig.so.1` degrades
      cleanly to `TextError::NoFont` in both `Runtime` and `App::headless`
      without panicking, while fixed-source workloads stay unaffected.
    - Host catalog inspection (177 installed families) confirmed `Body` ->
      `Cantarell` (6 faces, 682 KB), `Monospace` -> `Noto Sans Mono` (variable,
      569 KB), CJK (`世界`) -> `Noto Sans CJK KR` extracted from the 32 MiB
      `NotoSansCJK-VF.ttc` collection with `FC_INDEX` named-instance bits,
      Arabic (`مرحبا`) -> `PakType Naskh Basic`, Cyrillic/Greek/decomposed
      `e\u{0301}` -> `Noto Sans`, and `★`/`❤️`/`😀` -> `DejaVu Sans`.
    - Temporary offscreen/window capture parity probe using
      `App::new(...).fonts(pert_ui::system_fonts())` at 480×280 scale 1 across
      regular/bold/italic/oblique, monospace, mixed scripts and an editable
      `TextField` produced 11,823 visible GPU ink pixels with a maximum 8-bit
      channel difference of 1 against `CpuRenderer`.
    - `cargo run --locked -p pert-ui-native-checks -- --skip-clipboard` passed
      all 19 non-clipboard checks (including `native_cpu_gpu_parity`,
      `native_text_rendering_probe`, `workspace_restart`, and both 43-step GPU
      and CPU `pert-ui-gallery` interaction checks); the run also caught and
      led to fixing `crates/ui/tests/features/system_fonts.rs` using
      `#[ignore]` on subprocess helpers (now self-re-executed via env var so
      `pert-ui-native-checks --list` includes only real native checks).
  - **F5 external minimal release binary check (2026-12-21, Linux x86_64):**
    An external crate depending only on `pert-ui` (default `desktop` feature)
    running `App::new("Minimal", ...)` built cleanly (`--release`), ran
    `--headless` via `pert_ui::system_fonts()`, carried zero `pert-ui-noto`,
    `pert-ui-material-icons` or `pert-ui-material-symbols` edges in
    `cargo tree --edges normal`, and measured **17,107,472 bytes** stripped.
    Direct byte inspection confirmed `NotoSans.ttf`, `NotoSansMono.ttf`,
    `MaterialIconsOutlined-Regular.otf` and
    `MaterialSymbolsOutlined-Regular.ttf` are all absent from the binary, while
    only the 6,080-byte `MaterialIconsOutlined-Builtin.otf` subset is present.
  - **Still unverified on other platforms:** Windows 11 25H2 (DirectWrite, `msyh.ttc`
    sizing, upstream `backend/dwrite.rs:54` disposition) and macOS Tahoe 26
    (CoreText, `Menlo` preference, `PingFang.ttc` sizing) have **no execution
    evidence**.

## Semantic completeness

The gallery test `every_interactive_gallery_component_has_complete_semantics`
walks every gallery page headless. On each page, every presented component
that reports itself interactive must have semantics with a role, a resolved
non-blank name and, for a role that presents a value (checkbox, switch, radio
group, segmented choice, slider, number and text inputs, combo box, readout,
progress), that value. The name may be the component's own, its element's
label (`Element::with_label`), or one a wrapping `Field` gives it; both reach
the part of a composite that represents it through the composite's internal
structure. A concealed component, one whose semantics are `protected`
(`Semantics::protected`), must report no value. A disabled component offers no actions, and neither does a disabled item.
A QuickPick or CommandPalette result reported disabled still delivers a
click or Enter to the choose callback, because choosing it is where the
application explains why it is unavailable (see `PickItem`); its item offers
no semantic action.

The check's evidence is limited to what it walks: the gallery's own
compositions, on the pages as they open. Controls a page hides (an inner
unselected tab, a collapsed section, a closed popup) are checked only where a
page shows them, components that are not interactive are structure and need
no semantics, and compositions a consumer builds are not covered. A new
component is covered once a gallery page shows it.

## Native evidence

On 2026-12-29, `native_cpu_gpu_parity` passed on Fedora 45 Workstation,
kernel 7.3.11-300.fc45.x86_64, GNOME Wayland, Intel UHD Graphics 770
(ADL-S GT1), Vulkan, Mesa 26.3.2. The largest channel difference on the
shape and stroke edge fixtures was one. Shared targets and sub-viewports
passed on wgpu 31. External texture lifecycle and CPU parity passed on
wgpu 30 and 31.

On 2026-12-29 the same desktop ran the native scheduling changes in
`c0aa55fa` with rustc 1.101.0, winit 0.30.13 and wgpu 31.0.1.
`cargo run --locked -p pert-ui-native-checks -- --skip-clipboard` passed
the window, capture, drag, renderer and workspace restart checks. Three
checks initially failed. The pacing probe recorded a 71.6 s gap, the GPU
gallery missed the filtered command palette and the software gallery did
not autoscroll a document drag. Each passed when run separately with the
same binaries. The pacing probe measured 99.3 presentations per second
at a reported 99.981 Hz, and both gallery checks completed all steps.
The cause of the initial failures is unknown. The system clipboard was
left untouched by the native suite.

After merging at `0ee02f75` on 2026-12-29, a clean build on the same
Fedora 45 desktop (GNOME Shell 51.2 on Wayland) passed every check selected
by `cargo run --locked -p pert-ui-native-checks -- --skip-clipboard` in
one run. Both gallery interaction checks passed. The pacing probe measured
98.9 presentations per second at a reported 99.981 Hz. The clipboard
check was excluded.

On 2027-01-02 the maintainer checked the file dialog by hand in the release build
of the text editor example at 0.4.10, on Fedora 45 GNOME/Wayland (GNOME Shell 51.2,
Intel UHD Graphics 770) with GPU presentation, and found no problems. The
suggested steps covered hidden files, typed paths, finding a row by typing,
refreshing, a narrow window, saving over a hidden file and remembering the choice.

On 2027-01-02, 0.4.10 at `dd7f646e` passed every check selected by
`cargo run --locked -p pert-ui-native-checks -- --skip-clipboard` in one run on
Fedora 45 Workstation, kernel 7.3.11-300.fc45.x86_64, GNOME Shell 51.2 on
Wayland, Intel UHD Graphics 770 (ADL-S GT1), Vulkan, Mesa 26.3.3, with rustc
1.101.0, winit 0.30.13 and wgpu 31.0.1. The pacing probe measured 99.6
presentations per second at a reported 99.981 Hz. The clipboard check was
excluded.

The target matrix is Fedora 44 with GNOME or KDE, Ubuntu 26.04 LTS with GNOME
or KDE, Windows 11 25H2 with DirectX 12, and macOS Tahoe 26 with Metal. Linux
uses Wayland and Vulkan. Only Fedora 44 GNOME/Wayland/Vulkan has native
execution evidence, continued on Fedora 45. Every other matrix platform has **no native evidence**;
headless CI does not change that status. A later run should record its OS patch,
adapter and driver rather than infer missing details.

On 2026-12-22, the experimental WebAssembly gallery (`apps/web-gallery` via
`crates/web`) was built locally with `wasm-bindgen 0.2.130` and
exercised interactively on Linux (`x86_64`) in Chrome and Firefox over local
HTTP (`http://127.0.0.1:8080`), confirming WebGPU rendering (including isolated
sRGB layers) and CPU Canvas 2D fallback. Chrome presented faster than Firefox;
Safari, Windows, macOS and mobile browsers have no execution evidence yet.

On 2026-12-23, `scripts/gate.sh web-browser` passed in headless Chrome 159 and
Firefox 162 on Fedora 45 (`x86_64`) with the CPU renderer. It drives
`pert-ui-web` through the browsers' remote protocols: typing, chorded buttons,
shortcuts, paste, page focus, IME composition, paint failures and canvas limits.
Composition and focus loss ran in Chrome only, with composition events the
browser created on request rather than an installed IME. macOS behavior was
imitated, and mobile browsers did not run.

On 2026-12-28, a scripted MCP client started the release build of
`pert-ui-gallery --mcp` on Fedora 45, Wayland, once with GPU and once with
`--cpu` presentation. Requests woke the idle window, captures were returned, and
the gallery closed when the client left. The client also dragged a slider and
hovered over a button with `ui_input`, and with GPU presentation filled in and
cleared a search field. That input goes through the runtime and not through the
window system. With both, the client later held a slider over several calls and
captured it meanwhile; cancelling restored the value and releasing kept it.
Another window that opened and took the focus ended the gesture and restored the
value. No native window was detached or hidden. On 2026-12-29 the client also
captured the debug build's window with its controls marked, and compared the
interface before and after a drag, with GPU and `--cpu` presentation. After the
review repairs of 0.3.227 the held and the interrupted gestures, the marks and
the comparison passed again with both, and so did every check of
`pert-ui-native-checks`. With 0.3.228, the client opened every page of the native
gallery by its key with both, was refused while a dialog was open, and found a
page that had a window of its own with GPU presentation.

On 2026-12-29, with 0.3.229 on the same system, a scripted MCP client used the
release build of `pert-ui-gallery --mcp`. With GPU presentation it typed into a
concealed field and an inline number, set sliders, knobs and number fields to exact
numbers, and typed into a page in a window of its own, whose title it read. It
also cancelled a held drag, which restored the value. With both GPU and `--cpu`
presentation it read the help of tool-window stripes, was refused behind an open
dialog, and revealed and set a control on another page. The gallery does not
replace its interface or stop its clock, so those repairs have only automated tests.
With 0.3.230 and both kinds of presentation, it waited for a tooltip by what the
help says, saw a tool-window stripe change when a click collapsed a window, and was
told that a number field on another page was hidden.

On 2026-12-21, the injected native drag check passed on Fedora 45 Workstation,
GNOME/Wayland, kernel 7.3.9-300.fc45.x86_64, Intel UHD Graphics 770,
Mesa 26.3.2-2. The window scale was 1. The check verified opaque preview
placement at scales 1 and 1.25, cursor changes, release outside the window
and tab detachment into a second native window. Input was injected through
the adapter.

On 2026-12-20, outside the target matrix, Fedora 45 Workstation on Wayland
(kernel 7.3.9-300.fc45.x86_64, Intel UHD Graphics 770, Vulkan,
mesa-vulkan-drivers-26.3.2-2.fc45.x86_64) passed the selected
`native_cpu_gpu_parity` check with clipboard checks skipped. A separate
temporary offscreen probe compared CPU and GPU channels for the plot records
example at 960 × 820 logical pixels, scales 1, 1.25 and 2, with and without
a cursor. The largest absolute 8-bit channel difference was one for
`--linked` and two for `--frequency` with overlapping translucent layers.
These are observed differences, without a per-command parity classification
or a manual interaction check.

On the same Fedora 45 hardware on 2026-12-20, a temporary instrumented
debug build at the plot focus fix (`abad509`) recorded Vulkan timestamps
around the offscreen gallery encoder, including stroke coverage, layers
and the root pass. Each row measures the whole visible Level & trace page
scrolled to the chosen plot at 1280 × 800 logical pixels. The runtime driver
alternated clicks 25 logical pixels to either side of center, then applied
a 2× pinch and alternated horizontal scrolls of 20 logical pixels. Each
condition ran once, discarding 10 frames and measuring 60 serially.
Columns show GPU p50 / p95 in milliseconds. Forced redraws of an unchanged
scene are the control. These observations exclude CPU preparation, uploads
before the encoder, readback, window presentation and input latency.

| Plot | Scale | Unchanged | Cursor | Pan |
|---|---:|---:|---:|---:|
| Comparison | 1 | 1.16 / 1.32 | 1.18 / 1.39 | 0.71 / 1.43 |
| Frequency | 1 | 1.47 / 1.48 | 1.47 / 1.48 | 0.68 / 1.22 |
| Comparison | 1.25 | 1.95 / 1.97 | 1.02 / 2.05 | 2.08 / 2.10 |
| Frequency | 1.25 | 2.18 / 2.19 | 2.19 / 2.22 | 1.00 / 1.14 |

The machine was shared and GPU clocks were uncontrolled. The scenes differ
after zoom, so the numbers cannot isolate the cost of a gesture. A visual
check at scale 1 of the focused Intervals entry in the frequency example showed
a continuous ring after hiding and restoring the bars. CPU regression tests
sample the focus outline and clearance in the visible and hidden states at scales 1, 1.25
and 2. The gallery test exercises runtime input routing and page changes.
Native OS gesture translation and other GPUs remain unverified here.

A run on 2026-11-13 at 0.3.118, with the renderers covering strokes
themselves, passed the 18 checks other than the clipboard's, which was left
out: Fedora 45, kernel 7.3.3-300.fc45.x86_64, GNOME on Wayland, Intel UHD
Graphics 770 (ADL-S GT1) with Mesa 26.2.6 on Vulkan, rustc 1.100.0, winit
0.30.13 and wgpu 30.0.1.

On 2026-12-13 the filtered native run on Fedora 45, kernel
7.3.8-300.fc45.x86_64, GNOME Shell 51.2 on Wayland, passed
`multi_window_smoke`, `workspace_restart` and both `interaction` checks
with rustc 1.100.0, winit 0.30.13 and wgpu 31.0.1. The checks did not
report the adapter. The specific close into a hidden tool layout and F10
before first focus have headless regression tests.

On 2026-12-15 the filtered `workspace_restart` check passed again on the
same Fedora 45 GNOME/Wayland setup with rustc 1.100.0. All entries applied
and the restored document matched the saved capture. The check did not
report the adapter.

The run on 2027-01-01 (0.4.3) used `--skip-clipboard` and passed 20 of the
other 21 checks of `cargo run --locked -p pert-ui-native-checks`, the
workspace restart and the interaction check on the GPU included: Fedora 45
Workstation, kernel 7.3.11-300.fc45.x86_64, GNOME Shell 51.2 on Wayland,
Intel UHD Graphics 770 (ADL-S GT1) with Mesa 26.3.3 on Vulkan, rustc 1.101.0,
winit 0.30.13 and wgpu 31.0.1. `interaction_check_cpu` failed there in a step
that types into a focused field, and passed its 43 steps in five of six
later runs. Nobody kept the desktop idle, and the focus of the two failed
runs was not logged. Of four logged runs each of this version and 0.4.2, the
only failure was one of 0.4.2, when the compositor took the keyboard focus
from the window.

The run on 2026-12-25 at 78fab47 (0.3.212) used `--skip-clipboard` and
passed all 21 non-clipboard checks of `cargo run --locked -p
pert-ui-native-checks`, including
`native_scene_renderer_sub_viewport_and_shared_targets`,
`backend31::imp::scene_renderer::tests::native_external_texture_gpu_lifecycle_and_cpu_parity`,
the workspace restart and both interaction checks with their 43 steps: Fedora
45 Workstation, kernel 7.3.10-300.fc45.x86_64, GNOME Shell 51.2 on Wayland,
Intel UHD Graphics 770 (ADL-S GT1) with Mesa 26.3.2 on Vulkan, rustc 1.101.0,
winit 0.30.13 and wgpu 31.0.1. On the same hardware and day,
`cargo test --locked -p pert-ui-wgpu --features wgpu30 --lib -- --ignored
backend30::imp::scene_renderer::tests::native_external_texture_gpu_lifecycle_and_cpu_parity`
also passed under wgpu 30.0.2 on Vulkan.

On 2026-12-26 (0.3.213), `native_referenced_external_textures_follow_preparation`
and `native_external_texture_gpu_lifecycle_and_cpu_parity` passed under both
wgpu 31.0.1 and 30.0.2 with `cargo test --locked -p pert-ui-wgpu --features
wgpu30 --lib -- --include-ignored external_texture`, on the same desktop, GPU
and Mesa version with kernel 7.3.11-300.fc45.x86_64. The other native checks
were not repeated, and Windows (DX12) and macOS (Metal) remain unchecked.

An earlier `--skip-clipboard` run, on 2026-12-24 at 5ed7de4a (0.3.204),
passed the other 19 checks, the workspace restart and both interaction checks
with their 43 steps included: Fedora 45, kernel 7.3.9-300.fc45.x86_64, GNOME
Shell 51.2 on Wayland, Mesa 26.3.2, rustc 1.100.0, winit 0.30.13 and wgpu
31.0.1. The adapter was not recorded.

The latest full run, on 2026-12-22 at 6ec8a5a7 (0.3.190), passed **all 20
checks** of `cargo run --locked -p pert-ui-native-checks`, the clipboard check
and the workspace restart included: Fedora 45, kernel 7.3.9-300.fc45.x86_64,
GNOME Shell 51.2 on Wayland, Intel UHD Graphics 770 (ADL-S GT1) with Mesa
26.3.2 on Vulkan, rustc 1.100.0, winit 0.30.13 and wgpu 31.0.1. Both
interaction checks passed their 43 steps.

An earlier full run passed **all 19 checks** of `cargo run --locked -p
pert-ui-native-checks` on 2026-11-05 at 9655e56 (0.3.101): Fedora 44, kernel
7.2.15-200.fc44.x86_64, GNOME Shell and Mutter 50.6 on Wayland, Intel UHD
Graphics 770 (ADL-S GT1) with Mesa 26.2.6 on Vulkan, rustc 1.99.1, winit
0.30.13 and wgpu 30.0.1, the clipboard check and the workspace restart
included. Earlier runs also used an Intel Iris Xe (RPL-P) and an Intel Arc
A370M on Fedora 44; their environments were recorded incompletely. Unless
a row names another system, it is Fedora 44 GNOME/Wayland/Vulkan only; Windows and macOS have no
evidence for any of them.

| Contract or check | Fedora GNOME/Wayland/Vulkan evidence |
|---|---|
| Window startup, resize, zero-size restore, settled idle and GPU pixel readback | Passed. |
| Standard controls, popups, numeric inputs and native focus-loss dispatch | Passed in native smoke checks. |
| Text editing with injected IME preedit and commit | Passed; inline numeric text mode passed 2026-09-26. |
| Text-field context menu and clipboard | Passed by hand through the clipboard provider's X11 fallback. |
| Dialogs, nested menus, banners, toasts, rich text, font and icon replacement | Passed in native smoke checks. |
| Two-window startup focus transfer; three retained surfaces, recovery, suspend/resume and re-dock | Passed. |
| Live workload; workspace save and restore across two processes | Passed. |
| Native check runner, view transforms, quarter-turn pixels, window and widget capture | Passed. |
| Presentation pacing above 60 Hz | Passed on one monitor reporting 99.981 Hz. |
| `ZoomView` zoom and pan | Reported working by hand. |
| Raster-image GPU rendering | Passed on Linux/Vulkan; the original record did not name a distribution. |
| Drag session through injected native pointer events, including preview, release outside and tab detach | Passed 2026-09-26; these were injected events. |
| Drag cursor, fractional-scale preview and real pointer leaving the window | Reported working by hand 2026-09-26. |
| SVG gallery section, menu bar, native pinch | No native evidence. |
| General components of 2026-10-01 (search field, knob, chip, breadcrumb, reveal navigation, link, color picker, collapsible and accordion, multi-select, command palette, property grid, file browser) | The whole native suite passed on the branch that adds them (2026-10-01), so existing native behavior did not regress; no native check or hand check exercises the new components themselves yet. |
| Tool window floating frames and own native windows (Layout › Tool windows: float, drag the header and the corner grip, open in a native window and close it back to the stripe, dock from the options menu) | Steps of the gallery interaction check since 2026-10-05; window creation and closing were the real host's. |
| Gallery interaction check (`pert-ui-gallery::interaction_check` and its CPU twin) | Passed in every full native run from 2026-10-02 to 2026-11-11 (39 steps). On 2026-11-12 (0.3.108, where built-in widgets record `DrawShape`) the CPU twin passed its 39 steps and the GPU check first failed with a clock error, as it did at 0.3.107 the same day: five steps clicked through `testing::Driver`, which advances the runtime's clock one test frame per action, and a window loop that came back sooner than that had its real-time flush refused. The steps now click without moving the clock, and the GPU check passed its 39 steps in three runs and the CPU twin in one, each run by itself; the rest of that day's native run passed, the GPU readback and parity checks included. The steps are listed in `apps/gallery/src/checks/interaction/steps.rs`. Input enters at the runtime's entry points, so it is not evidence for the adapter's OS event translation. |
| Software presentation (`App::software_rendering`): capture, resize, minimize/restore, input, recovery, floating windows, detach/redock and settled idle | Passed 2026-10-05 with softbuffer over Wayland shared memory and no GPU device created. The maintainer then checked the `--cpu` gallery by hand: real pointer, keyboard and text input, the clipboard, and display scales from 75 % to 200 %. |
| `desktop-cpu` build (no wgpu) | Passed 2026-10-18: each ignored window check of `pert-ui` built with `--no-default-features --features desktop-cpu` ran in its own process (startup, resize and idle, capture, drag, three software surfaces with redock). The pacing check needs `gpu`; CPU frames have no interactive budget. The native runner builds only the default configuration. |
| Native window retitle (`PresentationAction::Retitle`) | Passed 2026-10-07 in GPU and software presentation as a step of the three-surface checks. winit cannot read a title back on X11 or Wayland, so the shown title bar is not asserted. |
| Native close request with a focused draft (`a_native_close_request_saves_the_focused_draft_before_the_policy`) | Passed since 2026-10-23: `WindowEvent::CloseRequested` for the real main window, delivered through the runner's event handler, saves the draft before `App::on_close`, and focus returns after `KeepOpen`. No close button is pressed. |
| Application state from the initializer, kept behind the native runner's erased owner | Passed 2026-10-28: the window, three-surface and close-request checks read `on_error`, `on_window_error` and `on_close` state, and the probes that overlap on purpose fail on an unexpected overlap. |
| Hand checks at 37a8c9e and 83da271, 2026-10-28 | Passed by the maintainer: partial terminal progress fills (Controls › Progress); rows that shrink and wrap and a narrowed Progress cell; sortable table titles, a partly cut title and its grip, and the Note editor at all three densities; `diagram_editor --window` closing with a moved node and with a refused Height draft (Cancel keeps it, Escape then closes); Revert of a refused draft in the gallery's sign-in form. |
| Round 3 repairs (0.3.92 to 0.3.94): parked menu ownership, MultiSelect press focus and Escape, empty-raster bounds and the wrapped caret | Selected GPU and CPU gallery interaction checks and the text-mode probe passed 2026-10-29. Runtime-injected input only; no OS-adapter or hand claim. |
| Hand checks at 9655e56 (0.3.101), 2026-11-05 | Passed by the maintainer, GPU presentation: one centered label after renaming a node in `diagram_editor --window`; a tool window described with `ToolWindowMode::Window` opens in its own native window at start, and disabled `Select` and `MultiSelect` anchors match a disabled `Button` (a temporary program outside the repository, since no shipped application has either); the `diagram_editor`, `log_explorer --lines 10000` and `inventory` windows' main tasks, including double-click and F2 cell editing and Tab between editable cells; `SelectableText` selection copied into another application. IME composition into a cell editor was **not run** ([follow-ups](../plans/follow-ups.md)). |
| Large documents in the gallery | Passed 2026-12-13 on Fedora 45, GNOME/Wayland, with GPU and CPU rendering. The real gallery window exercised preedit across paragraphs, commit, undo, Page Down in a document over 1 MiB, and selection with drag autoscroll. Events entered at the runtime's native input methods. System IME, HiDPI marker rendering and Windows and macOS remain unverified. |
| Minimize during a gallery probe (NATIVE-04) | **Failed** 2026-11-05: a window minimized with Super+H is never reported hidden. The GPU interaction check failed on an unrelated step, the CPU one timed out and `workspace_restart` passed unaware. winit 0.30.13 delivers no `WindowEvent::Occluded` on Wayland, and the surface did not report `Frame::Occluded`. Since 0.3.122 the probes' and the runner's documentation state this limit: a Wayland run is evidence only when its windows stayed on screen. Since 0.3.152 a probe whose window stops painting frames reports an interruption (a step's frame deadline, or a watchdog thread), and a failed interaction step counts only once the window painted on. **Passed by hand** 2026-12-08 (Fedora 45, GNOME/Wayland, Intel UHD Graphics 770) for both interaction checks: minimized with Super+H, each ended with `Interaction interrupted: no frame was painted for 10 s`; a first hand run had still ended the GPU check on an unrelated step, which the held step failure repairs. Untouched, the three gallery checks pass. The restart check, minimized the same way as its window appeared, ended with `Native restart interrupted: no frame was painted for 2 s`. |
| CPU/GPU parity (`pert-ui-wgpu::tests::native_cpu_gpu_parity`) | Passed: the exact tier matched byte for byte and the tolerance tier differed by at most one per channel. No other adapter, and no CI software-driver comparison, has run. Passed again 2026-11-19 on Fedora 45, GNOME/Wayland, Intel UHD Graphics 770, Vulkan, with 0.3.122 and vector fill fixtures whose bounds lie within a GPU's subpixel precision of pixel centers, at scales 1, 1.25 and 2: at most one per channel. With the fill grid anchored at the geometry's bounds, as before 0.3.122, the same fixture differed by 194 at scale 1. Passed 2026-12-23 on Fedora 45, kernel 7.3.9-300.fc45.x86_64, Intel UHD Graphics 770, Vulkan, with 0.3.198 and a fixture for paint so faint that a layer stores its alpha as zero; before the shader fix it differed by 6. |
| Analytic shape parity (the shape fixtures of the same check) | Passed 2026-11-11, run by itself: over rounded and cut corners, borders, arcs, triangles and clips at sub-pixel phases and scales 1, 1.25 and 2, and geometry up to 65 000 pixels from its span, decided pixels kept their tier and edge pixels differed by at most one per channel, which set the edge tier. The gallery's GPU interaction check passed the same day (39 steps); built-in widgets do not record `DrawShape` yet, so it is evidence that the pipeline's presence disturbs nothing, not for shapes on screen. No other adapter has run. |
| Gradient parity (the gradient fixtures of the same check) | Passed 2026-12-08 on Fedora 45, kernel 7.3.8-300.fc45.x86_64, GNOME/Wayland, Intel UHD Graphics 770, Mesa 26.2.8, Vulkan, with 0.3.152: linear and radial gradients whose first stop is a hard stop, with pad, repeat and reflect spreads at scales 1, 1.25, 1.5 and 2, stayed within the check's tolerance. Before the shared tie rule of 0.3.152 the same fixtures differed by 255 where a pixel center lay exactly on the stop. The 64×64 gradient cases fall below the CPU cache threshold. On 2026-12-22 the suite also rendered a 256×160 frame with a rounded diagonal panel twice on the same CPU renderer at scale 1.25, changing the background. Both frames differed from the GPU by at most one step per channel on Fedora 45, kernel 7.3.9-300.fc45.x86_64, Intel UHD Graphics 770, Vulkan. No other adapter has run. |
| Stroke parity (the stroke fixtures of the same check) | Passed 2026-11-13 on Fedora 45, GNOME/Wayland, Intel UHD Graphics 770, Mesa 26.2.6, Vulkan: over the three joins and caps, open and closed paths, short segments, a reversal, a point, widths from a quarter pixel to twelve, a miter limit of eight, a translucent stroke, geometry a million pixels away, an ellipse, an open cubic and quadratic path (since 0.3.117) and a clip that cuts segments, at scales 1, 1.25 and 2, decided pixels stayed within one step and edge pixels differed by at most one per channel, two where two strokes' edges overlap. Passed again 2026-11-16 on the same system with Rust 1.100.0 and fixtures added for strokes under a view transform at factors 3.5 and 12 and for miters 12 000 to 24 000 pixels long under a miter limit of 8 000: no decided pixel differed, edge pixels by at most one. Passed again later that day with 0.3.121, where the same check also draws each stroke fixture's `DisplayList::rasterized` masks on the GPU against the CPU renderer's own strokes: the largest difference was 0.0095 in linear light, within the masks' eight-bit rounding and placement plus the frames' encoding to bytes. No other adapter has run. |
| Analytic box-shadow parity (the shadow fixtures of the same check) and built-in surface shadows | Passed 2026-12-07 on Fedora 45, kernel 7.3.6-300.fc45.x86_64, GNOME/Wayland, Intel UHD Graphics 770, Vulkan: the non-overlapping shadow corpus (blurred rounded, asymmetric cut + negative spread, overlapping diagonal corners under clip, zero-blur positive spread using `PreparedShape::PARITY_MARGIN`, and white glow exercising the `solid_box` split path) at scales 1, 1.25 and 2 stayed within one 8-bit channel (0 on zero-blur 100%, 1 across all blurred and edge pixels). The gallery's GPU interaction check (`pert-ui-gallery --interaction-check`) passed the same day with default shadows enabled on popovers, dialogs, menus, selects, quick picks, toasts and floating tool windows, and CPU captures of the dark gallery showcase and a light-theme 2× dialog were inspected visually. Release-mode CPU shadow timing (`pert-ui-cpu::tests::cpu_shadow_timing_probe`, 1280×800 at scale 2): a 440×260 dialog (`blur_radius = 24`) added 17.5 ms median over a 1.5 ms unshadowed frame, and a 240×180 popover (`blur_radius = 12`) added 6.1 ms over 1.4 ms. **Missing evidence:** the J1 resize multi-run probe re-check for `inherited_clip`, before/after GPU timing on shadow and non-shadow workloads, other GPU adapters, and Windows and macOS native runs. |
| Inner shape shadows | On 2026-12-15, Linux Vulkan, Intel UHD Graphics 770, `native_cpu_gpu_parity` passed the rounded and cut inner rims with offset, spread, opacity and clipping at 100%, 125% and 200%. The largest difference was one 8-bit channel step. Windows and macOS remain unverified. |
| Coverage-shadow parity (the text, path and mask caster fixtures of the same check) | Passed 2026-12-11 on Fedora 45, kernel 7.3.8-300.fc45.x86_64, GNOME/Wayland, Intel UHD Graphics 770, Vulkan (`cargo test -p pert-ui-wgpu native_cpu_gpu_parity -- --ignored`): a heading's glow, a stroked polyline's soft offset shadow, a gradient mask's shrunk shadow and (since 0.3.165, rerun the same day) an unblurred outline around a disc mask, at scales 1 and 1.5, stayed within one 8-bit channel, and within one step per mask where a mask is drawn over a shadow (2 at 100%, 1 at 150%). Rerun 2026-12-13 on Fedora 45 GNOME/Wayland, Intel UHD Graphics 770, Vulkan, with square-root encoded blur masks and `UNRESTRICTED_BYTES_PER_ROW` enabled. The shadow fixtures differed by at most one per channel at both scales, including overlapping masks. The gradient mask fixtures including squared coverage also stayed within one. **Missing evidence:** other GPU adapters, Windows and macOS. |
| Embedded `SceneShared`/`SceneRenderer`, sub-viewport `TargetSpec`, `DrawExternalTexture` CPU/GPU parity, and `wgpu` 30 (`v30`) | Passed 2026-12-25 on Fedora 45 Workstation, kernel 7.3.10-300.fc45.x86_64, GNOME Shell 51.2 on Wayland, Intel UHD Graphics 770 (ADL-S GT1), Mesa 26.3.2, Vulkan, rustc 1.101.0: `native_scene_renderer_sub_viewport_and_shared_targets` (sub-viewport origin, scissored local clear, `TargetLoad::Load` preservation, shared texture pool across two targets) and `native_external_texture_gpu_lifecycle_and_cpu_parity` (premultiplied and opaque external textures, mip-0 sampling parity, clip/alpha/quarter-turn/nearest/linear CPU parity, replacement and removal) passed on `wgpu` 31.0.1, and `native_external_texture_gpu_lifecycle_and_cpu_parity` also passed on `wgpu` 30.0.2 (`v30`). **Missing evidence:** other GPU adapters, Windows (DX12) and macOS (Metal). |
| Text rendering (`skrifa` autohinting, `PhaseLine` X-phase + whole-pixel Y default, `MaskBlend::Text`) | Passed 2026-12-07 on Fedora 45, kernel 7.3.6-300.fc45.x86_64, GNOME/Wayland, Intel UHD Graphics 770, Vulkan: `pert-ui-wgpu::tests::native_cpu_gpu_parity` passed across `text`, `text phase line` (75%, 90%, 100%, 125%) and `phase inline icon` (75%, 90%, 125%) with at most one 8-bit channel difference between `text_masks.wgsl` and `pert-ui-cpu`. Before/after dark-theme CPU captures at 100% and 125% scale were inspected visually. **Missing evidence:** other GPU adapters, native gallery hand-check on Windows and macOS, and light-theme GPU capture. |
| Capture read-back without row padding and `skrifa` `ScalerFont` hinting (0.3.157) | Passed 2026-12-10 on Fedora 45, kernel 7.3.8-300.fc45.x86_64, GNOME/Wayland, Intel UHD Graphics 770, Mesa 26.2.8, Vulkan (which offers `UNRESTRICTED_BYTES_PER_ROW`): `native_cpu_gpu_parity`, `native_gpu_pixel_readback`, `native_text_rendering_probe` and both `capture_smoke` checks. The parity check's 37×17 capture, whose rows are not a multiple of 256 bytes, matched the CPU renderer exactly; it prints whether the feature was enabled. Headless, the new rasterizer drew all printable ASCII of both bundled fonts at ten sizes, three subpixel offsets and a variable location byte for byte as the previous one did. **Missing evidence:** the padded path on an adapter without the feature (DX12 without `UnrestrictedBufferTextureCopyPitchSupported`), and Windows and macOS. |
| Tool windows repairs hand check (Menus, windows & feedback › Tool windows) | Checked by hand 2026-12-08 by the maintainer on Fedora 45 GNOME/Wayland: stripe button hover tooltips (hidden when names are shown), hide-button tooltip, overlay resize border and focus-leave dismissal, group-split divider between two expanded panels on one edge, stripe context menu and orientation-aware Move submenu (absent on empty stripe space), cascaded rounded floating frames with title hover, grip hover/resize and hide, and Escape left unhandled in a tool window's own native window. The check caught a bug under the page's bound Locked switch: a context menu whose rows were all dynamically disabled stayed unfocused and closed on the first pointer move (`FocusLeft`); repaired by keeping open menus focusable (`OptionList::focusable`) and covered by headless regression tests. Windows and macOS stay open under NATIVE-03. |

Run `cargo run --locked -p pert-ui-native-checks` on an unlocked desktop session
with a hardware GPU to exercise the opt-in native suite. Besides the libtest
checks and the workspace restart, the suite runs the gallery's interaction
check (`pert-ui-gallery --interaction-check`): it opens the real gallery
window and drives named targets on its pages one step at a time, waiting for a
frame after each action and for one step interval so debounces elapse in real
time, then checks what the page shows, fails on an error or a validation issue,
and ends by requiring that nothing stays scheduled. Its input enters at the
runtime's native entry points the `App` calls (`command_key_input`,
`pointer_input`, `text_input`), not as window-system events, so it is evidence
for the components' behavior in a native window and frame, not for the
adapter's translation of OS events, which the drag smoke and the input probe
cover. The steps it covers are listed in
`apps/gallery/src/checks/interaction/steps.rs`; its passing run is evidence for those
steps on that platform only. Run the gallery for
manual interaction and inspect its current pages through
[apps/gallery/README.md](../apps/gallery/README.md). Record OS patch, desktop,
adapter, driver, scale and which checks actually ran. The open native-evidence
items are tracked in [TODO.md](../TODO.md).

For the content search step, compare the focused component, picker status
and target visibility before Enter and after the frame. On Wayland, capture
keyboard focus transitions in the same stream. Filter the protocol trace
before saving it, since other events can include input.

```bash
set -o pipefail
WAYLAND_DEBUG=client target/debug/pert-ui-gallery --cpu --interaction-check 2>&1 |
  grep -E 'wl_keyboard[#@][0-9]+\.(enter|leave)|Gallery search|interaction check failed|Native interactions'
```

On 2026-12-13 on Fedora 45 GNOME/Wayland the GPU run retained keyboard
focus through the jump. The picker closed, the previously hidden target
appeared and focus moved from `search` to `output-level`. Two CPU runs
lost keyboard focus during the earlier password step and failed there.
Two CPU runs on an isolated Mutter 51.2 Wayland display with a virtual
monitor passed with the same search transition. These runs did not
reproduce or establish the cause of the earlier missing focus after Enter.

The native runner starts each ignored GUI/GPU check in its own process because
the window event loop cannot be recreated within one test process. `--list`
shows the checks, name fragments select them, `--skip-clipboard` leaves the
session clipboard alone, and `--timeout SECONDS` bounds each process. A check
that times out is reported as such. On macOS, window tests hosted by libtest
are unsupported because the event loop must be on the process main thread;
the standalone probe below runs on that thread. Do not record an unsupported
check as passed.

For a diagnostic two-window input trace, run:

```sh
cargo run --locked -p pert-ui-native-checks --bin pert-ui-focus-probe -- focus-probe.log 60
```

The log file must not already exist; the optional duration is 1–600 seconds.
Exercise focus transfer with held keys, modifiers, repeats, text composition,
minimize/restore and scale changes. Archive the log with OS/compositor,
hardware/driver, keyboard layout, IME, scale, actions performed and resolved
window dependency version. A successful probe exit means recording finished,
not that an input contract passed.

## Rendering checks

### Thin outlines at fractional zoom

A 75% scale regression renders a one-logical-pixel rounded outline at a
fractional origin and checks a pixel on each straight side. The CPU oracle and
the native CPU/GPU parity case passed on Fedora 44 Wayland with Intel UHD
Graphics 770 (Vulkan); the parity case differed by at most one 8-bit channel.
This checks stroke visibility and backend agreement for that fixture, not every
control geometry or zoom phase.

### Strokes covered by the renderer

`PreparedStroke` is tested in `pert-ui-runtime` without a renderer:
hand-computed distances for caps, joins, reversals and points; continuity
across every region boundary, sampled over random paths with long segments;
the tile lists' smallest distance against every segment's; no coverage beyond the span for miters
over a thousand widths long; clipping, geometry a million pixels away and
the refusals; and the covered region against the pieces the mask coverage is
built from, at equal axis scales. End points 1e20 pixels away, the last
pixels of a frame as large as a `u32` holds and unequal axis scales have a
test each. The CPU renderer's oracle checks a stroke's pixels, and that a
stroke it cannot prepare is a typed error after which the renderer stays
usable; that the refusal precedes every pixel is read from the code, not
tested. The two discontinuities the reference keeps (a
capped segment shorter than a pixel, and a joined end line on the inner side
of a turn whose next segment is too short to cover it) are not tested as
continuous. A circle's distance is checked against the exact ring's within
the flattening tolerance at four scales, and an open cubic for its caps and
continuity across its chords. The wgpu renderer's stroke parity with this reference is the
native parity check's stroke corpus, recorded in the table of native checks
above; its encoding, placement in coverage pages, budgets and retention
have tests that need no GPU.

### Text rendering modes

`PhaseLine` is the default mode, combining quarter-pixel horizontal phasing (4
phases) with whole-physical-pixel vertical baseline snapping; `LineMask`
reuses one prepared mask per run while also snapping vertical baselines to whole
physical pixels. The gallery switches live widget text between `LineMask` and
`PhaseLine`. Headless tests cover switching, one mask command per text run,
vertical ink alignment at 75%, 90%, 100%, 125% and 150% zoom, and repaint during
fractional scrolling. A rich-text pixel test checks four inline icons across x/y
quarter-pixel positions at those zoom levels, comparing absolute ink positions
and icon-to-text alignment with `LineMask`. A retention test checks that
whole-pixel scrolling reuses local drawing commands while fractional scrolling
repaints them. A boundary test checks the longest repeated-glyph line admitted
by `LineMask` at a fractional origin. Native CPU/GPU parity checks cover the
phase mode at 75%, 90%, 100% and 125%, including inline icons at fractional
positions and 75%, 90% and 125% zoom. On Fedora 44 Wayland with Intel UHD Graphics 770
(Vulkan), the new icon cases passed with at most one 8-bit channel difference.
A native probe can capture moving and scrolling text and report
input/preparation, CPU rendering and GPU offscreen rendering plus readback:

```sh
PERT_UI_TEXT_MODE_REPORT_DIR=/tmp/pert-ui-text-modes cargo test --locked --release -p pert-ui-wgpu native_text_rendering_probe -- --ignored --nocapture
```

The timing table and 16-phase cache numbers below are historical baseline
measurements from the earlier two-axis (16-phase) `PhaseLine` prototype before
vertical baseline snapping reduced normal painting to 4 horizontal phases and
LRU cache eviction replaced FIFO eviction. On Fedora 44 Wayland, Intel Core i9-12900 and UHD Graphics 770 (Vulkan),
three release runs of 20 visible rows over 32 quarter-pixel scroll steps gave
these ranges of run medians:

| Mode | Mask commands | Input + preparation | CPU render | GPU + readback |
|---|---:|---:|---:|---:|
| LineMask | 20 | 55–73 µs | 3500–6635 µs | 1910–2789 µs |
| PhaseLine | 20 | 79–102 µs | 3067–5345 µs | 1979–2409 µs |

These are local comparisons, not frame-time guarantees or pure GPU draw times.
Both modes carried 111260 scene mask bytes in this fixture. `PhaseLine` keeps
separate glyph and run caches, each admitting up to 16 MiB of coverage data;
cache keys and retained scenes add memory beyond those budgets. The original
text cache separately admits up to 16 MiB. PhaseLine was chosen over per-glyph
drawing because visual quality appeared similar while the per-glyph mode made
603 commands versus 20 and took more preparation and GPU plus readback time
in the earlier comparison. That discarded mode used smaller scene masks and
was faster on CPU in one run, so software rendering and upload volume remain
tradeoffs to measure on target workloads. The user reported sharper phase text;
this does not establish a visual improvement for every font, scale or display.

An opt-in release-profile cache probe prepares 20, 60 and 100 unique lines at
75%, 90% and 125% scale, then repeats four vertical or all sixteen two-axis
quarter-pixel phases. It times only phase-mask lookup/composition, including
probe bookkeeping, and reports cache hits, evictions and retained coverage:

```sh
cargo test --locked --release -p pert-ui-runtime --lib phase_cache_scroll_profile -- --ignored --nocapture
```

With the former 128-entry line limit, the 60- and 100-row vertical cases and
even the 20-row two-axis case had zero hits after the first phase cycle. The
100-row vertical cases took 1.6–2.7 ms per frame in one release run. Raising
the internal entry limit to 2048 while retaining the 16 MiB coverage limit
gave full hits and no evictions in all these warmed cases. Across two later
runs, the 100-row frames took 0.14–0.15 ms median. At 100 rows, retained line
coverage was 1.4–3.7 MiB for vertical motion and 5.4–14.9 MiB across both
axes; glyph coverage stayed below 50 KiB. A regular regression test preserves
reuse for 60 rows over four vertical phases. The timings are local CPU
comparisons, not whole-frame or GPU measurements. The coverage figures exclude
cache keys, metadata, prepared text and scene ownership, and longer text can
still exhaust the byte budget.

## Presentation workload

The gallery includes a mixed static/live workload: unchanged controls stay
mounted beside a changing meter and trace. It measures component work, layout,
text preparation, scene composition and presentation separately. Clipping
reduced composition work in the tested scene; the remaining full scene-order
walk and full render pass are known costs. Those local measurements motivate
future renderer work but do not establish a cross-platform performance target.
Reproduce the headless path with
`cargo run --locked -p pert-ui-gallery -- --headless`; native timing requires a
real display and recorded hardware environment.

The opt-in `pert-ui-wgpu::tests::native_damage_area_probe` compares renderer
candidates on a hardware GPU. It paints a retained grid component and a
separately identified changing component, then checks that the grid's paint
callback ran only once. It times the existing offscreen full, scissored and
retained-grid-copy fixtures. It also compares a direct full surface pass with a
test-only persistent target: redraw the known changed rectangle there and copy
the whole target to the surface in **one submission**. Both surface paths wait
for GPU completion. Acquisition calls are timed separately; the completion
wait can still include surface-image or compositor synchronization. Present
calls and pixel readback are outside the samples. Measurement order alternates
independently of trace color. The surface must support `COPY_DST`, or the test
reports that capability is unavailable. Run it on an unlocked desktop session
with:

```sh
cargo test --locked --release -p pert-ui-wgpu native_damage_area_probe -- --ignored --nocapture
```

A local release run on 2026-09-29 used Fedora 44 GNOME 50.5/Wayland, kernel
7.2.7-200.fc44.x86_64, Intel UHD Graphics 770 and Mesa Vulkan 26.2.3. Across
120 measured frames with the earlier offscreen-only probe, scene composition
took 3.9 ms and renderer preparation 10.4 ms. The complete passes took
104.0 ms, scissored passes 30.4 ms and the retained-grid copy plus changed
drawing 67.0 ms. These are totals for this workload and device, not pass/fail
thresholds. The test checked both changing
colors and full-frame pixel equality for each candidate.

The retained-grid fixture models a layer associated with the grid's `WidgetId`;
it does not implement layer tracking. Today, `WidgetId` identifies a retained
component in the runtime, but `DisplayList` commands carry neither their owner
nor a layer identity or revision. A real layered path would need a stable owned
render identity tied to the component incarnation, ordered layer composition,
and invalidation for movement, clipping, resize, theme changes and removal. A
grid and a changing line trace could then occupy distinct layers even when they
overlap. The probe's full-texture copy is one possible composition cost, not a
prediction for every layered design. Scene composition and renderer preparation
are reported separately from the candidate passes. The CPU plus GPU completion
times are local measurements, not GPU timestamps or cross-platform results.
The fixture has an opaque grid background and a translucent trace. After timed
frames, it compares retained-target pixels when the trace moves, shrinks,
disappears and reappears, using explicitly supplied old/new damage rectangles.
This checks the fixture's pixel behavior. It also checks a full redraw on theme
change followed by a partial trace update. A separate bare scene checks that a
scissored load pass differs from a full pass for both opaque and translucent
backgrounds when no fill restores the scene clear color. These are fixture
checks, not general damage detection or scene ownership. Clipping, surface recovery and
automatic fallback remain unverified.

An earlier local-only experiment tried public scene ownership metadata and an
incremental renderer. Its results did not establish the proposed 15% gain,
and its source is not part of this branch. The retained-grid fixture in this
branch has an extra offscreen submission and wait; its cost cannot establish
performance of a different component-layer compositor.

Five release runs of the final fixture on the same Fedora/Vulkan GPU on
2026-09-30 passed retained-target pixel checks; the actual presented surface
was not read back. Both paths used a surface configured with `COPY_DST`, unlike
the production full pass, so this is not a direct production-baseline
comparison. All five reported FIFO presentation, `Auto` alpha mode,
`COPY_DST | RENDER_ATTACHMENT` usage, a two-frame latency setting and scale 1;
the probe would reject a suboptimal acquisition.
Its p95 diagnostic time (scene composition, renderer preparation and one surface
submission through GPU completion) ranged 1.187–2.121 ms for direct full
rendering and 1.127–1.994 ms for damage plus surface copy. Per-run medians
ranged 0.894–1.089 ms and 0.824–1.033 ms respectively. Median surface
acquisition took 7.98–8.69 ms and 8.00–8.48 ms respectively. The overlapping
ranges do not establish a gain under the plan's promotion criterion. The
diagnostic wait blocks the UI thread and can include surface synchronization;
these numbers do not isolate GPU work or measure normal frame pacing. Refresh
rate, missed deadlines and the other native platforms remain unmeasured.

### Scene pass shares on the GPU

The opt-in `pert-ui-wgpu::tests::native_pass_timing_probe` times the scene
pass alone with GPU timestamp queries, by kind of batch and with the batches
grouped by kind, for a zoom view of cards built from the built-in controls. It needs an adapter with timestamp
queries, which the renderer requests in its tests only, and sets no timing
threshold:

```sh
cargo test --locked -p pert-ui-wgpu native_pass_timing_probe -- --ignored --nocapture
```

Its recorded runs (Fedora 45, GNOME/Wayland, Intel UHD Graphics 770,
Vulkan, 2026-12-08) and what they say about the cards workload are in
`plans/rendering/render05-probe/README.md`.

### Real-time content cost

The opt-in `pert-ui-wgpu::tests::native_realtime_workload_probe` measures what
content that changes on every frame costs each renderer phase. It draws a
changing signal as minimum/maximum rectangles per column (the technique of the
built-in `Trace`), as a stroked antialiased polyline and as a scrolled
heatmap `RasterImage`. Each frame is timed as update, scene composition, CPU vector
rasterization, vertex encoding plus resource upload, and one full offscreen
pass through GPU completion. Presentation is not measured. The probe checks
that every frame produces a new scene and that the first and last frames differ
in pixels; it sets no timing threshold. Run it on an unlocked desktop session
with:

```sh
cargo test --locked --release -p pert-ui-wgpu native_realtime_workload_probe -- --ignored --nocapture
```

Five release runs on 2026-09-30, on the Fedora 44 GNOME/Wayland, Intel UHD
Graphics 770 and Mesa Vulkan 26.2.3 environment above, at 960×640 and scale 1
with an 800×400 plot and the direct stroke coverage of 0.2.27, gave these
per-frame medians (ranges across runs):

| Workload | Rasterize | Prepare | GPU pass | Total |
|---|---|---|---|---|
| Columns, 4096 samples | 7–8 µs | 0.49–0.51 ms | 0.53–0.57 ms | 1.12–1.22 ms |
| Polyline, 800 points | 1.49–2.54 ms | 60–102 µs | 0.70–0.85 ms | 2.30–3.55 ms |
| Polyline, 4096 points | 2.26–3.85 ms | 55–105 µs | 0.80–0.87 ms | 3.31–5.06 ms |
| Waterfall, 512×256 | < 1 µs | 28–63 µs | 0.64–0.77 ms | 1.16–1.66 ms |

Before that coverage, a changing polyline was rasterized by scan conversion
and took 9.9–10.1 ms in total at 800 points and about 16.3 ms at 4096 points,
the whole 60 Hz frame period on this machine. Rebuilding the
content-identified waterfall image (sRGB premultiplication and content
hashing, inside composition) took 0.45–0.79 ms; creating and uploading its
texture was not a significant cost. These are local measurements on one
device, not cross-platform results or performance targets.

Rasterization times were bimodal across runs, each run landing near one of
the two ends of its range, which suggests which processor cores the test
thread ran on rather than a change in work; the probe does not pin threads.

Since 0.3.115 the wgpu renderer covers a polyline on the GPU from its
segment records, so the probe's rasterize phase is empty for it, its prepare
phase holds the stroke's preparation and record upload, and its GPU pass
includes the coverage pass. Five release runs of 0.3.118 on 2026-11-13
(Fedora 45, Mesa 26.2.6, the same adapter), alternating with five of
0.3.112, which drew the mask, each on a quiet machine; medians, and the
range of the totals:

| Workload | Version | Rasterize | Prepare | GPU pass | Total |
|---|---|---|---|---|---|
| Polyline, 800 points | 0.3.112 | 2.40 ms | 0.10 ms | 0.94 ms | 3.52 ms (3.40–3.53) |
| Polyline, 800 points | 0.3.118 | 1 µs | 0.16 ms | 0.99 ms | 1.22 ms (1.00–1.23) |
| Polyline, 4096 points | 0.3.112 | 4.40 ms | 0.07 ms | 0.86 ms | 5.56 ms (3.50–5.59) |
| Polyline, 4096 points | 0.3.118 | 1 µs | 0.30 ms | 1.27 ms | 1.78 ms (1.73–2.07) |

The baseline's rasterization is bimodal, as above. The raw output and the
CPU renderer's rows are in
`plans/rendering/stroke-probe/results/after/`.

An opt-in test, `stroke_phase_profile`, split the CPU cost of one stroke
into flattening, outlining, scan conversion and direct coverage. It
attributed the earlier cost to scan conversion, which grew with the active
edges: a steep alternating trace kept about 1600 edges active per
sub-scanline and took about 50–60 ms, against about 10–13 ms for direct
coverage. It was removed with that stroke code in 0.3.121, when the
fallback's masks began sampling `PreparedStroke`.

### CPU rendering cost

`cargo run --release -p pert-ui-cpu --example gradient_cost` renders an
800×400 rounded panel under a moving 800-point trace. Animated gradients
change a stop on every frame. The timer covers the full CPU render and
reports the first frame separately. On Fedora 45, Core i9-12900, 2026-12-22,
five alternating runs pinned to one logical CPU gave these medians of the
15 subsequent frames per run. Both versions ran the extended example.
The baseline is e2373db6 with the original single-panel cache. Other builds
were running on the machine, so small differences may be noise.

| Workload | 1.25 baseline | 1.25 optimized | 1.5 baseline | 1.5 optimized |
|---|---:|---:|---:|---:|
| Horizontal | 1.23 ms | 0.97 ms | 1.44 ms | 1.23 ms |
| Horizontal, 4-point border | 3.96 ms | 1.05 ms | 5.64 ms | 1.30 ms |
| Horizontal, 40-point border | 25.36 ms | 1.03 ms | 39.19 ms | 1.25 ms |
| Horizontal, animated | 10.16 ms | 1.40 ms | 14.40 ms | 1.69 ms |
| Vertical, animated | 9.30 ms | 1.29 ms | 12.71 ms | 1.51 ms |
| Diagonal | 1.20 ms | 1.06 ms | 1.53 ms | 1.30 ms |
| Diagonal, animated | 83.75 ms | 24.50 ms | 113.98 ms | 37.94 ms |

The first horizontal frame at 1.25 scale includes threshold initialization
and took 4.04 ms with the optimization. The first diagonal frame at that
scale took 26.57 ms. Repeated static frames can skip most sampling.

Row sampling (0.3.193) speeds up padded opaque diagonal ramps that no earlier
frame provides. Repeated and reflected ones are still sampled by pixel. Nine
alternating runs of the same example on the same machine, 2026-12-23, gave
these medians against 0.3.192. The other workloads stayed within 3%.

| Workload | 1.25 before | 1.25 after | 1.5 before | 1.5 after |
|---|---:|---:|---:|---:|
| Diagonal, first frame | 23.4 ms | 5.3 ms | 33.3 ms | 7.5 ms |
| Diagonal, animated | 23.0 ms | 4.8 ms | 32.9 ms | 6.8 ms |

A temporary comparison rendered the gallery's pages at 1280×2400 and scale
1.25 with both samplers. All pages had identical pixels except Profiling,
which shows live timings. The first frame of Vectors went from 59 to 38 ms
and every frame of Welcome from 52 to 46 ms; most pages did not change.

CPU tests check byte rounding on both sides of every dithered threshold,
compare whole panels with clipped strips and verify actual reuse with
competing panels. The layer test checks frame-anchored dither across bands.

`cargo run --release -p pert-ui-cpu --example stroke_cost` strokes
polylines over an 800×400 plot and reports the median render time of the
frame less that of the frame without its strokes: with new points on every
frame, and for two scenes that do not change. On the same machine, pinned
to one core and quiet, on 2026-11-13, five runs of 0.3.118 alternating with
five of 0.3.112, which drew the strokes from masks; the runs agree within
2 %:

| Workload | Scale 1: masks | Scale 1: covered | Scale 2: masks | Scale 2: covered |
|---|---|---|---|---|
| Trace, 800 points | 5.4 ms | 0.6 ms | 19.9 ms | 1.3 ms |
| Trace, 4096 points | 7.2 ms | 2.1 ms | 23.1 ms | 3.6 ms |
| Noise, 800 points | 17.4 ms | 6.0 ms | 54.8 ms | 16.4 ms |
| Noise, 16 384 points | 248 ms | 75 ms | refused | 184 ms |
| Diagram, 60 edges | 49.2 ms | 1.9 ms | 194 ms | 5.2 ms |
| Trace, 800 points, unchanged | 4.7 ms | 0.6 ms | 18.5 ms | 1.3 ms |
| Ellipses, 60, unchanged | 4.5 ms | 1.1 ms | 16.8 ms | 2.8 ms |

For an unchanged scene the mask path has its coverage cached and pays for
drawing the masks; the covered path prepares and evaluates on every frame.

`cargo run --release -p pert-ui-cpu --example frame_cost` renders a grid of
translucent panels, mask rows and filtered images that scales with the window
and reports the median of seven renders. On Fedora 44 with a 12th Gen Intel
Core i9-12900, Rust 1.99.0 release build, single thread, on 2026-10-05 it
measured:

| Size | Commands | Median | Frame |
|---|---|---|---|
| 640×480 | 120 | 13 ms | 1.2 MiB |
| 1280×800 | 384 | 41 ms | 3.9 MiB |
| 1920×1080 | 792 | 83 ms | 7.9 MiB |
| 2560×1440 | 1440 | 144 ms | 14.1 MiB |
| 3840×2160 | 3168 | 322 ms | 31.6 MiB |

The whole run peaked at 50 MiB resident. A headless gallery screenshot of the
1280×800 window, including mounting and layout, took 0.09 s and peaked at
40 MiB. This is a reference interpreter for offline rendering and captures; no
interactive frame budget is claimed.

`cargo run --release -p pert-ui-extras --features plot --example live_cost`
renders live widgets of 888×192 with a new window of 512 samples on every
frame, less the same frame without them. On Fedora 45 with a Core i9-12900,
2026-12-26, version 0.3.219, pinned to one core, two runs of 61 frames gave
these medians, the higher of the two. Other builds were running on the machine.

| Widget | Scale 1 | Scale 2 |
|---|---:|---:|
| `Trace` | 0.03 ms | 0.04 ms |
| with a gradient | 0.5 ms | 0.8 ms |
| with a line | 0.4 ms | 0.9 ms |
| with a line and a fill | 5.0 ms | 21 ms |
| with a line, a fill and a gradient | 6.1 ms | 22 ms |
| `Gauge` as a dial | 0.3 ms | 1.3 ms |
| as a dial with a gradient | 1.6 ms | 7.1 ms |

A fill's cost follows its area in physical pixels. Recording took at most
0.14 ms. The GPU renderer has not been measured with these.

The same example inspects a `Plot` of eight series. With 100 000 samples each
the first inspection of new data takes 2.1 ms and a repeated one 0.02 ms,
against 0.008 and 0.005 ms with two samples each. A content search, which
inspects components too, takes 0.02 against 0.005 ms, and an update that moves
the cursor 0.004 against 0.001 ms.

### Cost of the origins of a scene

`cargo test --release -p pert-ui --test controls -- --ignored --nocapture
attribution_cost` composes 250 boxes with a button and a slider each: 1,500
commands from 1,001 components, no two neighbors alike. On Fedora 45 with a Core
i9-12900, 2027-01-01, version 0.4.4, pinned to one core with other programs
running, the calmest of several runs gave these medians:

| Scene | `paint` | `paint_attributed` |
|---|---:|---:|
| Nothing changed | 0.32 ms | 0.41 ms |
| All 250 sliders moved | 0.39 ms | 0.59 ms |

The second row includes recording the sliders again and asking each for its role.
The same scene painted with `paint` alone was compared with version 0.4.3, which
records no origins, in 25 alternating runs each. The fastest took 0.312 against
0.308 ms without changes and 0.391 against 0.376 ms with moved sliders. The runs
of one version differed by more than that, so this shows neither a cost nor its
absence. Only composition was timed, without layout or a renderer.

### Desktop build configurations

On 2026-10-18 a small notes application (menu bar, list, text editor, a
background save and a CPU-rendered capture example; a session-local program,
not in the repository) was built against pert-ui at commit `ace22d0` from an
empty target directory with `cargo build --release`, the default release
profile of a standalone package, in each desktop configuration: `pert-ui` with
`features = ["cpu"]`, and with `default-features = false, features =
["desktop-cpu"]`. The machine was a 12th Gen Intel Core i9-12900 (24 hardware
threads) on Fedora 44 with Rust 1.99.0. "Stripped" is `strip -o` of the release
binary; build time is wall-clock time of the build command:

| Configuration | Packages in the normal dependency tree of `pert-ui` | Clean release build | Binary | Stripped |
|---|---|---|---|---|
| `desktop` (with `cpu`) | 210 | 32 s | 25.2 MiB | 20.3 MiB |
| `desktop-cpu` | 170 | 34 s | 19.0 MiB | 15.6 MiB |

`desktop-cpu` leaves wgpu and its graphics stack out, which made the program
about a quarter smaller. It did not shorten the build on this machine, where
wgpu compiles in parallel with the rest; a build with fewer threads was not
measured. Package counts are from `cargo tree -e normal` for `pert-ui` alone.

## Example applications

The headless sessions of the applications in `examples/` run in the workspace
gate; what each session drives is in its source. Local release-profile measurements on Fedora
44 x86_64 (24 threads):

- `log-explorer` over 50 000 generated lines (0.3.31): loading about 36 ms, a
  wheel step 4.13 ms, sorting 25 ms, content search 7 ms and an inspection
  snapshot from another thread 3 ms, with at most about 600 components
  mounted. Debug-profile development validation reported no unbounded
  collection.
- `inventory` over 10 000 and 100 000 generated items (0.3.44): 752 mounted
  components at both sizes; Enter opened an editor in about 2 ms, a save took
  5 to 9 ms, and a save that re-sorts 100 000 rows and moves the edit about
  66 ms.

On 2026-10-20 (0.3.51), with temporary instrumentation that is not kept, the
`log-explorer` wheel step was split; each value is the median of three runs:

| Lines | Wheel step | Text preparation | Shapings | Shaping | Rasterizations | Rasterization |
|---|---|---|---|---|---|---|
| 50 000 | 4.28 ms | 2.12 ms | 49.4 | 0.92 ms | 19.9 | 0.96 ms |
| 200 000 | 4.28 ms | 2.12 ms | 49.3 | 0.92 ms | 19.8 | 0.96 ms |

Every step prepares the newly mounted rows' cells, so neither the layout
cache nor raster reuse answered any of them. The step does not grow with the
log's length, since only the mounted rows prepare text.

## Usability studies

Three rounds of blind tests had AI testers (Claude Code and Codex CLI) build
small applications from the packaged documentation in a sandbox with no
network beyond the model hosts and no access to the repository: round 1 on
2026-10-21 against 0.3.52, round 2 on 2026-10-27 against 0.3.75, and round 3
against a frozen 0.3.88, closed on 2026-10-29 after its repairs through
0.3.94. Every run finished well inside its 90-minute budget with its
acceptance met or partly met, and each round's findings were repaired before
the next. With two testers and one run per task, the evidence is
exploratory: the times and counts describe how each tester worked, not a
usability score. The harness is described in
[plans/usability/README.md](../plans/usability/README.md); the run records
are in Git history.

## Structural searches

`ast-grep` is verified locally with version 0.51.1 (the same version pinned by
CI's `hygiene` job), installed through npm. Use the full command name, not the
`sg` alias, and single-quote patterns so the shell preserves metavariables:

```sh
ast-grep run --lang rust --pattern '$VALUE.unwrap()' --files-with-matches crates apps
```

`$VALUE` matches one syntax node and `$$$ARGS` zero or more; `--json=compact`
gives programmatic output and `--debug-query=ast` explains an ambiguous
pattern. Preview a rewrite with `--rewrite` before applying it with
`--update-all`, inspect the result and run the checks the code change needs.
AST matching is syntactic: it does not establish Rust type resolution,
macro-expanded behavior or safety. Introduce reusable `scan` rules with rule
tests only when a repeated check warrants them. `scripts/consistency-guard.sh`
(invoked via `scripts/gate.sh consistency` and CI's `hygiene` job) runs the
structural allowlist checks (`ControlBox` padding rules, `Painter::focus_ring`,
paired `ColorRole::OnButton`, and shared `Shadow` presets) against
`crates/scene/src`, `crates/runtime/src`,
`crates/widgets/src` and `crates/extras/src`. The same profile runs
`scripts/test-placement.py`, which rejects a `#[test]` under a `src` directory of
`crates/`, `apps/` or `examples/` unless its file is compiled for tests only.
Both require `ast-grep` and fail if it is absent;
an ad-hoc `rg` fallback does not satisfy the consistency gate.

## Default layout reference

Run `cargo test --locked -p pert-ui-gallery every_gallery_focus_target -- --ignored --nocapture`
for the extended focus sweep. It visits each page in both palettes and
checks the frame after focusing each available target from the mounted
tree. The snapshot bounds the work for dynamically generated lists.
The consistency gate also rejects explicit inner focus strokes in widgets,
extras, the gallery and examples.

Run `cargo test --locked -p pert-ui --no-default-features --features cpu,png --test features layout_reference`
on x86_64 Linux. The workspace tests also exercise this configuration.
The CPU reference uses bundled Noto at Standard density, dark palette and
unit scale. Repeated renders matched exactly, so compare decoded RGBA bytes
with zero tolerance. On failure inspect the printed temporary directory for
geometry and before/after PNGs. For equal dimensions, the difference PNG
marks changed pixels in red. Review both images at actual size, check theme
and density tests and explain any intentional difference in the change.
Only after visual review copy the accepted after image to
`crates/ui/tests/fixtures/default-layout.png` and rerun the test.
For the broader comparison run `bash plans/design-system/run.sh` then
`bash plans/design-system/review.sh` with ImageMagick and open
`target/design-audit/review.html`.

## Package and consumer checks

The headless job also builds, tests and documents `pert-ui-extras` alone
so that the gallery cannot supply desktop features through feature unification.
Test extras with defaults disabled, with `document` and with `document-serde`.
The last feature includes `document` and adds the optional direct Serde
dependency for `TextDocument`. Run Clippy and warning-free rustdoc for
both document configurations. The disabled module has an import rejection
doctest. Check `cargo tree --locked -p pert-ui-extras -e normal` with and
without each document feature for unwanted desktop
dependencies and check that the facade has no reverse edge to extras.

The matrix also checks `plot` alone and with each document configuration
in extras, with default features disabled. The disabled import doctest
checks that the plot module remains opt-in.

For each library package, inspect `cargo package --list`, verify packaging, and
run `cargo publish --dry-run` when its dependency versions are
registry-resolvable; never use `--no-verify` to claim success. Before the first
interdependent release, build an isolated consumer, or use a temporary
registry, from the extracted packages only, and distinguish that local proof
from a crates.io dry run. It compiles the documented examples and a custom
widget without workspace patches, sibling paths or private imports. Verify that
fonts, shaders, license files and README content are included where needed,
and that docs.rs can build without a display or GPU. Keep build scripts
deterministic, without build-time downloads or untracked generated files.
Publish dependencies in order only when authorized.

## Review and publication

The workspace has undergone a file-by-file API, invariant and boundary review.
The historical Git review record was removed before the first public prerelease;
a new review should inspect current code, generated rustdoc, examples, tests and
the governing contracts rather than treating an older sign-off as current
proof. High-risk changes need an independent fresh-context review before
merge or release. Missing reviewers or platforms are recorded as missing
evidence, not silently marked as passed.

Before a public release, verify packaged library contents, assets and
licenses, run documented examples and a custom widget as an isolated consumer,
and perform relevant native checks on the supported matrix. Preparing or
packaging the libraries does not publish them. Publication needs an explicit
instruction.

The component API review completed on 2026-10-05 with an individual
assessment and explicit API exceptions for every public component. Local
packaged-consumer checks, building documented examples from extracted
packages outside the checkout without workspace patches, have passed at
several releases; they are not a crates.io dry run. Core's crates.io publish
dry run passed at that review; the interdependent packages' dry runs need
registry-resolvable versions.
