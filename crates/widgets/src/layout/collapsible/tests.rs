use super::*;

/// The open keys an accordion of this description starts with.
fn initial_open(accordion: &Accordion) -> std::collections::BTreeMap<String, bool> {
    accordion
        .keys
        .iter()
        .map(|key| (key.clone(), accordion.headers.open.contains(key)))
        .collect()
}

#[test]
fn single_mode_keeps_the_first_open_section_in_order() {
    let mut accordion = Accordion::new([
        Section::new("a", "A", Element::new("x", Label::new("x"))),
        Section::new("b", "B", Element::new("y", Label::new("y"))),
    ])
    .mode(ExpandMode::Single)
    .expanded(["b", "a", "missing"]);
    assert!(accordion.enforce());
    assert_eq!(
        initial_open(&accordion),
        std::collections::BTreeMap::from([("a".to_owned(), true), ("b".to_owned(), false)])
    );
}
