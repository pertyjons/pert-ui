# pert-ui

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/pert-ui-logo-dark.svg">
  <img src="assets/brand/pert-ui-logo.svg" alt="pert-ui logo" height="48">
</picture>

[![CI](https://github.com/pertyjons/pert-ui/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/pertyjons/pert-ui/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/pert-ui.svg)](https://crates.io/crates/pert-ui)
[![Documentation](https://docs.rs/pert-ui/badge.svg)](https://docs.rs/pert-ui)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
![Minimum Rust version 1.101](https://img.shields.io/badge/rust-1.101%2B-orange.svg)

pert-ui is an opinionated Rust GUI library for dense, interactive desktop
applications, with experimental browser support through WebAssembly. Windows,
layout, text, controls, input and rendering work together from the start. You
provide the content and data.

**[Try the live gallery in your browser](https://pertyjons.github.io/pert-ui/gallery/)**
· [Manual](docs/manual.md)
· [API reference](https://docs.rs/pert-ui)
· [Examples](examples/README.md)
· [Changelog](CHANGELOG.md)

![Tour of the component gallery: a scrolling greeting, controls, layouts, drawing examples and theme editors](docs/screenshots/gallery-tour.webp)

> [!NOTE]
> pert-ui is in early development. Before 1.0, breaking API changes come in new
> minor versions. See [platform support](#platform-support) for what has been
> tested.

## Why pert-ui?

- **A complete default path.** Start building an interface without choosing a
  renderer, wiring an event loop or managing repaint timers.
- **Updates driven by change.** Bindings invalidate only what depends on them.
  Unchanged widgets keep their layout, text and drawing, and an idle
  application sleeps.
- **Workspace components built in.** Tabs, split panes, tool windows, floating
  windows, adaptive forms and virtualized lists, tables and trees.
- **Clear ownership of state.** Signals and typed parameters separate local UI
  state and edits from the data your application owns.
- **A UI you can inspect and test.** Read what the interface shows, drive it
  without a window and capture images on the CPU.

## Quick start

Add the library to your `Cargo.toml`. It needs Rust 1.101 or later.

```toml
[dependencies]
pert-ui = "0.4"
```

Then open a window with a label and a button:

```rust
use pert_ui::prelude::*;

fn main() -> Result<(), AppError> {
    App::new("Hello", |ui| {
        let count = ui.signal(0_u32);
        let caption = count.map(|n| format!("Clicked {n} times"))?;
        let click = Button::new("Click", move |_| count.update(|n| *n += 1));
        ui.mount_tree(Column::new([
            Label::new(caption).key("caption"),
            click.key("click"),
        ]).key("content"))?;
        Ok(())
    })
    .run()
}
```

The [manual](docs/manual.md) shows where to go next. For dials, faders, plots
and large documents, add [pert-ui-extras](crates/extras/) in the same way. To
let an AI client look at the application and operate it, add
[pert-ui-mcp](crates/mcp/). To run an application in the browser, follow the
[web guide](docs/web-guide.md).

## Gallery and examples

The gallery has a page for every widget family, with the source of each example.
Run it from a checkout:

```sh
cargo run --release -p pert-ui-gallery
```

The example applications are complete programs. Each one also runs in the
browser, using WebGPU or, where that is missing, the CPU renderer.

| Application | What it shows | Live demo |
|---|---|---|
| [Component gallery](apps/gallery/) | Every widget family, themes and drawing | [Open](https://pertyjons.github.io/pert-ui/gallery/) |
| [Interval editor](examples/interval-editor/) | A timeline with groups, resizing and linked playback views | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=interval-editor) |
| [Diagram editor](examples/diagram-editor/) | A custom canvas with pan, zoom, snapping and undo | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=diagram-editor) |
| [Text editor](examples/text-editor/) | File editing, find, completion and close confirmation | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=text-editor) |
| [Tone curve](examples/tone-curve/) | Draggable control points with a live preview | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=tone-curve) |
| [Plot records](examples/plot-records/) | Readings shared by a table, a list and a plot | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=plot-records) |
| [Inventory table](examples/inventory/) | A table edited in place, with undo, copy and paste | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=inventory) |
| [Live mixer](examples/live-mixer/) | Meters and parameters fed by a producer thread (simulated in the browser) | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=live-mixer) |
| [Log explorer](examples/log-explorer/) | Hundreds of thousands of lines with filters and a live tail | [Open](https://pertyjons.github.io/pert-ui/gallery/?app=log-explorer) |

The same page in several themes: the built-in dark and light ones, a palette
made from one violet color, and the Dracula, Nord, VS Code Light Modern and
Classic Aqua presets.

![The gallery's Control matrix page in several themes, one after another](docs/screenshots/theme-tour.webp)

The [screenshot catalog](docs/screenshots/README.md) has more components and
views.

## Platform support

| Platform | Renderer | Status |
|---|---|---|
| Linux x86_64, Wayland | Vulkan, or CPU by choice | Run natively on Fedora with GNOME. KDE and Ubuntu are untested. |
| Windows 11 x86_64 | DirectX 12, or CPU by choice | Builds and passes the headless tests in CI, on Windows Server. No recorded native run yet. |
| macOS Tahoe, Apple Silicon | Metal, or CPU by choice | Builds and passes the headless tests in CI. No recorded native run yet. |
| Browsers, WebAssembly | WebGPU, with automatic CPU fallback | Experimental. Tried in Chrome and Firefox on Linux. |

The [native evidence](docs/verification.md#native-evidence) lists every check
and where it ran.

Choose another toolkit if you need a stable API today, screen reader support or
X11. Platform accessibility and X11 are outside the current scope.

## Documentation

- [Manual](docs/manual.md): first steps, guide chapters and examples.
- [Web guide](docs/web-guide.md): browser applications with `pert-ui-web`.
- [Architecture](docs/architecture.md): packages, boundaries and direction.
- [Contracts](docs/contracts.md): state, editing, input and persistence.
- [Rendering and platform](docs/rendering-platform.md): drawing and native behavior.
- [Verification](docs/verification.md): checks, evidence and limitations.

The [API reference](https://docs.rs/pert-ui) and the
[guide](https://docs.rs/pert-ui/latest/pert_ui/guide/index.html) are on docs.rs.
Build them from a checkout with `cargo doc --locked -p pert-ui --open`.

## Contributing and security

Read the [contribution guide](CONTRIBUTING.md) before opening a pull request.
For a suspected vulnerability, follow the [security policy](SECURITY.md) and
keep the details out of public issues.

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at
your option. Unless you state otherwise, any contribution you submit for
inclusion is licensed the same way, without additional terms.

The bundled icon subset is under Apache-2.0
([notice](crates/runtime/assets/README.md)). The optional Noto fonts in
`pert-ui-noto` are under the SIL Open Font License 1.1
([notice](crates/noto/assets/README.md)).
