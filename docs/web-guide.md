# Building web GUIs with pert-ui

`pert-ui` can run in web browsers via WebAssembly (`wasm32-unknown-unknown`)
using the reusable [`pert-ui-web`](../crates/web/) host crate. Ordinary
widget code, layout, signals, parameters, themes, gradients, analytic shapes,
shadows and text shaping stay identical between native desktop and web builds.

To see a complete browser application built on `pert-ui-web`, inspect
[`apps/web-gallery`](../apps/web-gallery/) or build it locally with
`./apps/web-gallery/build.sh`.

## Architecture

| Crate | Role on the web |
|---|---|
| `pert-ui` (`default-features = false, features = ["cpu", ...]`) | Backend-independent runtime, layout, widgets, text shaping, image/SVG loaders and headless CPU renderer. No window-system or OS font dependencies. |
| `pert-ui-wgpu` | Hardware **WebGPU** presentation (`Renderer::new_web`) executing the same WGSL shaders (analytic shapes, box shadows, strokes, gradients, isolated layers and text contrast masks) as desktop Vulkan/DX12/Metal. |
| `pert-ui-web` | Reusable browser host built on `pert_ui::host::HostIntegration`. Manages `<canvas>`, WebGPU initialization with automatic `pert-ui-cpu` Canvas 2D fallback, pointer/wheel/keyboard/IME/clipboard translation, cursor icons, `devicePixelRatio` tracking and idle-aware `requestAnimationFrame` scheduling. |
| Your app (`cdylib`) | Thin `wasm-bindgen` entry point mounting your UI tree into `WebApp::new(...)`. |

> Note: `crates/web` and `apps/web-gallery` currently live outside the
> default desktop Cargo workspace (`exclude` in root `Cargo.toml`) so desktop
> workspace members and packaging stay isolated while web support matures
> (`scripts/gate.sh web` checks the `wasm32` build across all web crates, and
> `scripts/gate.sh web-browser` drives the host in installed browsers).

## Prerequisites

1. Install the `wasm32-unknown-unknown` target on the pinned toolchain:

   ```sh
   rustup target add wasm32-unknown-unknown
   ```

2. Install the `wasm-bindgen-cli` version matching `wasm-bindgen` in
   `crates/web/Cargo.toml` (`0.2.131`):

   ```sh
   cargo install --locked wasm-bindgen-cli --version 0.2.131
   ```

3. Optional, recommended for smaller production bundles: install `wasm-opt`
   (from Binaryen) so `wasm-opt -Os` can optimize the generated `.wasm` file.

## Step-by-step: create a web app

### 1. `Cargo.toml`

Disable default desktop features on `pert-ui` and depend on `pert-ui-web` and
`wasm-bindgen`:

```toml
[package]
name = "my-pert-web-app"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
pert-ui = { git = "https://github.com/pertyjons/pert-ui", default-features = false, features = ["cpu"] }
pert-ui-web = { git = "https://github.com/pertyjons/pert-ui" }
wasm-bindgen = "0.2.131"
wasm-bindgen-futures = "0.4.81"
web-sys = { version = "0.3.108", features = ["HtmlCanvasElement"] }

[profile.release]
opt-level = "s"
lto = "thin"
codegen-units = 1
debug-assertions = false
```

Avoid setting `strip = "symbols"` in `[profile.release]`: it strips the
`target_features` custom section that `wasm-bindgen` inspects. Run `wasm-opt`
on the `wasm-bindgen` output instead.

### 2. `src/lib.rs`

Use `WebApp::new` with externally fetched font bytes (`FontData::from_owned`)
so fonts download in parallel with the `.wasm` module and are cached separately
by the browser:

```rust
use pert_ui::prelude::*;
use pert_ui::{FontData, FontSource};
use pert_ui_web::{RendererPreference, WebApp, WebSession};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct AppHandle {
    session: Option<WebSession<()>>,
}

#[wasm_bindgen]
impl AppHandle {
    pub async fn start(
        canvas: HtmlCanvasElement,
        sans_font: Vec<u8>,
        mono_font: Vec<u8>,
    ) -> Result<AppHandle, JsValue> {
        let fonts = FontSource::fixed(
            FontData::from_owned(sans_font),
            FontData::from_owned(mono_font),
        )
        .map_err(|error| JsValue::from_str(&error.to_string()))?;

        let session = WebApp::new("My pert-ui App", |ui| {
            let count = ui.signal(0_u32);
            let clicks = count.clone();
            let caption = count.map(|n| format!("Clicked {n} times"))?;
            ui.mount_tree(
                Container::new(Column::new([
                    Element::new("caption", Label::new(caption)),
                    Element::new(
                        "click",
                        Button::new("Click me", move |_| clicks.update(|n| *n += 1)),
                    ),
                ]))
                .padding(MetricRole::ContentMargin)
                .key("root"),
            )?;
            Ok::<(), pert_ui::RuntimeError>(())
        })
        .fonts(fonts)
        .renderer(RendererPreference::Auto)
        .mount(canvas)
        .await
        .map_err(|error| JsValue::from_str(&error.to_string()))?;

        Ok(AppHandle {
            session: Some(session),
        })
    }

    pub fn sync_size(&self) {
        if let Some(session) = self.session.as_ref() {
            session.sync_size();
        }
    }

    pub fn shutdown(&mut self) {
        // Dropping the session shuts it down and logs any error to the console.
        self.session = None;
    }
}
```

### 3. `index.html` and `app.js`

Fetch your fonts and initialize the WebAssembly module in parallel, then bind a
`ResizeObserver` to keep the canvas sized to its container:

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>My pert-ui App</title>
    <style>
      html, body, #pert-canvas { margin: 0; width: 100%; height: 100%; display: block; }
      #pert-canvas { outline: none; touch-action: none; }
    </style>
  </head>
  <body>
    <canvas id="pert-canvas" tabindex="0"></canvas>
    <script type="module" src="./app.js"></script>
  </body>
