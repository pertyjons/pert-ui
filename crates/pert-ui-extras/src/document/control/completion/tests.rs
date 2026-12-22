use super::*;

#[test]
fn deferred_caret_matches_a_materialized_replacement() {
    for before in ["", "a", "👩\u{200d}", "🇸", "क्"] {
        for after in ["", "b", "\u{301}", "🔬", "🇪", "क"] {
            let doc = TextDocument::new(&format!("{before}\nold\n{after}")).unwrap();
            let range = before.len()..doc.len() - after.len();
            for insert in [
                "",
                "a",
                "é",
                "a\u{301}",
                "\u{301}\n👩\u{200d}",
                "🇫🇮",
                "\n\t\n",
            ] {
                let (next, _) = doc.replace(range.clone(), insert).unwrap();
                for offset in 0..=insert.len() {
                    let edit =
                        DocumentCompletion::new(&doc, range.clone(), "label", insert, offset);
                    assert_eq!(
                        edit.is_ok(),
                        next.grapheme_boundary(before.len() + offset),
                        "{before:?} + {insert:?} + {after:?} at {offset}"
                    );
                }
            }
        }
    }
}
