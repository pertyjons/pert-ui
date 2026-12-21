# Material Symbols Outlined assets

The checked-in assets in this directory are derived from
[google/material-design-icons, commit 10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7](https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont),
downloaded 2026-12-21. Copyright belongs to Google and the upstream
contributors. They are redistributed under Apache License 2.0, included
verbatim in [LICENSE-MaterialSymbols.txt](LICENSE-MaterialSymbols.txt). The
pinned repository root contains no separate NOTICE file. These asset terms are
independent of the Rust library's dual license; downstream distributions must
retain applicable asset licenses and notices.

## Modification notice (Apache License 2.0, section 4(b))

`MaterialSymbolsOutlined-Regular.ttf` is a modified static subset generated
from the upstream variable font
`variablefont/MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf` using
`hb-subset` (HarfBuzz 15.0.0) via [generate.sh](generate.sh):

- Instantiated the variable axes to `FILL=0`, `GRAD=0`, `opsz=24`, `wght=400`.
- Retained only the Unicode scalars listed in
  `MaterialSymbolsOutlined-Regular.codepoints` (`--no-layout-closure`) and
  dropped unused OpenType layout tables (`GSUB`, `GPOS`, `GDEF`).

`MaterialSymbolsOutlined-Regular.codepoints` and `LICENSE-MaterialSymbols.txt`
are unmodified copies from the pinned upstream commit.

## SHA-256

| File | Bytes | SHA-256 |
|---|---|---|
| Upstream `MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf` (not checked in) | 10,744,832 | `f7837ba8573d9a7a74931618ced8307bc81f96d49af296bf6c8052c772ed5282` |
| `MaterialSymbolsOutlined-Regular.ttf` | 778,292 | `b42d404bb9d858640e0e6a6795330ce1b31c987ba970d347e3137eb9cda02bf3` |
| `MaterialSymbolsOutlined-Regular.codepoints` | 79,421 | `a7404d9e5a1b63f496cf05ace45d386075886b5a7f123fba9f29527cb6006fde` |
| `LICENSE-MaterialSymbols.txt` | 11,357 | `58d1e17ffe5109a7ae296caafcadfdbe6a7d176f0bc4ab01e12a689b0499d8bd` |

## Regeneration

Cargo builds and tests never execute [generate.sh](generate.sh) and never
download fonts. To regenerate `MaterialSymbolsOutlined-Regular.ttf` after
updating the pinned upstream commit, download the upstream variable font and
run:

```bash
./generate.sh /path/to/MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf
```
