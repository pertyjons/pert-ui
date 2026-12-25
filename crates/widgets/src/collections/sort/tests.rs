use super::*;

#[test]
fn direction_preserves_ties_and_reverses_twice() {
    let rows = [(1, 'b'), (2, 'c'), (1, 'a')];
    let up = SortDirection::Ascending;
    let down = up.reversed();
    assert_eq!(down.reversed(), up);
    let compare = |a: &(i32, char), b: &(i32, char)| a.0.cmp(&b.0);
    assert_eq!(up.sorted_by(rows, compare), [rows[0], rows[2], rows[1]]);
    assert_eq!(down.sorted_by(rows, compare), [rows[1], rows[0], rows[2]]);
    assert!(down.sorted_by([], compare).is_empty());
}
