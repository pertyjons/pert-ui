use super::*;
use std::collections::BTreeMap;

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

/// Nor by long texts or names.
#[test]
fn properties_and_rows_are_bounded_in_size() {
    let long = "x".repeat(TEXT);
    let named = |index: usize| format!("{index}{long}");
    let values = (0..ENTRIES).map(|index| (named(index), InspectValue::Text(long.clone())));
    let values: std::collections::BTreeMap<_, _> = values.collect();
    let written = properties(&values).to_string();
    assert!(written.len() < BYTES + 3 * TEXT, "{}", written.len());

    let row = |index: usize| SemanticItem::new(named(index));
    let rows: Vec<_> = (0..ENTRIES).map(row).collect();
    let mut record = Map::new();
    items(&mut record, &rows);
    assert_eq!(record["item_count"], ENTRIES);
    let written = record["items"].as_array().map(Vec::len);
    assert!(written.is_some_and(|written| (30..50).contains(&written)));
    assert!(cut_items(&rows).is_some());
}

/// Only what is left out needs a number, and a place is rounded in it.
#[test]
fn rows_that_are_told_in_full_are_not_cut() {
    let at = |x: f32| {
        let mut row = SemanticItem::new("Row");
        row.bounds = Some([x, 0.0, 10.0, 10.0]);
        row
    };
    assert_eq!(cut_items(&[at(10.001)]), None);
    let many = |x: f32| cut_items(&vec![at(x); ENTRIES + 1]);
    assert_eq!(many(10.001), many(10.004));
    assert_ne!(many(10.0), many(11.0));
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

/// Two names that begin alike, and one that looks like what is left out, keep
/// their own values.
#[test]
fn names_that_are_cut_stay_apart() {
    let long = |end: &str| format!("{}{end}", "n".repeat(TEXT));
    let names = [long("a"), long("b"), "…".to_owned()];
    let values: BTreeMap<_, _> = (1..)
        .map(|number| InspectValue::Number(f64::from(number)))
        .zip(names)
        .map(|(value, name)| (name, value))
        .collect();
    let all = properties(&values);
    let all = all.as_object().map(Map::len);
    assert_eq!(all, Some(3));

    // The mark at the end replaces nothing either.
    let text = InspectValue::Text("t".repeat(TEXT));
    let mut values: BTreeMap<_, _> = (0..90).map(|n| (format!("{n:02}"), text.clone())).collect();
    values.insert("…".into(), InspectValue::Bool(true));
    let some = properties(&values);
    assert!(some.get("…").is_none(), "it had no room");
    assert_eq!(some["……"], "…");
}

/// The limit is on what is written.
#[test]
fn rows_are_measured_in_bytes() {
    for text in ["🎵", "\u{1}"] {
        let row = SemanticItem::new(text.repeat(TEXT));
        let mut record = Map::new();
        items(&mut record, &vec![row; 40]);
        let written = Value::from(record).to_string().len();
        assert!(written < BYTES + 5000, "{written}");
    }
    assert_eq!(size("a\"\n\u{1}å"), r#"a\"\n\u0001å"#.len());
}

/// Of many rows the first are told, and a change in any of them counts, except
/// for where it is and what is never told.
#[test]
fn the_rows_that_were_looked_for_are_told_within_bounds() {
    let row = |name: String| SemanticItem::new(name);
    let found = |items: &[SemanticItem]| {
        let found = Matching::of(items.iter().enumerate());
        let cut = found.cut;
        let mut record = Map::new();
        found.report(&mut record);
        (Value::from(record), cut)
    };
    let mut items: Vec<_> = (0..12).map(|index| row(format!("Row {index}"))).collect();
    let (few, cut) = found(&items[..10]);
    assert_eq!((few.get("matching_item_count"), cut), (None, None));
    let (many, cut) = found(&items);
    assert_eq!(many["matching_items"].as_array().map(Vec::len), Some(10));
    assert_eq!(many["matching_item_count"], 12);
    items[11].bounds = Some([1.0, 2.0, 3.0, 4.0]);
    items[11].description = Some("Help".into());
    assert_eq!(found(&items), (many, cut));
    items[11].disabled = true;
    assert_ne!(found(&items).1, cut);

    let long: Vec<_> = (0..3).map(|_| row("\u{1}".repeat(2000))).collect();
    let (told, cut) = found(&long);
    assert_eq!(told["matching_items"].as_array().map(Vec::len), Some(1));
    assert_eq!(told["matching_item_count"], 3);
    assert!(cut.is_some());
    assert_eq!(found(&[]), (json!({}), None));
}

#[test]
fn numbers_are_as_short_as_they_were_written() {
    let written = |value: f64| number(value).to_string();
    for (value, text) in [
        (4.0, "4"),
        (-0.0, "0"),
        (-7.0, "-7"),
        // Not taken for a number of 32 bits.
        (f64::from(0.8_f32), "0.800000011920929"),
        (3.0 / 4096.0, "0.000732421875"),
        (0.1, "0.1"),
        (1.0 / 3.0, "0.3333333333333333"),
        (9_007_199_254_740_991.0, "9007199254740991"),
        (9_007_199_254_740_992.0, "9007199254740992"),
        (-1e18, "-1000000000000000000"),
        (i64::MIN as f64, "-9223372036854775808"),
        (-(i64::MIN as f64), "9.223372036854776e+18"),
        (1e19, "1e+19"),
        (f64::NAN, "\"NaN\""),
    ] {
        assert_eq!(written(value), text);
    }
    for (value, text) in [
        (4.0, "4"),
        (0.8, "0.8"),
        (1.0 / 3.0, "0.33333334"),
        (f32::INFINITY, "\"inf\""),
    ] {
        assert_eq!(single(value).to_string(), text);
    }
}
