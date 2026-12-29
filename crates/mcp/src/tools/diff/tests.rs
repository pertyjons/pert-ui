use super::*;

fn seen(id: u64, value: Value) -> Seen {
    let mut value = value;
    value["id"] = id.into();
    Seen {
        id,
        around: Vec::new(),
        place: values::digest(&(&value["path"], &value["role"])),
        value,
        cut: Vec::new(),
    }
}

fn kinds(old: &[Seen], new: &[Seen]) -> (Vec<Kind>, Vec<u64>) {
    let (old, new): (Vec<_>, Vec<_>) = (old.iter().collect(), new.iter().collect());
    let (changes, gone) = compare(&old, &new, &BTreeSet::new());
    let kinds = changes.into_iter().map(|(kind, _)| kind);
    (kinds.collect(), gone.iter().map(|seen| seen.id).collect())
}

/// A component takes another's place only if both are alone there.
#[test]
fn a_replacement_is_told_from_a_coincidence() {
    let row = |path: &str, role: &str| json!({ "path": ["list", path], "role": role });
    let button = |id, path| seen(id, row(path, "Button"));
    let replaced = kinds(&[button(1, "a")], &[button(2, "a")]);
    assert_eq!(replaced, (vec![Kind::Replaced], vec![]));
    let moved = kinds(&[button(1, "a")], &[button(2, "b")]);
    assert_eq!(moved, (vec![Kind::Appeared], vec![1]));
    let other = kinds(&[button(1, "a")], &[seen(2, row("a", "Label"))]);
    assert_eq!(other, (vec![Kind::Appeared], vec![1]));
    // Two shared the place, so nobody knows which one was replaced.
    let shared = kinds(&[button(1, "a"), button(2, "a")], &[button(3, "a")]);
    assert_eq!(shared, (vec![Kind::Appeared], vec![1, 2]));
    let doubled = kinds(&[button(1, "a")], &[button(3, "a"), button(4, "a")]);
    assert_eq!(doubled, (vec![Kind::Appeared, Kind::Appeared], vec![1]));
}

#[test]
fn large_fields_are_compared_part_by_part() {
    let none = BTreeSet::new();
    let item = |name: &str, selected: bool| json!({ "name": name, "selected": selected });
    let old = json!({
        "items": [item("A", true), item("B", false)],
        "properties": { "points": [1, 2, 3], "size": { "width": 5 } },
        "value": { "number": 1, "max": 2 },
    });
    let new = json!({
        "items": [item("A", false), item("B", false)],
        "properties": { "points": [1, 2], "size": { "width": 6 } },
        "value": { "number": 2, "max": 2 },
        "disabled": true,
    });
    let found = differences(&seen(1, old), &seen(1, new), &none);
    let expected = json!({
        "disabled": { "from": null, "to": true },
        "items.0.selected": { "from": true, "to": false },
        "properties.points.length": { "from": 3, "to": 2 },
        "properties.size.width": { "from": 5, "to": 6 },
        "value": { "from": { "number": 1, "max": 2 }, "to": { "number": 2, "max": 2 } },
    });
    assert_eq!(Value::from(found), expected);

    let many = |value: u64| json!({ "properties": { "points": vec![value; DIFFERENCES + 3] } });
    let found = differences(&seen(1, many(1)), &seen(1, many(2)), &none);
    assert_eq!((found.len(), &found["more"]), (DIFFERENCES + 1, &json!(3)));
}

/// A key with a dot is not taken for two keys.
#[test]
fn a_key_that_looks_like_a_path_is_quoted() {
    let of = |value: u64| {
        let properties = json!({ "a.b": value, "a": { "b": 1, "": value } });
        seen(1, json!({ "properties": properties }))
    };
    let found = differences(&of(1), &of(2), &BTreeSet::new());
    let names: Vec<_> = found.keys().map(String::as_str).collect();
    assert_eq!(names, [r#"properties.a[""]"#, r#"properties["a.b"]"#]);
}

/// What is left out for lack of room is only counted, once.
#[test]
fn the_most_differences_hold_for_cut_fields() {
    let of = |value: u64, text: &str| Seen {
        cut: vec![("value", value)],
        ..seen(
            1,
            json!({ "items": vec![value; DIFFERENCES], "value": text }),
        )
    };
    let none = BTreeSet::new();
    for text in ["a…", "b…"] {
        let found = differences(&of(1, "a…"), &of(2, text), &none);
        assert_eq!((found.len(), &found["more"]), (DIFFERENCES + 1, &json!(1)));
    }
}

/// A long text is reported in part, and can differ in the rest.
#[test]
fn a_difference_beyond_the_report_is_not_missed() {
    let text = |whole: u64| Seen {
        cut: vec![("value", whole)],
        ..seen(1, json!({ "value": "x…" }))
    };
    let none = BTreeSet::new();
    assert!(differences(&text(1), &text(1), &none).is_empty());
    let found = differences(&text(1), &text(2), &none);
    assert_eq!(found["value"]["differs_beyond_what_is_reported"], true);
    let ignored = BTreeSet::from(["value".to_owned()]);
    assert!(differences(&text(1), &text(2), &ignored).is_empty());
}

/// What belongs to a field that is left out is left out with it.
#[test]
fn rows_are_ignored_with_their_number() -> Result<(), ToolError> {
    let of = |rows: u64| {
        let value = json!({ "items": [{ "index": 0 }], "item_count": rows, "parent": rows });
        seen(1, value)
    };
    let mut arguments = Arguments::new(json!({ "ignore": ["items", "parent"] }))?;
    let ignored = Ignored::read(&mut arguments)?;
    assert!(differences(&of(101), &of(102), &ignored.fields).is_empty());
    let found = differences(&of(101), &of(102), &BTreeSet::new());
    assert_eq!(found.len(), 2);
    Ok(())
}

/// A path that is too long to tell is ignored like one that is told.
#[test]
fn a_long_path_is_ignored_with_the_others() -> Result<(), ToolError> {
    let of = |whole: u64| Seen {
        cut: vec![("path_too_long", whole)],
        ..seen(1, json!({ "path_too_long": true }))
    };
    let short = seen(1, json!({ "path": ["a"] }));
    let mut arguments = Arguments::new(json!({ "ignore": ["path"] }))?;
    let ignored = Ignored::read(&mut arguments)?.fields;
    for (old, new) in [(of(1), of(2)), (short, of(1))] {
        assert!(differences(&old, &new, &ignored).is_empty());
        assert!(!differences(&old, &new, &BTreeSet::new()).is_empty());
    }
    Ok(())
}
