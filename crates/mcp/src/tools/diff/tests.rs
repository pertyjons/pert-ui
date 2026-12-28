use super::*;

fn seen(id: u64, value: Value) -> Seen {
    let mut value = value;
    value["id"] = id.into();
    Seen {
        id,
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
