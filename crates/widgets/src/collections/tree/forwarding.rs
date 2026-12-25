/// The names of the methods in the first `impl Component for <name>` block.
fn overrides(source: &str, name: &str) -> Vec<String> {
    let header = format!("impl Component for {name} {{");
    let start = source
        .find(&header)
        .unwrap_or_else(|| panic!("no `{header}` block"));
    // Methods of the block are indented once; its closing brace is not.
    let body = &source[start + header.len()..];
    let end = body.find("\n}").expect("the block closes");
    body[..end]
        .lines()
        .filter_map(|line| line.strip_prefix("    fn "))
        .filter_map(|rest| rest.split(['(', '<']).next())
        .map(str::to_owned)
        .collect()
}

// `Tree` embeds a `VirtualList` and forwards by hand. A method the list
// overrides and the tree does not forward silently loses that behavior,
// which is how drag and drop first went missing here.
#[test]
fn every_list_override_is_forwarded() {
    let list = overrides(include_str!("../virtual_list/behavior.rs"), "VirtualList");
    assert!(
        list.iter().any(|name| name == "drag_event"),
        "the list's overrides were not found: {list:?}"
    );
    let tree = include_str!("../tree.rs");
    let header = "impl Component for Tree {";
    let block = &tree[tree.find(header).expect("the tree's block")..];
    let block = &block[..block.find("\n}").expect("the block closes")];
    let missing: Vec<_> = list
        .iter()
        .filter(|name| !block.contains(&format!("self.list.{name}(")))
        .collect();
    assert!(
        missing.is_empty(),
        "`Tree` does not forward these `VirtualList` overrides: {missing:?}"
    );
}
