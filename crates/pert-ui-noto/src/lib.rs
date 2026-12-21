#![doc = include_str!("../README.md")]

/// Unmodified Noto Sans variable TrueType font bytes (`NotoSans.ttf`).
///
/// Embedded once in static read-only storage (2,049,096 bytes; SHA-256
/// `bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d`).
/// Exposes OpenType variable axes `wght` (`100..=900`, default `400`) and
/// `wdth` (`62.5..=100`, default `100`), with no italic or slant axis.
///
/// Borrow this slice directly (for example with `FontData::from_static` in
/// `pert-ui`) without copying or heap allocation. Safe to read from any thread
/// for the lifetime of the process.
///
/// Redistributed unmodified from Google Fonts (`ofl/notosans`, downloaded
/// 2026-09-11) under the SIL Open Font License 1.1 (`assets/OFL.txt`);
/// copyright belongs to the Noto Project Authors.
pub static SANS: &[u8] = include_bytes!("../assets/NotoSans.ttf");

/// Unmodified Noto Sans Mono variable TrueType font bytes (`NotoSansMono.ttf`).
///
/// Embedded once in static read-only storage (1,708,408 bytes; SHA-256
/// `2cb2adb378a8f574213e23df697050b83c54c27df465a2015552740b2769a081`).
/// Exposes OpenType variable axes `wght` (`100..=900`, default `400`) and
/// `wdth` (`62.5..=100`, default `100`), with no italic or slant axis.
///
/// Borrow this slice directly (for example with `FontData::from_static` in
/// `pert-ui`) without copying or heap allocation. Safe to read from any thread
/// for the lifetime of the process.
///
/// Redistributed unmodified from Google Fonts (`ofl/notosansmono`, commit
/// `097bc1b8c04c3224087c2ae95f7a923859b778cf`, downloaded 2026-09-12) under
/// the SIL Open Font License 1.1 (`assets/OFL-NotoSansMono.txt`); copyright
/// 2022 The Noto Project Authors.
pub static SANS_MONO: &[u8] = include_bytes!("../assets/NotoSansMono.ttf");

#[cfg(test)]
mod tests {
    use super::{SANS, SANS_MONO};

    #[test]
    fn embedded_fonts_have_expected_headers_and_sizes() {
        assert_eq!(SANS.len(), 2_049_096);
        assert_eq!(SANS_MONO.len(), 1_708_408);
        assert!(SANS.starts_with(b"\x00\x01\x00\x00"));
        assert!(SANS_MONO.starts_with(b"\x00\x01\x00\x00"));
        assert_ne!(SANS, SANS_MONO);
    }
}
