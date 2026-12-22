use super::paint_horizontal_rule;
use pert_ui::{
    Color, Component, DrawCommand, DrawError, Element, Painter, Rect, Runtime, RuntimeError,
    UpdateContext, Viewport,
};

struct NarrowRule;
impl Component for NarrowRule {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let red = Color::from_srgb8(220, 40, 40, 255);
        paint_horizontal_rule(p, Rect::new(4.0, 10.0, 0.4, 1.0)?, red);
        paint_horizontal_rule(p, Rect::new(4.0, 14.0, 12.0, 1.0)?, red);
        Ok(())
    }
}

#[test]
fn horizontal_rule_guards_short_fragments_against_wrong_axis_snapping() {
    let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    ui.set_viewport(Viewport::new(64.0, 32.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(Element::new("rule", NarrowRule)).unwrap();
    ui.flush(std::time::Duration::ZERO).unwrap();
    let scene = ui.paint().unwrap();
    let red = Color::from_srgb8(220, 40, 40, 255);
    let rects: Vec<Rect> = scene
        .commands()
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::FillRect { rect, color } if *color == red => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(rects.len(), 2);
    assert!(
        rects[0].width() < rects[0].height(),
        "short fragment must keep width < height: {:?}",
        rects[0]
    );
    assert!(
        rects[1].width() > rects[1].height(),
        "ordinary horizontal rule stays wider than tall: {:?}",
        rects[1]
    );
}
