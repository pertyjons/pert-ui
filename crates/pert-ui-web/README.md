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
- Idle-aware scheduling (`requestAnimationFrame` + deadline `setTimeout`, 0% CPU
  while idle or when the browser tab is hidden)
- Zero `unsafe` code (`#![forbid(unsafe_code)]`)

See the [web guide](../../docs/web-guide.md) for a complete walkthrough and
[`apps/web-gallery`](../../apps/web-gallery/) for a full application example.
