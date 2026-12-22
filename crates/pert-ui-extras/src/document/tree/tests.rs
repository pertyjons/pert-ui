use super::*;
#[test]
fn packed_edits_match_flat_text_at_boundaries() {
    let mut text = format!("א\n{}\n{}\nend", "\n".repeat(4096), "x".repeat(16384));
    let mut tree = Tree::new(&text);
    assert_eq!(tree.direction(4000), Some(ParagraphDirection::RightToLeft));
    let mut seed = 41_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as usize
    };
    for _ in 0..500 {
        let at = text.floor_char_boundary(random() % (text.len() + 1));
        let end = text.ceil_char_boundary((at + random() % 120).min(text.len()));
        let insert = ["", "abc", "\n\n", "🦀\n", "אבג", "\nhello\nworld\n"][random() % 6];
        text.replace_range(at..end, insert);
        tree = tree.edit(at, end, insert);
        assert!(tree == Tree::new(&text));
        let (i, k) = tree.locate(at);
        assert_eq!(tree.start(i) + k, at);
        assert_eq!(tree.lines, text.split('\n').count());
    }
}
