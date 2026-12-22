use super::*;
use crate::{TextStyle, text::TextService};

#[test]
fn shaped_carets_snap_to_whole_graphemes() {
    let mut text = TextService::new().unwrap();
    for (value, inside) in [("e\u{301}x", 1), ("👩‍💻x", 4)] {
        let layout = text.prepare(value, None, 1.0, TextStyle::Body).unwrap();
        assert_eq!(
            TextSelection::new(&layout, inside, 0),
            Err(crate::TextEditError::InvalidSelection {
                anchor_byte: inside,
                focus_byte: 0
            }),
            "{value:?}"
        );
        let selection = TextSelection::snapped(&layout, inside, inside);
        assert_eq!(selection.byte_range(), 0..0, "{value:?}");
        assert_eq!(
            selection
                .moved(&layout, TextMovement::Right, SelectionExtension::Collapse)
                .focus_byte(),
            value.len() - 1,
            "{value:?}"
        );
    }
}
