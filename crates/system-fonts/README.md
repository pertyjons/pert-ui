# pert-ui-system-fonts

Operating-system font discovery adapter for [`pert-ui-runtime`](https://docs.rs/pert-ui-runtime)
and [`pert-ui`](https://docs.rs/pert-ui).

This crate keeps `pert-ui-runtime` free of operating-system font-service
dependencies while giving applications and custom hosts lazy, session-stable
access to installed desktop fonts through `system_fonts()`.

## Behavior

- **Lazy per-runtime sessions:** Calling `system_fonts()` or
  `Runtime::with_fonts(system_fonts())` does not scan installed fonts. Each
  runtime creates its own discovery session lazily on first demand for an
  unoverridden text role (`Body` or `Monospace`) or non-icon text fallback.
- **Drawable outline fonts only:** Single-face files and `.ttc`/`.otc`
  collections are inspected before reading full table payloads. Faces carrying
  bitmap-color tables (`sbix`, `CBDT`, `CBLC`) or lacking outline tables
  (`glyf`, `CFF `, `CFF2`) are skipped cleanly.
- **Bounded search:** A search for a missing character inspects a limited number
  of faces at a time and continues on later flushes. A font file that exists but
  cannot be read is skipped; `FontManager::unreadable_fallback_fonts` lists the
  first 64.
- **Session stability:** Admitted faces (including individual faces extracted
  from `.ttc`/`.otc` collections) are read via bounded file I/O and pinned in
  memory, so shaping and rasterization never retain path-backed files or reload
  from disk mid-session.
- **Linux dynamic loading:** On Linux, Fontconfig is loaded dynamically via
  `fontconfig-dlopen` with no link-time `libfontconfig` requirement; empty
  Fontconfig sets resolve cleanly to `TextError::NoFont` (missing
  `libfontconfig.so.1` follows `fontique`'s empty-catalog fallback path).

Requires Rust 1.101.0 or later, edition 2024. Licensed under either MIT or
Apache-2.0, at your option; both license texts are included in this package.
