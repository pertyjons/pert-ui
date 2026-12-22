use super::{SANS, SANS_MONO};

#[test]
fn embedded_fonts_have_expected_headers_and_sizes() {
    assert_eq!(SANS.len(), 2_049_096);
    assert_eq!(SANS_MONO.len(), 1_708_408);
    assert!(SANS.starts_with(b"\x00\x01\x00\x00"));
    assert!(SANS_MONO.starts_with(b"\x00\x01\x00\x00"));
    assert_ne!(SANS, SANS_MONO);
}
