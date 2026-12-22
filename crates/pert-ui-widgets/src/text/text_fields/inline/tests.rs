use super::*;
use std::{cell::Cell, rc::Rc, time::Duration};

struct BaselineProbe(Rc<Cell<[f32; 3]>>);
impl Component for BaselineProbe {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let m = cx.measurement();
        self.0.set([
            m.text("CPU", None, TextStyle::Caption)?
                .first_baseline()
                .unwrap(),
            m.text("42", None, TextStyle::Monospace)?
                .first_baseline()
                .unwrap(),
            m.text("ms", None, TextStyle::Monospace)?
                .first_baseline()
                .unwrap(),
        ]);
        Ok(())
    }
}

/// The value area leaves the unit suffix and the theme's icon gap, which
/// grows with density, instead of a fixed four pixels.
#[test]
fn the_editor_area_reserves_the_suffix_and_the_density_gap() {
    let ui = crate::noto_runtime();
    let mut field = InlineField::<f64>::new(true);
    field.suffix = "ms".into();
    field.slot.set(Some(rect(10.0, 0.0, 100.0, 20.0).unwrap()));
    let suffix = Size::new(14.0, 12.0).unwrap();
    let mut widths = Vec::new();
    for density in [Density::Compact, Density::Comfortable] {
        let gap = ui
            .theme()
            .metrics(density)
            .unwrap()
            .metric(MetricRole::IconGap);
        field.editor_area(suffix, gap, 12.0, 9.0).unwrap();
        let area = field.editor.area.get().unwrap();
        assert_eq!(area.width(), 100.0 - 14.0 - gap);
        widths.push(area.width());
    }
    assert!(widths[1] < widths[0]);
}

#[test]
fn caption_value_and_unit_share_a_painted_baseline() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(crate::Viewport::new(400.0, 80.0, 1.0).unwrap())
        .unwrap();
    let value = ui.signal("42".to_owned());
    let baselines = Rc::new(Cell::new([0.0; 3]));
    let root = ui
        .mount_tree(Element::new(
            "root",
            crate::Row::new([
                Element::new("probe", BaselineProbe(baselines.clone())),
                Element::new(
                    "readout",
                    crate::InlineReadout::new(value.read_only())
                        .label("CPU")
                        .unit("ms"),
                ),
            ]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let palette = ui.theme().palette(crate::ThemeMode::Dark).unwrap();
    let mut caption = None;
    let mut values = Vec::new();
    let scene = ui.paint().unwrap();
    for command in scene.commands() {
        if let crate::DrawCommand::DrawMask {
            rect,
            paint: crate::Paint::Solid(color),
            ..
        } = command
        {
            if *color == palette.color(ColorRole::Muted) {
                caption = Some(*rect);
            } else if *color == palette.color(ColorRole::OnSurface) {
                values.push(*rect);
            }
        }
    }
    values.sort_by(|a, b| a.x().total_cmp(&b.x()));
    assert_eq!(values.len(), 2, "value and unit are separate masks");
    let caption = caption.unwrap();
    let [caption_offset, value_offset, unit_offset] = baselines.get();
    let caption_base = caption.y() + caption_offset;
    let value_base = values[0].y() + value_offset;
    let unit_base = values[1].y() + unit_offset;
    assert!((caption_base - value_base).abs() < 0.01);
    assert!((value_base - unit_base).abs() < 0.01);

    let readout = ui.children(&root).unwrap()[1].clone();
    ui.focus(&readout).unwrap();
    ui.key_input(KeyCode::F2, crate::KeyAction::Press).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let scene = ui.paint().unwrap();
    let editing_value = scene.commands().iter().find_map(|command| match command {
        crate::DrawCommand::DrawMask {
            rect,
            paint: crate::Paint::Solid(color),
            ..
        } if *color == palette.color(ColorRole::OnSurface) && rect.x() < values[1].x() => {
            Some(*rect)
        }
        _ => None,
    });
    let editing_value = editing_value.unwrap();
    assert!(
        (editing_value.y() + value_offset - caption_base).abs() < 0.5,
        "draft text leaves the inline baseline: editing={editing_value:?}, value_offset={value_offset}, caption_base={caption_base}"
    );
}
