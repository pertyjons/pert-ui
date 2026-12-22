use super::*;

#[test]
fn pick_visible_links_only_within_the_hit_tolerance() {
    let mut doc = Diagram {
        next_id: 1,
        ..Diagram::default()
    };
    let a = doc.add_node(NodeShape::Box, 0.0, 0.0, "A").unwrap();
    let b = doc.add_node(NodeShape::Box, 0.0, 0.0, "B").unwrap();
    let id = doc.connect(a, b).unwrap();
    let center = doc.node(a).unwrap().rect().center();
    assert_eq!(doc.edge_at(center, 5.0), None);
    doc.node_mut(b).unwrap().x += 400.0;
    assert_eq!(
        doc.edge_at(center.offset(200.0, 5.0).unwrap(), 5.0),
        Some(id)
    );
    assert_eq!(doc.edge_at(center.offset(200.0, 5.1).unwrap(), 5.0), None);
}
