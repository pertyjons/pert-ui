use super::*;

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