</html>
```

```js
import init, { AppHandle } from "./pkg/my_pert_web_app.js";

async function fetchBytes(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
  return new Uint8Array(await res.arrayBuffer());
}

const canvas = document.getElementById("pert-canvas");
const [, sans, mono] = await Promise.all([
  init(),
  fetchBytes("./fonts/NotoSans.ttf"),
  fetchBytes("./fonts/NotoSansMono.ttf"),
]);

const app = await AppHandle.start(canvas, sans, mono);
const observer = new ResizeObserver(() => app.sync_size());
observer.observe(document.body);
window.addEventListener("beforeunload", () => {
  observer.disconnect();
  app.shutdown();
});
```

### 4. Build and preview locally

```sh
cargo build --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir dist/pkg --no-typescript \
  target/wasm32-unknown-unknown/release/my_pert_web_app.wasm
# Optional size reduction when Binaryen is installed:
# wasm-opt -Os dist/pkg/my_pert_web_app_bg.wasm -o dist/pkg/my_pert_web_app_bg.wasm
python3 -m http.server --bind 127.0.0.1 -d dist 8080
```

Open `http://127.0.0.1:8080/` in a browser.

## Renderer selection: WebGPU and CPU fallback

`RendererPreference::Auto` (the default) checks `navigator.gpu` and initializes
`pert-ui-wgpu::Renderer::new_web`:

- **WebGPU:** Runs the same WGSL shaders as desktop `pert-ui-wgpu`. Because
  WebGPU canvases expose linear 8-bit formats (`bgra8unorm` / `rgba8unorm`),
  `pert-ui-wgpu` configures `view_formats` with the matching sRGB format so
  linear blending and sRGB encoding match desktop presentation, including
  isolated layers (`PushLayer`/`PopLayer`).
- **Automatic CPU fallback:** If `navigator.gpu` is absent, WebGPU setup fails,
  or the WebGPU device is lost during a session (`Notice::Lost`), `pert-ui-web`
  transparently falls back to `pert-ui-cpu::CpuRenderer` blitted onto Canvas 2D
  (`putImageData`), replacing the canvas node and rebinding DOM listeners so
  the session continues uninterrupted.
- **Explicit selection:** Pass `RendererPreference::WebGpu` to require WebGPU,
  or `RendererPreference::Cpu` to force Canvas 2D CPU rendering for comparison.

## Differences from native desktop

| Capability | Native desktop (`App`) | Browser (`pert-ui-web`) |
|---|---|---|
| Separate OS windows / detach | Supported (experimental) | Disabled (`PresentationAction::Detach` is rejected; in-view `FloatingWindow` and `ToolWindows` work normally). |
| Background OS threads | `std::thread`, `Runtime::spawn` | Single-threaded `wasm32`: avoid `std::thread`; use `Runtime::start_interval` or drive synthetic sources from `WebApp::on_frame` + `has_active_work`. A promise or JavaScript callback delivers its result with `UiSender::send`, which wakes the page. |
| Hidden page | Minimized windows keep the application's work going | Nothing is drawn and `on_frame` does not run. Intervals, mailbox values and deferred tasks go on, as often as the browser runs a hidden page's timers (commonly once a second, later once a minute). |
| Fonts | `pert_ui::system_fonts()` by default | Explicit `FontSource::fixed(...)` from fetched or embedded bytes (`FontData::from_owned` / `from_static`). |
| Clipboard | OS clipboard via `arboard` | Synchronous in-memory clipboard with best-effort mirroring to `navigator.clipboard.writeText`, plus a browser `paste` listener that ingests external plain text on `Ctrl+V` / `Cmd+V` before dispatching paste to the focused widget. |
| IME & mobile keyboards | Native OS IME | Hidden `<textarea>` positioned at the focused caret routing `composition*` and fallback `input` events into `text_preedit_to` / `text_input_to`. |
| Primary shortcuts | `Cmd` on macOS, `Ctrl` on Linux/Windows | `Ctrl` on Linux/Windows; on macOS browsers `pert-ui-web` maps `Cmd` (`metaKey`) to `Modifiers::PRIMARY`. |
| Profiling & inspection | Full wall-clock `Instant` spans | Profiling counts calls and nesting safely with zero span duration (`Instant::now` is avoided on `wasm32`). `Pending::wait` / `wait_timeout` check immediately without blocking. |
| Frame budget | Hardware limits | Physical canvas backing store is bounded to `FrameImage::MAX_BYTES` (64 MiB), and each side to the WebGPU device's texture limit or 16384 pixels on the CPU, so both stay safe on high-DPI displays. A canvas past a limit is drawn at a lower scale. |

## Keeping bundle size small

- **Fetch fonts externally** (as `apps/web-gallery` does) instead of embedding
  `pert-ui-noto` (`3.7 MiB` raw) inside `.wasm`.
- **Run `wasm-opt -Os`** on the `wasm-bindgen` output before hosting.
- **Enable only needed features** on `pert-ui` and `pert-ui-extras` (omit
  unused image decoders, `svg`, or `serde` if your app does not need them).
- **Serve with gzip or brotli** compression (GitHub Pages and standard CDNs
  compress `.wasm` and `.ttf` responses automatically).

## Current verification status

WebAssembly gallery builds with WebGPU presentation and CPU fallback have been
exercised locally in Chrome and Firefox on Linux (`x86_64`), as recorded in
[verification.md](verification.md#native-evidence). Safari, Windows, macOS and
mobile browsers still need execution evidence.
