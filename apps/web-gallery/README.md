# pert-ui Web Gallery & Local Pages Site

Builds a self-contained static site into `apps/web-gallery/dist/` containing:

- `dist/index.html` — landing page with previews and direct links into the gallery and example applications
- `dist/gallery/` — live WebAssembly showcase mounted via [`pert-ui-web`](../../crates/pert-ui-web/) with an **Example** switcher in the top bar (component gallery, interval editor, diagram editor, text editor, tone curve, plot records, inventory table, live mixer and log explorer), preferring hardware **WebGPU** (`pert-ui-wgpu`) with automatic **CPU** fallback (`pert-ui-cpu` + Canvas 2D)
- `dist/assets/fonts/` — Noto Sans & Noto Sans Mono fetched in parallel with the `.wasm` module and cached separately by the browser (with SIL OFL 1.1 notices)

Desktop-only capabilities (detaching views into separate OS windows, OS font
discovery and background OS threads) are disabled or adapted for single-threaded
WebAssembly. In-view floating windows, tool windows, tab reordering, themes,
gradients, shadows, text editing, IME and live-data pages work in the browser.

## Build and preview locally

1. Install the `wasm32-unknown-unknown` target and matching `wasm-bindgen-cli` (`0.2.130`):

   ```sh
   rustup target add wasm32-unknown-unknown
   cargo install --locked wasm-bindgen-cli --version 0.2.130
   ```

2. Build the local site into `apps/web-gallery/dist/`:

   ```sh
   ./apps/web-gallery/build.sh
   ```

3. Serve `apps/web-gallery/dist/` locally over HTTP:

   ```sh
   python3 -m http.server --bind 127.0.0.1 -d apps/web-gallery/dist 8080
   ```

   Open `http://127.0.0.1:8080/` (landing page) or `http://127.0.0.1:8080/gallery/` (interactive gallery).

## Showcase URL query options

- `?app=<id>`: open a specific showcase app directly: `gallery` (default), `interval-editor`, `diagram-editor`, `text-editor`, `tone-curve`, `plot-records`, `inventory`, `live-mixer` or `log-explorer`.
- `?renderer=auto` (default): try WebGPU first, fall back to CPU if unavailable.
- `?renderer=webgpu`: require WebGPU (reports an error if unavailable).
- `?renderer=cpu`: force CPU rendering (`pert-ui-cpu` + Canvas 2D) to compare speed and parity.
- `?page=<key>`: when `app=gallery`, open a specific gallery page directly (for example `?page=gradients`, `?page=windows`, `?page=matrix`).
- `?embed=1`: hide the top preview bar for a full-viewport canvas.

## GitHub Pages deployment

[`.github/workflows/pages.yml`](../../.github/workflows/pages.yml) runs
`./apps/web-gallery/build.sh` and deploys `apps/web-gallery/dist/` via
`actions/deploy-pages` on every push to `main` (and on manual
`workflow_dispatch`). In repository settings on GitHub, set **Settings → Pages
→ Source** to **GitHub Actions**.

See [docs/web-guide.md](../../docs/web-guide.md) for building your own web GUI with `pert-ui-web`.
