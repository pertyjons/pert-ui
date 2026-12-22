#[test]
fn tree_rows_resolve_sorted_keys_in_the_filtered_view() {
    let records = crate::DataSource::new([
        ("a", Some("p")),
        ("x", None),
        ("p", None),
        ("b", Some("p")),
        ("q", None),
    ])
    .search_text(|row| format!("node {}", row.0));
    let tree = |view: crate::DataSource<(&'static str, Option<&'static str>)>| {
        view.tree_rows(
            |row| row.0.to_owned(),
            |row| row.1.map(str::to_owned),
            |_| -> crate::Label { panic!("built a node") },
        )
    };
    let sorted = records
        .filtered(|row| row.0 != "x")
        .sorted_by(crate::SortDirection::Descending, |a, b| a.0.cmp(b.0));
    let source = tree(sorted.clone()).unwrap();
    assert_eq!(source.0.roots(), ["q", "p"]);
    assert_eq!(source.0.children("p"), ["b", "a"]);
    assert_eq!(source.0.text("b").as_deref(), Some("node b"));
    assert!(
        matches!(tree(sorted.filtered(|row| row.0 != "p")), Err(crate::DataTreeError::Key(crate::LayoutError::UnknownKey(k))) if k == "p")
    );
}
