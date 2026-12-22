use super::*;

#[test]
fn equal_fields_use_line_identity_in_the_requested_direction() {
    let line = |id| Entry {
        id: LineId(id),
        time: String::new(),
        level: Level::Info,
        source: "app".into(),
        message: "same".into(),
    };
    let (a, b) = (line(1), line(2));
    for (direction, expected) in [
        (SortDirection::Ascending, Ordering::Less),
        (SortDirection::Descending, Ordering::Greater),
    ] {
        let sort = TableSort {
            column: "message".into(),
            direction,
        };
        assert_eq!(compare(Some(&sort), &a, &b), expected);
    }
}
