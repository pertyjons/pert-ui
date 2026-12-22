/// The canvas module shows that a widget needs only the `component` glob.
#[test]
fn the_canvas_imports_only_component_from_pert_ui() {
    let uses: Vec<&str> = include_str!("canvas.rs")
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//") && line.contains("pert_ui"))
        .collect();
    assert_eq!(uses, ["use pert_ui::component::*;"]);
}
