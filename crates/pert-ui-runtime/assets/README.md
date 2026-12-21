# Built-in assets

`pert-ui-runtime` bundles **no text fonts** — only the minimal built-in icon
subset described below. Native `App::new` defaults to operating-system fonts
via `pert-ui-system-fonts`, while `Runtime::with_fonts(...)` takes an explicit
`FontSource` (`FontSource::fixed`, `FontSource::fixed_families`,
`FontSource::none` or `FontSource::with_discovery`). Optional checked-in Noto
Sans and Noto Sans Mono variable fonts and their SIL Open Font License 1.1
notices live in the standalone `pert-ui-noto` package
(`crates/pert-ui-noto/assets/`).

Literal tabs keep their shaped advance without tab-only ink (not an aligned
tab-stop model); a font that ligates tab and printable text into one
inseparable atom retains that glyph's ink. Zero-area glyph rasters add no
placement or bounds after normal cache lookup and admission. Empty-edge removal
can change origin/extent and fractional mask sampling. Icon reference metrics
and centering remain unchanged; an inline-icon text frame need not remain
pixel-identical when its mask narrows.

## Built-in icon subset (Material Icons Outlined)

`MaterialIconsOutlined-Builtin.otf` is a minimal subset containing only the
glyphs mapped by `Icon::ALL` in `src/text/icons.rs`, so built-in controls
always render regardless of font source or optional icon packs. The complete
unmodified Material Icons Outlined font and its full snake_case catalog live in
the optional `pert-ui-material-icons` package, and Material Symbols Outlined
lives in `pert-ui-material-symbols`.

### Modification notice (Apache License 2.0, section 4(b))

`MaterialIconsOutlined-Builtin.otf` is derived from the unmodified
`MaterialIconsOutlined-Regular.otf` from
[google/material-design-icons, commit 40a7a292a79d9394157e1ea24f83d52d5e17c556](https://github.com/google/material-design-icons/tree/40a7a292a79d9394157e1ea24f83d52d5e17c556/font),
downloaded 2026-09-12. Copyright belongs to Google and the upstream
contributors. It is redistributed under Apache License 2.0, included verbatim
in [LICENSE-MaterialIcons.txt](LICENSE-MaterialIcons.txt). The pinned
repository root contains no separate NOTICE file. These asset terms are
independent of the Rust library's dual license; downstream distributions must
retain applicable asset licenses and notices.

Generated with `hb-subset` (HarfBuzz 15.0.0) via
[generate-builtin.sh](generate-builtin.sh), retaining only the Unicode scalars
of `Icon::ALL` (`--no-layout-closure`, dropping unused `GSUB`, `GPOS`, `GDEF`
tables) while preserving CFF outlines, hinting and metrics identically.

### SHA-256

| File | Bytes | SHA-256 |
|---|---|---|
| `MaterialIconsOutlined-Builtin.otf` | 6,080 | `b1180cc4ee65f8f0c8f9dcd9d0086122bf2b6a9b552385171030185318dfafa5` |
| `LICENSE-MaterialIcons.txt` | 11,357 | `58d1e17ffe5109a7ae296caafcadfdbe6a7d176f0bc4ab01e12a689b0499d8bd` |

Library `Icon` roles map to glyphs in this built-in subset. Applications can
register optional icon packs (`pert-ui-material-icons`,
`pert-ui-material-symbols`) or their own font bytes and override individual
roles or an entire role mapping through `IconManager`. Builds use only
checked-in assets, without downloads, font generation or system discovery.
