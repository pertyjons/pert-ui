use super::*;

#[test]
fn restore_remains_busy_until_every_edge_resize_ends() -> Result<(), Box<dyn std::error::Error>> {
    let mut layout = crate::ToolWindowLayout::new(Element::new("body", Label::new("Body")));
    let none = || TargetSet {
        targets: Vec::new(),
    };
    let mut left = EdgeDivider::new(layout.link.clone(), ToolEdge::Left, DividerKind::Docked);
    // Any of an edge's dividers keeps a restore busy, also the split.
    let mut bottom = EdgeDivider::new(layout.link.clone(), ToolEdge::Bottom, DividerKind::Split);
    left.key_targets = Some(none());
    bottom.drag = Some(Drag {
        position: 0.0,
        extent: 0.0,
        targets: none(),
    });
    left.set_resizing();
    bottom.set_resizing();
    let state = ViewState::new("tool-windows")?
        .with(
            "expanded",
            WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
        )?
        .with(
            "extents",
            WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
        )?;
    left.cancel();
    assert_eq!(
        layout.restore_workspace_state(&state),
        Err(RestoreRejection::Busy)
    );
    bottom.cancel();
    assert_eq!(
        layout.restore_workspace_state(&state),
        Ok(Invalidation::Layout)
    );
    Ok(())
}
