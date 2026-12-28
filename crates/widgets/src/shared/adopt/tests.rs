use super::{SameSource, adopt, adopt_source};
use crate::TextSource;

#[test]
fn adopting_an_equal_value_changes_nothing() {
    let mut mine = 1;
    assert!(!adopt(&mut mine, 1));
    assert!(adopt(&mut mine, 2));
    assert_eq!(mine, 2);
}

#[test]
fn optional_sources_are_the_same_when_both_are_absent_or_equal() {
    let text = |text: &str| Some(TextSource::from(text));
    assert!(None::<TextSource>.is_same(&None));
    assert!(text("a").is_same(&text("a")));
    assert!(!text("a").is_same(&None));
    assert!(!None.is_same(&text("a")));
    let mut mine = text("a");
    assert!(!adopt_source(&mut mine, text("a")));
    assert!(adopt_source(&mut mine, None));
    assert!(mine.is_none());
}
