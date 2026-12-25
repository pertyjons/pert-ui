//! Titles of narrow floating and tool windows fit beside their controls.
use pert_ui::*;

#[test]
fn a_narrow_floating_window_ends_its_title_in_an_ellipsis() {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    let title = "A very long window title that cannot fit a narrow frame";
    let window = FloatingWindow::new(&ui, "one", title, Element::new("body", Label::new("Body")))
        .position(Point::new(20.0, 20.0).unwrap())
        .unwrap()
        .initial_size(Size::from([160, 120]))
        .unwrap();
    ui.mount_tree(Element::new("layer", WindowLayer::new([window])))
        .unwrap();
    ui.flush(std::time::Duration::ZERO).unwrap();
    let snapshot = ui.inspect();
    let label = snapshot
        .components
        .iter()
        .find(|c| c.key == "label" && c.details.properties.contains_key("truncated"))
        .expect("the title reports its truncation");
    assert_eq!(
        label.details.properties["truncated"],
        InspectValue::Bool(true)
    );
    let InspectValue::Text(shown) = &label.details.properties["shown"] else {
        panic!("a truncated title reports its shown text");
    };
    assert!(shown.ends_with('…'), "{shown}");
    let window = snapshot.components.iter().find(|c| c.key == "one").unwrap();
    assert_eq!(
        window.details.semantics.as_ref().unwrap().name.as_deref(),
        Some(title),
        "the window keeps its full name"
    );
}

#[test]
fn a_narrow_tool_window_header_fits_its_title_beside_its_controls() {
    let panel = |width: f32, title: &str| {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(width, 300.0, 1.0).unwrap())
            .unwrap();
        let controller = ToolWindowController::new();
        let layout = ToolWindowLayout::new(Element::new("main", Label::new("Main")))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .controller(&controller)
            .window(ToolWindow::new(
                "files",
                title,
                Element::new("body", Label::new("Body")),
            ));
        ui.mount_tree(Element::new("tools", layout)).unwrap();
        ui.flush(ui.now()).unwrap();
        controller.toggle("files").unwrap();
        ui.flush(ui.now()).unwrap();
        ui.inspect()
            .components
            .into_iter()
            .find(|c| {
                c.details.properties.get("tool-window") == Some(&InspectValue::Text("files".into()))
            })
            .expect("the panel is mounted")
            .details
    };
    let narrow = panel(200.0, "A long tool window title");
    assert_eq!(narrow.properties["truncated"], InspectValue::Bool(true));
    let InspectValue::Text(shown) = &narrow.properties["shown"] else {
        panic!("a truncated title reports what it shows");
    };
    assert!(shown.is_empty() || shown.ends_with('…'), "{shown:?}");
    assert_eq!(
        narrow.semantics.unwrap().name.as_deref(),
        Some("A long tool window title"),
        "the full title stays the panel's name"
    );
    let wide = panel(1600.0, "A long tool window title");
    assert_eq!(wide.properties["truncated"], InspectValue::Bool(false));
    // With no room for any title, an empty one has still lost nothing.
    let squeezed = panel(40.0, "Files");
    assert_eq!(squeezed.properties["truncated"], InspectValue::Bool(true));
    assert_eq!(
        squeezed.properties["shown"],
        InspectValue::Text(String::new())
    );
    let untitled = panel(40.0, "");
    assert_eq!(untitled.properties["truncated"], InspectValue::Bool(false));
}
