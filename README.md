# pert-ui

![pert-ui logo](assets/brand/pert-ui-logo.svg)

**Build a capable desktop UI (with experimental WebAssembly browser support) without building the UI framework around it.**

> **Try it in your browser:** Launch the live WebAssembly showcase on
> [**pert-ui Pages**](https://pertyjons.github.io/pert-ui/) — switch directly
> between the [**Component gallery**](https://pertyjons.github.io/pert-ui/gallery/),
> [**Interval editor**](https://pertyjons.github.io/pert-ui/gallery/?app=interval-editor),
> [**Diagram editor**](https://pertyjons.github.io/pert-ui/gallery/?app=diagram-editor),
> [**Text editor**](https://pertyjons.github.io/pert-ui/gallery/?app=text-editor),
> [**Tone curve**](https://pertyjons.github.io/pert-ui/gallery/?app=tone-curve),
> [**Plot records**](https://pertyjons.github.io/pert-ui/gallery/?app=plot-records),
> [**Inventory table**](https://pertyjons.github.io/pert-ui/gallery/?app=inventory),
> [**Live mixer**](https://pertyjons.github.io/pert-ui/gallery/?app=live-mixer) and
> [**Log explorer**](https://pertyjons.github.io/pert-ui/gallery/?app=log-explorer)
> from the top bar (built from [`apps/web-gallery`](apps/web-gallery/) using
> WebGPU with automatic CPU fallback; preview locally with
> `./apps/web-gallery/build.sh`). See the [web guide](docs/web-guide.md) to
> build your own browser UI with `pert-ui-web`.

pert-ui is an opinionated Rust GUI library for dense, interactive applications.
Its default path brings windows, layout, text, controls, input and rendering
together. You provide the content and data; pert-ui handles presentation, retains
unchanged layout and drawing work, and lets an idle interface sleep.

For large documents, dials and vertical faders, add [pert-ui-extras](crates/pert-ui-extras/) alongside
the facade. Enable its `document` feature for the [standalone text editor](examples/text-editor/).
The base packages work independently of extras.

## What makes pert-ui stand out?

- **A complete default path:** Start building an interface without first choosing
  a renderer, wiring an event loop or managing repaint timers.
- **Updates driven by change:** Bindings invalidate the parts of the interface
  that depend on them. Unchanged widgets retain their layout, text and drawing data.
- **Workspace components built in:** Compose tabs, split panes, tool windows,
  floating in-view windows, adaptive forms and virtualized collections.
- **Clear ownership of state:** Signals and typed parameters distinguish local
  UI state and edits from application-owned data.
- **UI you can inspect and capture:** Use the public inspection contract and
  headless CPU rendering to examine the interface your application produces.

## Is pert-ui a good fit?

**Choose pert-ui** if you want cohesive defaults, retained updates and workspace
components in one Rust library — targeting native desktop or WebAssembly
browsers via [`pert-ui-web`](crates/pert-ui-web/) — while keeping application
logic and data under your control. Try the
[live web gallery](https://pertyjons.github.io/pert-ui/), explore the
[manual](docs/manual.md) and [web guide](docs/web-guide.md), or browse the
gallery screenshots below.

**Choose another toolkit** if you need a published, stable dependency today,
platform accessibility integration or X11 support. Native multi-window support
and WebAssembly/WebGPU browser presentation are experimental, and native/browser
behavior has not yet been verified across the full target matrix.

## Interactive web showcase

Every workspace example application and the component gallery run directly in
the browser on [**pert-ui Pages**](https://pertyjons.github.io/pert-ui/) via
WebAssembly + WebGPU (with automatic Canvas 2D CPU fallback). Use the **Example**
selector in the top bar or jump straight to an app:

| Application | Live browser demo | Native source |
|---|---|---|
| **Component gallery** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/) | [`apps/gallery`](apps/gallery/) |
| **Interval editor** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=interval-editor) | [`examples/interval-editor`](examples/interval-editor/) |
| **Diagram editor** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=diagram-editor) | [`examples/diagram-editor`](examples/diagram-editor/) |
| **Text editor** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=text-editor) | [`examples/text-editor`](examples/text-editor/) |
| **Tone curve** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=tone-curve) | [`examples/tone-curve`](examples/tone-curve/) |
| **Plot records** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=plot-records) | [`examples/plot-records`](examples/plot-records/) |
| **Inventory table** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=inventory) | [`examples/inventory`](examples/inventory/) |
| **Live mixer** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=live-mixer) | [`examples/live-mixer`](examples/live-mixer/) |
| **Log explorer** | [Open in browser](https://pertyjons.github.io/pert-ui/gallery/?app=log-explorer) | [`examples/log-explorer`](examples/log-explorer/) |

## Gallery screenshots

The gallery tour opens with an Amiga-inspired sine scroller, then visits
the gallery's controls, layouts, drawing examples and theme editors. Each
page stays on screen for three seconds.

![Gallery tour opening with a checkerboard ball and scrolling Amiga greeting](docs/screenshots/gallery-tour.webp)

The Control matrix page in each of the gallery's themes: the built-in dark
and light themes, a palette made from one violet color, and the Dracula,
Nord, VS Code Light Modern and Classic Aqua presets.

![The gallery's Control matrix page in seven themes, one after another](docs/screenshots/theme-tour.webp)

Overlapping in-view windows can contain ordinary controls and nested tabs.

![The gallery's Floating windows page with overlapping windows](docs/screenshots/floating-windows.webp)

Image controls demonstrate contain, cover and fill with the same transparent PNG.

![Three image-fit modes in the gallery](docs/screenshots/image-fits.webp)

Browse the [screenshot catalog](docs/screenshots/README.md) for more components
and views, full-resolution PNGs and capture instructions. These headless CPU
captures have no native window chrome. Apart from the theme tour, the images
use the default dark palette.

## Development

Rust 1.100.0, edition 2024, is pinned in `rust-toolchain.toml` and is the declared
minimum supported version. The workspace packages are:

- `pert-ui-core`: parameter specs of every family, IDs and the synchronous edit protocol.
- `pert-ui-noto`: optional standalone asset crate exporting the unmodified Noto Sans and Noto Sans Mono font bytes and SIL OFL 1.1 notices.
- `pert-ui-runtime`: backend-independent state, scheduling, input, inspection and drawing (no window, GPU or OS font-service deps).
- `pert-ui-system-fonts`: optional operating-system font discovery adapter (`system_fonts()`) built on `pert-ui-runtime::host::FontDiscovery`.
- `pert-ui-material-icons`: optional full Material Icons Outlined icon pack built on `pert-ui-runtime`.
- `pert-ui-material-symbols`: optional static subsetted Material Symbols Outlined icon pack built on `pert-ui-runtime`.
- `pert-ui-cpu`: software rendering of public drawing commands and captures.
- `pert-ui-wgpu`: hardware GPU adapter consuming the public drawing commands (Vulkan, DX12, Metal and WebGPU on `wasm32`).
- `pert-ui`: public facade and default native window/event-loop integration.
- `pert-ui-web`: experimental WebAssembly browser host (WebGPU with automatic `pert-ui-cpu` Canvas 2D fallback; excluded from the default desktop workspace).
- `pert-ui-gallery`: unpublished consumer depending only on the facade.
- `pert-ui-web-gallery` (`apps/web-gallery`): local WebAssembly gallery and static Pages preview built on `pert-ui-web` and `pert-ui-gallery`.
- `pert-ui-native-checks`: unpublished runner for the opt-in native checks, one
  process per check; see [verification](docs/verification.md). It also holds
  an experimental native input probe.
- `pert-ui-diagnostics`: unpublished snapshots of the compiler messages
  pert-ui shapes, run on the pinned toolchain; see
  [verification](docs/verification.md#workspace-gate).

```sh
cargo run -p pert-ui-gallery
cargo run -p pert-ui-gallery -- --headless
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace --doc
cargo test --locked --release --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo package --locked --workspace --exclude pert-ui-gallery --exclude pert-ui-native-checks --exclude pert-ui-diagnostics --exclude 'pert-ui-example-*' --list
cargo package --locked --workspace --exclude pert-ui-gallery --exclude pert-ui-native-checks --exclude pert-ui-diagnostics --exclude 'pert-ui-example-*'
```

The gallery is the place to learn the library by using it. A searchable list holds
a page for every widget family, and Start here leads from what you want to build to
the pages that show it, with three short lessons: composing a view, state, and a
component of your own. Workbenches on the pages of the common components change a
component's options and show the code that builds it, and every example unfolds the
source it was built from. Live presentation is opt-in and suspends when hidden.
Profiling is enabled explicitly in the demo, with manual Refresh/Pause/Clear controls
and no polling. See the [gallery guide](apps/gallery/README.md).

`--headless` demonstrates shared parameters, gestures, simultaneous keys and owned
inspection without a window. The gallery tests also mount the actual native tree,
route input and prepare every page at desktop and narrow fractional-DPI sizes.
Checkbox, Toggle, RadioGroup, SegmentedControl, Select, Slider, Popover, Menu and Tooltip are
implemented. Dialog, AlertDialog, ContextMenu, nested menu items, Banner and Toast
are also available. The [static/live workload](docs/verification.md#presentation-workload) pairs
1,000 retained checkboxes with synthetic UI-thread data visualizations and
separate work counters. Text/IME, clipboard editing and
integer/decimal inputs are available. The library ships no MCP server; an
application builds its own tooling on the
[inspection contract](docs/contracts/inspection.md#inspection-and-diagnostics). Unit
presets, platform accessibility and application-specific editing surfaces remain
future work. Window and widget capture are implemented. The
[architecture](docs/architecture.md#direction-and-limits) records proposed work;
the [verification record](docs/verification.md) separates native evidence from
outstanding checks. See the [public examples](crates/pert-ui/src/guide).
The doc command above uses POSIX shell syntax; in PowerShell set
`$env:RUSTDOCFLAGS = "-D warnings"` before running `cargo doc`.

[CI](.github/workflows/ci.yml) is configured for headless checks on Linux, macOS and Windows
with stable Rust, plus a separate pinned MSRV job. These checks do not certify
native GUI/GPU support on the [target platform matrix](docs/verification.md#native-evidence).
The [Cargo workspace packaging command](https://doc.rust-lang.org/cargo/commands/cargo-package.html)
verifies the library dependency chain together; this is a local rehearsal, not a crates.io
publication or registry dry run. The manifests declare the repository and each
library's docs.rs documentation URL; the crates.io names are not yet reserved and
the release owner is not yet settled. `Cargo.lock` is kept for reproducibility.
See the [verification record](docs/verification.md) for checks actually
run.
When repackaging changed unpublished code at the same version, use a fresh
`--target-dir` if Cargo reuses an earlier temporary-registry artifact.

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your
option. Each library includes both texts in its package. When changing license
notices, keep the root and package copies synchronized.

## Documentation

- [Manual](docs/manual.md) — quick start, the rustdoc guide's chapters and the example applications.
- [Web guide](docs/web-guide.md) — building browser GUIs with `pert-ui-web` (WebGPU + CPU fallback).
- [Architecture](docs/architecture.md) — scope, boundaries and direction.
- [Contracts](docs/contracts.md) — state, editing, input and persistence.
- [Rendering and platform](docs/rendering-platform.md) — display and native behavior.
- [Verification](docs/verification.md) — checks, evidence and limitations.
- [Repository instructions](AGENTS.md) — contribution and review rules.

## Contributing and security

Read the [contribution guide](CONTRIBUTING.md) before opening a pull request.
For a suspected vulnerability, follow the [security policy](SECURITY.md) instead
of posting its details in a public issue.
