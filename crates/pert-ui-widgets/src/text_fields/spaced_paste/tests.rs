use super::*;

/// Applies `resolve` so the tests read as before/after text rather than offsets.
fn paste(text: &str, caret: Range<usize>, clip: &str, after: bool) -> (String, String) {
    let Some((at, insert, keep)) = resolve(text, caret, clip, after) else {
        return (text.to_string(), String::new());
    };
    let mut out = text.to_string();
    out.insert_str(at, &insert);
    let selected = out[keep].to_string();
    (out, selected)
}

#[test]
fn caret_in_a_word_pastes_beside_that_word() {
    let text = "det snabba räven";
    let caret = 6..6; // inside "snabba"
    assert_eq!(
        paste(text, caret.clone(), "bruna", false).0,
        "det bruna snabba räven"
    );
    assert_eq!(
        paste(text, caret, "bruna", true).0,
        "det snabba bruna räven"
    );
}

#[test]
fn a_selection_is_the_target_and_stays_selected() {
    let text = "det snabba räven";
    let selection = 4..10; // "snabba"
    let (before, kept) = paste(text, selection.clone(), "bruna", false);
    assert_eq!(before, "det bruna snabba räven");
    assert_eq!(kept, "snabba");
    let (after, kept) = paste(text, selection, "bruna", true);
    assert_eq!(after, "det snabba bruna räven");
    assert_eq!(kept, "snabba");
}

#[test]
fn a_caret_outside_a_word_uses_the_nearest_word_in_that_direction() {
    let text = "det snabba  räven";
    let caret = 11..11; // between the two spaces
    assert_eq!(
        paste(text, caret.clone(), "bruna", false).0,
        "det bruna snabba  räven"
    );
    assert_eq!(
        paste(text, caret, "bruna", true).0,
        "det snabba  räven bruna"
    );
}

#[test]
fn existing_spacing_and_edges_are_not_doubled() {
    assert_eq!(paste("räven", 0..0, "den", false).0, "den räven");
    assert_eq!(paste("räven", 5..5, "sprang", true).0, "räven sprang");
    assert_eq!(paste("", 0..0, "ensam", false).0, "ensam");
    // A line start takes no leading space, and a line end no trailing one.
    assert_eq!(paste("ett\ntvå", 4..4, "x", false).0, "ett\nx två");
    assert_eq!(paste("ett\ntvå", 3..3, "x", true).0, "ett x\ntvå");
}

#[test]
fn the_clipboard_is_trimmed_and_empty_clipboards_are_not_edits() {
    assert_eq!(paste("räven", 0..0, "  den\n ", false).0, "den räven");
    assert_eq!(paste("räven", 0..0, "   ", false).0, "räven");
    assert!(resolve("räven", 0..0, " \n\t ", true).is_none());
}

#[test]
fn multibyte_words_keep_char_boundaries() {
    let text = "höger vänster";
    let caret = 8..8; // inside "vänster", after a multibyte char
    assert_eq!(
        paste(text, caret, "mitten", false).0,
        "höger mitten vänster"
    );
}
