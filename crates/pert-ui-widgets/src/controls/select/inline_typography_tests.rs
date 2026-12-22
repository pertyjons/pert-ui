use super::inline::InlineSelect;
use crate::*;
use std::{cell::Cell, rc::Rc, time::Duration};

struct BaselineProbe(Rc<Cell<[f32; 3]>>);
impl Component for BaselineProbe {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(200.0, 32.0)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let measure = cx.measurement();
        let caption = measure.text("Snap", None, TextStyle::Caption)?;
        let value = measure.rich_text(
            &RichText::from("1/16").trailing_icon(Icon::ChevronDown),
            None,
            TextStyle::Body,
        )?;
        self.0.set([
            caption.first_baseline().unwrap(),
            value.first_baseline().unwrap(),
            value.size().height() - caption.size().height(),
        ]);
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        p.text("Snap", None, TextStyle::Caption)?.paint(
            p,
            crate::Point::ZERO,
            p.color(ColorRole::Warning),
        )?;
        p.rich_text(
            &RichText::from("1/16").trailing_icon(Icon::ChevronDown),
            None,
            TextStyle::Body,
        )?
        .paint(p, crate::Point::new(100.0, 0.0)?, p.color(ColorRole::Error))
    }
}

#[test]
fn inline_choice_has_a_smaller_caption_on_the_value_baseline() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(500.0, 80.0, 1.0).unwrap())
        .unwrap();
    let snap = ui.signal("1/16");
    let baselines = Rc::new(Cell::new([0.0; 3]));
    ui.mount_tree(Element::new(
        "root",
        Row::new([
            Element::new("probe", BaselineProbe(baselines.clone())),
            Element::new(
                "select",
                InlineSelect::new(&ui, snap, [Choice::new("1/16", "1/16")])
                    .unwrap()
                    .label("Snap"),
            ),
        ]),
    ))
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let palette = ui.theme().palette(ThemeMode::Dark).unwrap();
    let mut caption = None;
    let mut value = None;
    let mut reference_caption = None;
    let mut reference_value = None;
    for command in ui.paint().unwrap().commands() {
        if let DrawCommand::DrawMask {
            rect,
            paint: Paint::Solid(color),
            ..
        } = command
        {
            if *color == palette.color(ColorRole::Muted) {
                caption = Some(*rect);
            } else if *color == palette.color(ColorRole::OnSurface) {
                value = Some(value.map_or(
                    *rect,
                    |prior: Rect| {
                        if rect.x() < prior.x() { *rect } else { prior }
                    },
                ));
            } else if *color == palette.color(ColorRole::Warning) {
                reference_caption = Some(*rect);
            } else if *color == palette.color(ColorRole::Error) {
                reference_value = Some(reference_value.map_or(*rect, |prior: Rect| {
                    if rect.x() < prior.x() { *rect } else { prior }
                }));
            }
        }
    }
    let [caption_offset, value_offset, size_difference] = baselines.get();
    assert!(size_difference > 0.0, "the choice uses larger body text");
    let caption = caption.unwrap();
    let value = value.unwrap();
    let caption_base = caption.y() - reference_caption.unwrap().y() + caption_offset;
    let value_base = value.y() - reference_value.unwrap().y() + value_offset;
    assert!(
        (caption_base - value_base).abs() < 0.01,
        "caption baseline {caption_base}, value baseline {value_base}"
    );
}
