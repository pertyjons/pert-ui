# pert-ui-material-symbols

Optional Material Symbols Outlined icon pack for pert-ui. It bundles a static
subsetted TrueType font instantiated from the pinned upstream variable font at
`opsz = 24`, `wght = 400`, `GRAD = 0`, `FILL = 0`, together with the complete
upstream snake_case codepoints catalog.

Register the pack once during application startup through `FontManager` and
keep (or clone) the returned `MaterialSymbols` handle to resolve named icons
into `IconGlyph` values without re-registering the font bytes.

```rust
use pert_ui_material_symbols::MaterialSymbols;
use pert_ui_runtime::{FontSource, Runtime};

let ui = Runtime::with_fonts(FontSource::none());
let symbols = MaterialSymbols::register(&ui.fonts())?;
let glyph = symbols.icon("match_word")?;
# let _ = glyph;
# Ok::<(), pert_ui_runtime::RuntimeError>(())
```

## Asset and license

| Asset | Configuration | Bytes | SHA-256 |
|---|---|---|---|
| `MaterialSymbolsOutlined-Regular.ttf` | Outlined, `opsz=24`, `wght=400`, `GRAD=0`, `FILL=0` | 778,292 | `b42d404bb9d858640e0e6a6795330ce1b31c987ba970d347e3137eb9cda02bf3` |
| `MaterialSymbolsOutlined-Regular.codepoints` | Complete upstream catalog | 79,421 | `a7404d9e5a1b63f496cf05ace45d386075886b5a7f123fba9f29527cb6006fde` |

Upstream provenance, modification notices, tool versions and regeneration
instructions live in `assets/README.md`. The font asset is derived from
`google/material-design-icons` and redistributed under the Apache License 2.0
(`assets/LICENSE-MaterialSymbols.txt`); downstream distributions must retain
that license notice.

Requires Rust 1.100.0 or later, edition 2024. The Rust crate code is licensed
under either MIT or Apache-2.0, at your option; both license texts are included
in this package alongside the font's Apache License 2.0 notice.
