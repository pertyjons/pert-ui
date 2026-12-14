# pert-ui-scene

Backend-independent retained scene representation for the pert-ui GUI framework.

This package holds the drawing primitives, geometry types, analytic shapes,
strokes, shadows, gradients, color/mask/vector resources, `DisplayList` and
`FrameImage` (with deterministic pure-Rust PNG encoding) shared by
`pert-ui-runtime`, `pert-ui-cpu`, `pert-ui-wgpu` and the public `pert-ui`
facade. It has no text engine, layout engine, widget, window or GPU dependency.

Ordinary applications depend on `pert-ui`, which re-exports these types.
Custom renderers and scene tools can depend on `pert-ui-scene` directly.

## License

Dual-licensed under MIT or Apache-2.0, at your option.
