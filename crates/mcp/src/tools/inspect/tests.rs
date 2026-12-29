use super::*;

fn seen(value: Value) -> Seen {
    Seen {
        id: 0,
        around: Vec::new(),
        value,
        cut: Vec::new(),
    }
}

fn observation(records: Vec<Value>) -> Observation {
    Observation {
        id: 7,
        header: Map::new(),
        seeing: Arc::new(Seeing {
            filter: Filter::default(),
            sections: Sections {
                geometry: false,
                items: false,
                properties: false,
            },
        }),
        seen: records.into_iter().map(seen).collect(),
        complete: true,
        changes: None,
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
        let page = observation.page(start, PAGE);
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
    let last = observation.page(start, PAGE).structured;
    assert!(last.get("next_cursor").is_none());
    // A cursor that was made up finds nothing.
    let page = observation.page(usize::MAX, PAGE).structured;
    assert_eq!(page["components"], json!([]));
    assert!(page.get("next_cursor").is_none());
}
