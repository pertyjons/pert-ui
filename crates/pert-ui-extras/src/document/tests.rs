use super::*;
use pert_ui::ParagraphDirection;
#[test]
fn lf_and_unicode_boundaries() {
    for text in ["", "\n", "a\n", "a\n\nb", "å\n🦀"] {
        let doc = TextDocument::new(text).unwrap();
        assert_eq!(doc.to_string(), text);
        assert_eq!(doc.paragraph_count(), text.split('\n').count());
        for i in 0..=text.len() {
            let (p, b) = doc.tree.locate(i);
            assert_eq!(doc.tree.start(p) + b, i);
            assert_eq!(
                doc.paragraph_at(i),
                text.is_char_boundary(i).then_some((p, b))
            );
            assert_eq!(doc.paragraph_start(p), Some(i - b));
            assert_eq!(doc.slice(0..i).ok().as_deref(), text.get(..i));
        }
    }
}
#[test]
fn branches_limits_and_neutral_inheritance() {
    let doc = TextDocument::new("א\n123\n\nabc").unwrap();
    assert_eq!(doc.tree.direction(2), Some(ParagraphDirection::RightToLeft));
    let (same, none) = doc.replace(0..2, "א").unwrap();
    assert_eq!(same.revision(), doc.revision());
    assert!(none.is_none());
    let (a, _) = doc.replace(0..2, "a").unwrap();
    let (b, _) = doc.replace(0..2, "a").unwrap();
    assert_eq!(a, b);
    assert_ne!(a.revision(), b.revision());
    assert_eq!(a.tree.direction(2), Some(ParagraphDirection::LeftToRight));
    assert!(doc.replace(1..2, "").is_err());
    assert!(TextDocument::new("\r").is_err());
    let max = "x".repeat(TextDocument::MAX_PARAGRAPH_BYTES);
    let long = TextDocument::new(&(max.clone() + "\ny")).unwrap();
    assert_eq!(
        long.replace(max.len()..max.len() + 1, ""),
        Err(TextDocumentError::ParagraphTooLong)
    );
    assert_eq!(
        TextDocument::new(&"a".repeat(65536)),
        Err(TextDocumentError::ParagraphTooLong)
    );
}
#[cfg(feature = "document-serde")]
#[test]
fn serialization_revalidates_and_renews() {
    let a = TextDocument::new("x\n").unwrap();
    let encoded = serde_json::to_string(&a).unwrap();
    assert_eq!(encoded, r#""x\n""#);
    let b: TextDocument = serde_json::from_str(&encoded).unwrap();
    assert_eq!(a, b);
    assert_ne!(a.revision(), b.revision());
    assert!(serde_json::from_str::<TextDocument>(r#""\r""#).is_err());
}
