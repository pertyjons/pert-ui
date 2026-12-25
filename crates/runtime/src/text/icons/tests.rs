use super::*;

/// Every role's default character has a glyph in the bundled icon font,
/// so a new role cannot silently draw nothing.
#[test]
fn every_role_has_a_bundled_glyph() {
    let bytes = include_bytes!("../../../assets/MaterialIconsOutlined-Builtin.otf");
    let font = swash::FontRef::from_index(bytes, 0).expect("bundled icon font");
    for icon in Icon::ALL {
        assert_ne!(
            font.charmap().map(icon.character()),
            0,
            "{icon:?} has no glyph"
        );
    }
}
