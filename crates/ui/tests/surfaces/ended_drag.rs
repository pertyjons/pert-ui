//! A drag that another description ends lets go of the pointer, although the
//! button is still held.
use crate::support::{self, frame};
use pert_ui::testing::{Driver, HostIntegration};
use pert_ui::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn tall() -> Element {
    let line = |index: u32| Element::new(index.to_string(), Label::new("Line"));
    Element::new("tall", Column::new((0..60).map(line)))
}

/// Presses the described component at `at`, describes it again and
/// returns whether the pointer is still captured.
fn keeps_the_pointer(
    describe: impl Fn(&Signal<Length>, bool) -> Element,
    at: Point,
) -> Result<bool, Box<dyn std::error::Error>> {
    let mut ui = support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let width = Length::new(100.0)?;
    let (first, second) = (ui.signal(width), ui.signal(width));
    let root = ui.mount_tree(Element::new("root", Pages(vec![describe(&first, false)])))?;
    frame(&mut ui);
    Driver::new(&mut ui).pointer(at, PointerKind::Move)?;
    Driver::new(&mut ui).pointer(at, PointerKind::Press(PointerButton::Primary))?;
    assert!(ui.interaction_state().pointer_captured, "not pressed");
    ui.reconcile_children(&root, vec![describe(&second, true)])?;
    frame(&mut ui);
    Ok(ui.interaction_state().pointer_captured)
}

/// Gives its only child the whole window.
struct Pages(Vec<Element>);
impl Component for Pages {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
}

#[test]
fn a_turned_split_ends_the_drag_of_its_divider() -> TestResult {
    let kept = keeps_the_pointer(
        |_, turned| {
            let axis = if turned {
                SplitAxis::TopBottom
            } else {
                SplitAxis::LeftRight
            };
            let label = |key: &str| Element::new(key, Label::new("Part"));
            Element::new("split", SplitPane::new(axis, label("a"), label("b")))
        },
        Point::new(200.0, 100.0)?,
    )?;
    assert!(!kept);
    Ok(())
}

#[test]
fn a_scroll_area_with_other_axes_ends_the_drag_of_its_thumb() -> TestResult {
    let kept = keeps_the_pointer(
        |_, turned| {
            let area = ScrollArea::new(tall());
            let axes = if turned {
                ScrollAxes::Both
            } else {
                ScrollAxes::Vertical
            };
            Element::new("area", area.axes(axes))
        },
        Point::new(397.0, 10.0)?,
    )?;
    assert!(!kept);
    Ok(())
}

#[test]
fn a_rebound_property_grid_ends_the_drag_of_its_divider() -> TestResult {
    let kept = keeps_the_pointer(
        |width, _| {
            let rows = [Property::new(
                "row",
                "Row",
                Element::new("editor", Button::new("Edit", |_| Ok(()))),
            )];
            Element::new(
                "grid",
                PropertyGrid::new(rows).bind_label_width(width.clone()),
            )
        },
        Point::new(104.0, 10.0)?,
    )?;
    assert!(!kept);
    Ok(())
}
