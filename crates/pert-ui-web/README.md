# pert-ui-web

Reusable WebAssembly browser host for [`pert-ui`](../pert-ui/).

`pert-ui-web` drives a `pert_ui::Runtime` through `HostIntegration`, presenting
frames via hardware **WebGPU** (`pert-ui-wgpu`) when available and falling back
automatically to **CPU rendering** (`pert-ui-cpu` over Canvas 2D) otherwise.

## Features

- Hardware WebGPU presentation with automatic Canvas 2D CPU fallback
- Pointer, wheel/zoom, keyboard, macOS `Cmd` shortcut mapping, cursor icons and
  `devicePixelRatio` tracking
- Hidden `<textarea>` IME composition (`text_preedit` / `text_input`) and mobile
  virtual keyboard fallback
- Synchronous in-memory clipboard with best-effort `navigator.clipboard.writeText`
- Idle-aware scheduling (`requestAnimationFrame` + deadline `setTimeout`, no work
  while idle)
- A hidden page draws nothing, while intervals and mailboxes go on; `UiSender::send`
  wakes the page from promises and JavaScript callbacks
- Zero `unsafe` code (`#![forbid(unsafe_code)]`)

## Checks

`scripts/gate.sh web-browser` builds `tests/browser/app.rs` and drives it in
headless Chrome, and in Firefox where installed. It needs Node 22 and the
`wasm-bindgen` CLI version in the web guide; `CHROME` and `FIREFOX` name other
executables.

See the [web guide](../../docs/web-guide.md) for a complete walkthrough and
[`apps/web-gallery`](../../apps/web-gallery/) for a full application example.
