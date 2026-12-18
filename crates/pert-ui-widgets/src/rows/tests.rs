use super::*;
use crate::{Label, ListSelection, Runtime, SelectionMode, TreeController};
use std::cell::Cell;

#[test]
fn views_share_non_clone_records_and_preserve_display_order() {
    struct Record(u32, &'static str);
    let owner = Rc::new(vec![
        Record(8, "B"),
        Record(1, "A"),
        Record(4, "A"),
        Record(2, "B"),
    ]);
    let data = DataSource::from_owner(owner.clone(), |items| items.as_slice());
    let sorted = data.sorted_by(SortDirection::Ascending, |a, b| {
        a.1.cmp(b.1).then(b.0.cmp(&a.0))
    });
    let keys = |data: &DataSource<Record>| data.iter().map(|item| item.0).collect::<Vec<_>>();
    assert_eq!(keys(&data), [8, 1, 4, 2]);
    assert_eq!(keys(&sorted), [4, 1, 8, 2]);
    assert_eq!(data, data.clone());
    assert_ne!(data, sorted);
    let groups = sorted.filtered(|row| row.0 > 1).grouped_by(|row| row.1);
    assert_eq!(groups[0].0, "A");
    assert_eq!(keys(&groups[0].1), [4]);
    assert_eq!(groups[1].0, "B");
    assert_eq!(keys(&groups[1].1), [8, 2]);
    let position = groups[1].1.index_by(|item| item.0.to_string()).unwrap()["2"];
    assert!(std::ptr::eq(groups[1].1.get(position).unwrap(), &owner[3]));
    assert!(groups[1].1.get(2).is_none());
    drop(data);
    drop(sorted);
    assert_eq!(Rc::strong_count(&owner), 2);
    drop(groups);
    assert_eq!(Rc::strong_count(&owner), 1);
}

#[test]
fn search_and_list_queries_never_build_controls() {
    let calls = Rc::new(Cell::new(0));
    let built = calls.clone();
    let data = DataSource::new([42u32, 9]);
    let matcher = FilterMatcher::substring();
    assert_eq!(data.matching(" ", &matcher), data);
    assert!(data.matching("9", &matcher).is_empty());
    let data = data
        .search_text(|_| String::new())
        .search_text(|id| format!("ID {id}"));
    let matches = data.matching(" id 9 ", &matcher);
    assert_eq!(matches.get(0), Some(&9));
    let rows = data.list_rows(u32::to_string, move |_| {
        built.set(built.get() + 1);
        Label::new("row")
    });
    assert_eq!(rows.text(0).as_deref(), Some("ID 42"));
    assert_eq!(rows.index_of("9"), Some(1));
    assert_eq!(rows.key(2), None);
    assert_eq!(rows.text(2), None);
    assert!(rows.build(2).is_none());
    assert_eq!(calls.get(), 0);
    assert!(rows.build(0).is_some());
    assert_eq!(calls.get(), 1);
}

#[test]
fn keys_and_hierarchy_are_validated_without_building_nodes() {
    let forest = |items: Vec<(&'static str, Option<&'static str>)>| {
        DataSource::new(items).tree_rows(
            |row| row.0.to_owned(),
            |row| row.1.map(str::to_owned),
            |_| -> Label { panic!("built a node") },
        )
    };
    assert!(matches!(
        forest(vec![(" ", None)]),
        Err(DataTreeError::Key(LayoutError::BlankKey))
    ));
    assert!(
        matches!(forest(vec![("a",None),("a",None)]),Err(DataTreeError::Key(LayoutError::DuplicateKey(key))) if key=="a")
    );
    assert!(
        matches!(forest(vec![("a",Some("absent"))]),Err(DataTreeError::Key(LayoutError::UnknownKey(key))) if key=="absent")
    );
    assert!(matches!(forest(vec![("a",Some("a"))]),Err(DataTreeError::Cycle(key)) if key=="a"));
    assert!(matches!(
        forest(vec![("c", Some("a")), ("a", Some("b")), ("b", Some("a"))]),
        Err(DataTreeError::Cycle(key)) if key == "a" || key == "b"
    ));
    assert!(forest(Vec::new()).is_ok());
}

#[test]
fn tree_filter_reads_collapsed_children_declared_before_parents() {
    let ui = Runtime::new();
    let forest = DataSource::new([("a", Some("p")), ("b", Some("p")), ("p", None)])
        .search_text(|row| row.0.to_owned())
        .tree_rows(
            |row| row.0.to_owned(),
            |row| row.1.map(str::to_owned),
            |row| Label::new(row.0),
        )
        .unwrap();
    let state =
        TreeController::new(&ui, ListSelection::new(&ui, SelectionMode::Single), forest).unwrap();
    let result = state.filter("a", &FilterMatcher::substring()).unwrap();
    assert_eq!(result.counts.total, 3);
    assert_eq!(result.counts.shown, 1);
}

#[test]
fn projections_preserve_ties_and_reject_invalid_index_keys() {
    let rows = DataSource::new([(1, "A"), (2, "B"), (3, "B")])
        .sorted_by(SortDirection::Descending, |a, b| a.1.cmp(b.1));
    let options = rows.choices(|row| row.0, |row| row.1);
    assert_eq!(
        options.iter().map(|item| *item.value()).collect::<Vec<_>>(),
        [2, 3, 1]
    );
    let picks = rows.pick_items(|row| row.0.to_string(), |row| row.1);
    assert_eq!(
        picks
            .iter()
            .map(|item| item.key.as_str())
            .collect::<Vec<_>>(),
        ["2", "3", "1"]
    );
    let seen = std::cell::RefCell::new(Vec::new());
    let fields = rows.properties(
        |row| row.0.to_string(),
        |row| row.1,
        |row| {
            seen.borrow_mut().push(row.0);
            Element::new("editor", Label::new(row.1))
        },
    );
    assert_eq!(fields.len(), 3);
    assert_eq!(*seen.borrow(), [2, 3, 1]);
    assert_eq!(rows.index_by(|_| String::new()), Err(LayoutError::BlankKey));
    assert_eq!(
        rows.index_by(|row| row.1.to_owned()),
        Err(LayoutError::DuplicateKey("B".to_owned()))
    );
}
