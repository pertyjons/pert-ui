# pert-ui-material-icons

Optional full Material Icons Outlined icon pack for pert-ui. While
`pert-ui-runtime` bundles a minimal subset containing only the standard `Icon`
role glyphs, this crate provides the complete unmodified upstream Material
Icons Outlined font and its snake_case codepoints catalog.

Register the pack once during application startup through `FontManager` and
keep (or clone) the returned `MaterialIcons` handle to resolve named icons into
`IconGlyph` values without re-registering the font bytes.

```rust
use pert_ui_material_icons::MaterialIcons;
use pert_ui_runtime::{FontSource, Runtime};

let ui = Runtime::with_fonts(FontSource::none());
let icons = MaterialIcons::register(&ui.fonts())?;
let glyph = icons.icon("folder_open")?;
# let _ = glyph;
# Ok::<(), pert_ui_runtime::RuntimeError>(())
```

## Asset and license

| Asset | Configuration | Bytes | SHA-256 |
|---|---|---|---|
| `MaterialIconsOutlined-Regular.otf` | Complete unmodified Outlined OTF | 339,168 | `b63fa9edd75e3c20328e04ad31dcc38ce76411f3f9ea1a1ff87f49e5ba874b05` |
| `MaterialIconsOutlined-Regular.codepoints` | Complete upstream catalog | 38,739 | `c57e7279a7ef29925cd98e538c618a037a42b43120576f4660a6732c7a5a4d4a` |

Upstream provenance and full file hashes live in `assets/README.md`. Both files
are unmodified upstream assets from `google/material-design-icons`
redistributed under the Apache License 2.0 (`assets/LICENSE-MaterialIcons.txt`);
downstream distributions must retain that license notice.

Requires Rust 1.100.0 or later, edition 2024. The Rust crate code is licensed
under either MIT or Apache-2.0, at your option; both license texts are included
in this package alongside the font's Apache License 2.0 notice.
