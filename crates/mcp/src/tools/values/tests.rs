use super::*;

#[test]
fn long_text_is_cut_between_characters() {
    let short = "å".repeat(TEXT);
    assert_eq!(text(&short), json!(short));
    assert_eq!(text(&format!("{short}x")), json!(format!("{short}…")));
}

/// However it is nested, one component cannot fill an answer.
#[test]
fn properties_are_bounded_in_number() {
    let row = InspectValue::List(vec![InspectValue::Bool(true); ENTRIES]);
    let table = InspectValue::List(vec![row; ENTRIES]);
    let values = [("table".to_owned(), table)];
    let written = properties(values.iter().map(|(name, value)| (name, value)));
    let written = written.to_string();
    assert!(written.matches("true").count() < VALUES);
    assert!(written.matches('…').count() < 2 * ENTRIES);
}

#[test]
fn numbers_that_json_lacks_keep_their_name() {
    assert_eq!(number(0.5), json!(0.5));
    assert_eq!(number(f64::NAN), json!("NaN"));
    assert_eq!(number(f64::INFINITY), json!("inf"));
}

#[test]
fn properties_are_bounded_in_length_and_depth() {
    let long = InspectValue::List(vec![InspectValue::Bool(true); ENTRIES + 1]);
    let mut deep = InspectValue::Number(1.0);
    for _ in 0..=LEVELS {
        deep = InspectValue::List(vec![deep]);
    }
    let values = [("deep".to_owned(), deep), ("long".to_owned(), long)];
    let written = properties(values.iter().map(|(name, value)| (name, value)));
    assert_eq!(written["long"].as_array().map(Vec::len), Some(ENTRIES));
    let mut innermost = &written["deep"];
    for _ in 0..LEVELS {
        innermost = &innermost[0];
    }
    assert_eq!(innermost, "…");
}
