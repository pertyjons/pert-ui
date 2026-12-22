use super::*;

#[test]
fn ignorable_table_covers_required_format_and_whitespace_scalars() {
    for ch in [
        ' ',
        '\t',
        '\n',
        '\u{00AD}',
        '\u{034F}',
        '\u{061C}',
        '\u{180B}',
        '\u{180F}',
        '\u{200B}',
        '\u{200C}',
        '\u{200D}',
        '\u{200E}',
        '\u{200F}',
        '\u{202A}',
        '\u{202E}',
        '\u{2060}',
        '\u{2064}',
        '\u{2066}',
        '\u{2069}',
        '\u{FE00}',
        '\u{FE0E}',
        '\u{FE0F}',
        '\u{FEFF}',
        '\u{FFFC}',
        '\u{E0001}',
        '\u{E0100}',
    ] {
        assert!(is_ignorable_for_ink(ch), "expected {ch:?} to be ignorable");
    }
    for ch in ['A', '0', '漢', 'م', '❤', '😀', '\u{0301}'] {
        assert!(
            !is_ignorable_for_ink(ch),
            "expected {ch:?} to require visible ink"
        );
    }
    assert!(cluster_needs_ink("\u{2764}\u{FE0F}"));
    assert!(!cluster_needs_ink("\u{200D}\u{FE0F}"));
}

#[test]
fn range_overrides_coalesce_adjacent_same_family_and_replace_overlap() {
    let mut overrides = Vec::new();
    upsert_range_override(&mut overrides, 0..3, 5);
    upsert_range_override(&mut overrides, 3..6, 5);
    assert_eq!(overrides, vec![(0..6, 5)]);
    upsert_range_override(&mut overrides, 6..9, 7);
    assert_eq!(overrides, vec![(0..6, 5), (6..9, 7)]);
    upsert_range_override(&mut overrides, 0..6, 8);
    assert_eq!(overrides, vec![(0..6, 8), (6..9, 7)]);
    // Partial overlap preserves unaffected left and right fragments.
    upsert_range_override(&mut overrides, 2..4, 9);
    assert_eq!(overrides, vec![(0..2, 8), (2..4, 9), (4..6, 8), (6..9, 7)]);
}
