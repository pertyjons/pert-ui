use super::*;
use pert_ui::{InspectValue, KeyAction, KeyCode, Viewport};
use std::time::Duration;

#[test]
fn a_sheet_gives_every_card_the_same_width_up_to_its_limit() {
    for (window, expected) in [(500.0, 500.0), (1500.0, PAGE_WIDTH)] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(window, 400.0, 1.0).unwrap())
            .unwrap();
        let cards = ["a", "b"].map(|key| Group::new(label("body", key)).key(key));
        let root = ui
            .mount_tree(ScrollArea::new(Sheet::new(cards).key("sheet")).key("root"))
            .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        for key in ["a", "b"] {
            let card = ui.find(&root, &["sheet", key]).unwrap().unwrap();
            let width = ui.bounds(&card).unwrap().unwrap().width();
            assert!((width - expected).abs() < 20.0, "{key} is {width} wide");
        }
    }
}

#[test]
fn a_long_introduction_shows_whole_sentences_and_continues_behind_a_header() {
    let long = format!(
        "First sentence. Second one. {}Final remark.",
        "More about it. ".repeat(20)
    );
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(600.0, 400.0, 1.0).unwrap())
        .unwrap();
    let root = ui
        .mount_tree(Column::new([intro("long", &long), intro("short", "Only this.")]).key("root"))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let shown = |ui: &Runtime| -> Vec<String> {
        ui.inspect()
            .components
            .into_iter()
            .filter(|component| component.visible)
            .filter_map(|component| match component.details.properties.get("text") {
                Some(InspectValue::Text(text)) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    };
    let before = shown(&ui);
    assert!(before.iter().any(|text| text == "Only this."), "{before:?}");
    let lead = before
        .iter()
        .find(|text| text.starts_with("First sentence. Second one."))
        .expect("the lead");
    assert!(lead.len() <= 180 && lead.ends_with('.'), "{lead}");
    // The rest is behind the header until it is opened, and none is lost.
    let hidden = |texts: &[String]| !texts.iter().any(|text| text.contains("Final remark."));
    assert!(hidden(&before), "{before:?}");
    let more = ui.find(&root, &["long", "more"]).unwrap().unwrap();
    ui.focus(&more).unwrap();
    for action in [KeyAction::Press, KeyAction::Release] {
        ui.key_input(KeyCode::Enter, action).unwrap();
    }
    ui.flush(Duration::ZERO).unwrap();
    let after = shown(&ui);
    assert!(!hidden(&after), "{after:?}");
    let rest = after
        .iter()
        .find(|text| text.ends_with("Final remark."))
        .expect("the rest");
    assert_eq!(format!("{lead} {rest}"), long);
}
