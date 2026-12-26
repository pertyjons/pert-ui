# pert-ui-widgets

Built-in widgets, layout containers and controllers for [`pert-ui`](https://docs.rs/pert-ui), built purely on the public [`pert-ui-runtime`](https://docs.rs/pert-ui-runtime) component contract without a window or GPU.

Most applications depend on the `pert-ui` facade crate, which re-exports these widgets alongside the runtime and platform integration. Depend on `pert-ui-widgets` directly only when embedding headless widgets without the facade.

Requires Rust 1.101.0 or later, edition 2024. Licensed under either MIT or
Apache-2.0, at your option; both license texts are included in this package.
