use super::*;

#[test]
fn single_mode_keeps_the_first_open_section_in_order() {
    let mut accordion = Accordion::new([
        Section::new("a", "A", Element::new("x", Label::new("x"))),
        Section::new("b", "B", Element::new("y", Label::new("y"))),
    ])
    .mode(ExpandMode::Single)
    .expanded(["b", "a", "missing"]);
    let order = accordion.order();
    assert!(accordion.enforce(&order));
    assert_eq!(
        initial_open(&accordion),
        std::collections::BTreeMap::from([("a".to_owned(), true), ("b".to_owned(), false)])
    );
}
