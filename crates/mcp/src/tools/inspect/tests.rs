use super::*;

fn observation(records: Vec<Value>) -> Observation {
    Observation {
        id: 7,
        header: Map::new(),
        records,
    }
}

/// A page ends at the size limit, but always holds one component, so that
/// following the cursors ends.
#[test]
fn a_page_is_bounded_in_size_and_makes_progress() {
    let half = json!("x".repeat(PAGE_BYTES / 2));
    let large = json!("x".repeat(PAGE_BYTES * 2));
    let observation = observation(vec![half.clone(), large, half]);
    let mut start = 0;
    for expected in ["7-1", "7-2"] {
        let (page, more) = observation.page(start, PAGE);
        assert!(more);
        assert_eq!(
            page.structured["components"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(page.structured["next_cursor"], expected);
        let cursor = page.structured["next_cursor"]
            .as_str()
            .and_then(parse_cursor);
        (_, start) = cursor.expect("it is a cursor");
    }
    assert!(!observation.page(start, PAGE).1);
    // A cursor that was made up finds nothing.
    let (page, more) = observation.page(usize::MAX, PAGE);
    assert_eq!((&page.structured["components"], more), (&json!([]), false));
}
