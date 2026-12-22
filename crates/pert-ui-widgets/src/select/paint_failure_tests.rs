use crate::choice_controls::faults;
use crate::*;
use std::time::Duration;

fn background(ui: &Runtime, id: &WidgetId) -> Option<[f32; 4]> {
    let inspection = ui.inspection_id(id).unwrap();
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.id == inspection)
        .and_then(|component| component.details.box_model.background?.solid_color())
}

/// The descendant of `control` (or itself) that reports a painted frame.
fn framed(ui: &Runtime, control: WidgetId) -> WidgetId {
    let mut pending = vec![control];
    while let Some(id) = pending.pop() {
        if background(ui, &id).is_some() {
            return id;
        }
        pending.extend(ui.children(&id).unwrap());
    }
    panic!("no framed anchor");
}

/// A paint that fails after the frame, at the focus ring, leaves the
/// colors of the last successful paint, for both dropdown anchors.
#[test]
fn a_failed_paint_keeps_the_anchors_previous_record() {
    for key in ["single", "multi"] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
            .unwrap();
        let choices = || [Choice::new(0_u32, "Low"), Choice::new(1, "High")];
        let single = ui.signal(0_u32);
        let several = ui.signal(vec![0_u32]);
        let control = if key == "single" {
            Select::new(&ui, single, choices()).unwrap().key(key)
        } else {
            MultiSelect::new(&ui, several, choices()).unwrap().key(key)
        };
        let root = ui.mount_tree(control).unwrap();
        ui.flush(Duration::ZERO).unwrap();
        ui.paint().unwrap();
        let anchor = framed(&ui, root);
        let before = background(&ui, &anchor);
        // A new button color and a focus ring whose stroke fails.
        let ring = Color::from_srgb8(1, 2, 3, 255);
        let button = Color::from_srgb8(91, 23, 51, 255);
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            ui.theme()
                .set_color(mode, ColorRole::FocusRing, ring)
                .unwrap();
            ui.theme()
                .set_color(mode, ColorRole::Button, button)
                .unwrap();
        }
        ui.focus(&anchor).unwrap();
        ui.flush(ui.now()).unwrap();
        let failing = faults::fail_strokes_in(ring);
        assert!(ui.paint().is_err(), "{key}: the focus ring fails");
        assert_eq!(
            background(&ui, &anchor),
            before,
            "{key}: the record is kept"
        );
        drop(failing);
        ui.paint().unwrap();
        assert_eq!(
            background(&ui, &anchor),
            Some(button.channels()),
            "{key}: a successful paint records"
        );
    }
}
