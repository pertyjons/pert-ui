# pert-ui-noto

Optional Noto Sans and Noto Sans Mono variable font bytes for pert-ui. This
standalone asset crate has no runtime or library dependencies and embeds each
unmodified TrueType font file once in static read-only storage.

Use `SANS` and `SANS_MONO` when you want deterministic, checked-in font
inputs without network downloads or system font discovery — for example when
passing static bytes to `pert_ui::FontData::from_static` in tests, captures or
fixed-font applications.

```rust
assert!(pert_ui_noto::SANS.starts_with(b"\x00\x01\x00\x00"));
assert!(pert_ui_noto::SANS_MONO.starts_with(b"\x00\x01\x00\x00"));
```

## Assets and licenses

| Item | Asset | Axes | Bytes | SHA-256 |
|---|---|---|---|---|
| `SANS` | `NotoSans.ttf` | `wght` (100–900), `wdth` (62.5–100) | 2,049,096 | `bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d` |
| `SANS_MONO` | `NotoSansMono.ttf` | `wght` (100–900), `wdth` (62.5–100) | 1,708,408 | `2cb2adb378a8f574213e23df697050b83c54c27df465a2015552740b2769a081` |

Upstream provenance and full file hashes live in the package's
`assets/README.md`. Both fonts are unmodified upstream files redistributed
under the SIL Open Font License 1.1 (`assets/OFL.txt` and
`assets/OFL-NotoSansMono.txt`); downstream distributions must retain those
notices.

Requires Rust 1.101.0 or later, edition 2024. The Rust crate code is licensed
under either MIT or Apache-2.0, at your option; both license texts are included
in this package alongside the fonts' SIL OFL 1.1 notices.
