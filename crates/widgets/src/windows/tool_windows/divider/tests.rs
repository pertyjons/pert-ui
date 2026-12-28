use super::*;

#[test]
fn restore_remains_busy_until_every_edge_resize_ends() -> Result<(), Box<dyn std::error::Error>> {
    let mut layout = crate::ToolWindowLayout::new(Element::new("body", Label::new("Body")));
    let mut left = EdgeDivider::new(layout.link.clone(), ToolEdge::Left, DividerKind::Docked);
    // Any of an edge's dividers keeps a restore busy, also the split.
    let mut bottom = EdgeDivider::new(layout.link.clone(), ToolEdge::Bottom, DividerKind::Split);
    left.begin(None);
    bottom.begin(Some((0.0, 0.0)));
    let state = ViewState::new("tool-windows")?
        .with(
            "expanded",
            WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
        )?
        .with(
            "extents",
            WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
        )?;
    left.end(false);
    assert_eq!(
        layout.restore_workspace_state(&state),
        Err(RestoreRejection::Busy)
    );
    bottom.end(false);
    assert_eq!(
        layout.restore_workspace_state(&state),
        Ok(Invalidation::Layout)
    );
    Ok(())
}
