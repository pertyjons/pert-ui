use super::*;

#[test]
fn encoding_inverts_decoding_for_every_byte() {
    for byte in 0..=255u8 {
        assert_eq!(encode(decode(byte)), byte);
    }
    assert_eq!(encode(-1.0), 0);
    assert_eq!(encode(2.0), 255);
    assert_eq!(encode(f32::NAN), 0);
}

#[test]
fn encoding_matches_the_color_conversion_of_the_runtime() {
    for step in 0..=1000 {
        let linear = step as f32 / 1000.0;
        let color = pert_ui_runtime::Color::from_linear(linear, 0.0, 0.0, 1.0).unwrap();
        assert_eq!(encode(linear), color.to_srgb8()[0], "{linear}");
    }
}
