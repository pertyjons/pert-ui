//! What the gallery teaches: the code beside the examples, the workbenches
//! and the lessons.
use super::support::*;
use pert_ui::prelude::*;
use pert_ui::testing::*;
use pert_ui::{ComponentInspection, InspectValue};

/// The code shown below `root`.
fn code(ui: &Runtime, root: &WidgetId) -> Option<String> {
    let lines = ui.find_descendant(root, "code-lines").unwrap()?;
    let id = ui.inspection_id(&lines).unwrap();
    ui.inspect()
        .components
        .into_iter()
        .find(|item| item.id == id)
        .and_then(|item| match item.details.properties.get("code") {
            Some(InspectValue::Text(code)) => Some(code.clone()),
            _ => None,
        })
}
fn below(ui: &Runtime, root: &WidgetId) -> Vec<WidgetId> {
    let mut found = vec![root.clone()];
    let mut next = 0;
    while next < found.len() {
        found.extend(ui.children(&found[next]).unwrap());
        next += 1;
    }
    found
}
fn component(ui: &Runtime, id: &WidgetId) -> ComponentInspection {
    let id = ui.inspection_id(id).unwrap();
    ui.inspect()
        .components
        .into_iter()
        .find(|item| item.id == id)
        .unwrap()
}

#[test]
fn every_example_has_a_listing_of_its_own_source() {
    let _ = crate::card::places::take();
    let _gallery = mounted();
    let places = crate::card::places::take();
    assert!(places.len() > 60, "only {} examples", places.len());
    for place in places {
        let code = crate::code::listing(place).unwrap_or_default();
        assert!(code.contains("Column::new("), "{place}: {code:?}");
        assert!(
            !code.contains("= section(") && !code.contains("Ok(section("),
            "{place} shows the gallery's own frame: {code}"
        );
        let balanced =
            |open: char, close: char| code.matches(open).count() == code.matches(close).count();
        assert!(balanced('{', '}') && balanced('[', ']'), "{place}: {code}");
    }
}

#[test]
fn a_listing_is_cut_only_when_it_is_unfolded_and_schedules_nothing() {
    let (mut ui, root) = mounted();
    for key in ["sections", "menus", "collections", "meters"] {
        open(&mut ui, &root, key);
        let view = page(&ui, &root, key);
        let card = below(&ui, &view)
            .into_iter()
            .find(|id| ui.key(id).unwrap() == "source-code")
            .unwrap_or_else(|| panic!("page {key} shows no source"));
        assert_eq!(code(&ui, &card), None, "page {key}: nothing is cut unasked");
        let outcome = ui.reveal(&find(&ui, &card, "listing")).unwrap();
        assert!(outcome.is_revealed(), "page {key}: {outcome:?}");
        settle(&mut ui);
        assert!(
            code(&ui, &card).unwrap().contains("Column::new("),
            "page {key}"
        );
        assert!(ui.validation_report().issues.is_empty(), "page {key}");
        assert!(ui.next_deadline().is_none(), "page {key}");
    }
}

#[test]
fn a_listing_holds_the_values_and_helpers_the_example_uses() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "controls");
    let card = find(&ui, &page(&ui, &root, "controls"), "boolean");
    let listing = find(&ui, &card, "listing");
    assert!(ui.reveal(&listing).unwrap().is_revealed());
    settle(&mut ui);
    let shown = code(&ui, &card).unwrap();
    assert!(
        shown.starts_with("let enabled = ui.signal(true);"),
        "{shown}"
    );
    assert!(
        shown.contains("Toggle::new(enabled.clone(), \"Enabled\")"),
        "{shown}"
    );
    assert!(
        !shown.contains("RadioGroup"),
        "another example's code: {shown}"
    );
    open(&mut ui, &root, "chips");
    let card = find(&ui, &page(&ui, &root, "chips"), "chip-section");
    let listing = find(&ui, &card, "listing");
    assert!(ui.reveal(&listing).unwrap().is_revealed());
    settle(&mut ui);
    let shown = code(&ui, &card).unwrap();
    for part in ["fn tag_editor(", "const TAGS:", "let tags = ui.signal("] {
        assert!(shown.contains(part), "{part} is missing from {shown}");
    }
    // The explanation is on the page already and is no part of the example.
    assert!(!shown.contains("Static chips take no Tab stop"), "{shown}");
    assert!(
        shown.contains("Column::new([\n    Element::new(\n        \"static-chips\""),
        "{shown}"
    );
}

#[test]
fn a_workbench_changes_the_preview_and_the_code_together() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "buttons");
    let bench = find(&ui, &root, "bench-button");
    let button = |ui: &Runtime| component(ui, &find(ui, &bench, "save"));
    assert!(!button(&ui).details.semantics.unwrap().disabled);
    let enabled = find(&ui, &bench, "bench-enabled");
    let save = find(&ui, &bench, "save");
    click(&mut ui, &save);
    assert_eq!(text(&ui, "bench-result")[0], "Pressed 1 times.");
    click(&mut ui, &enabled);
    settle(&mut ui);
    assert!(button(&ui).details.semantics.unwrap().disabled);
    let shown = code(&ui, &bench).unwrap();
    assert!(shown.contains("\n    .disabled()"), "{shown}");
    let field = find(&ui, &find(&ui, &bench, "bench-text"), "control");
    let mut driver = Driver::new(&mut ui);
    driver.replace_text(&field, "Store \"it\"").unwrap();
    driver.settle().unwrap();
    let name = button(&ui).details.semantics.unwrap().name;
    assert_eq!(name.as_deref(), Some("Store \"it\""));
    let shown = code(&ui, &bench).unwrap();
    assert!(
        shown.contains(r#"Button::new("Store \"it\"", move"#),
        "{shown}"
    );
    assert!(ui.validation_report().issues.is_empty());
}

/// Every workbench's code, compiled as part of these tests.
#[rustfmt::skip]
mod recipes;

/// The module `recipes` is what the workbenches show today. A workbench whose
/// code changed regenerates it: `GALLERY_RECIPES=overwrite cargo test -p
/// pert-ui-gallery recipes`, and the next build compiles the result.
#[test]
fn the_compiled_recipes_are_the_ones_shown() {
    let mut expected = String::from(
        "// Generated from the workbenches; see tests/teaching.rs.\n\
         #![allow(dead_code, unused_imports, unused_variables)]\n\
         use pert_ui::parameter::*;\nuse pert_ui::prelude::*;\nuse pert_ui::windowing::*;\n",
    );
    for (name, code) in crate::pages::bench::recipes() {
        let argument = if name.starts_with("label") {
            ", text: &str"
        } else {
            ""
        };
        expected.push_str(&format!(
            "\nfn {name}(ui: &mut Runtime{argument}) -> Result<Element, AppError> {{\nlet element = {{\n{code}\n}};\nOk(element)\n}}\n"
        ));
    }
    if std::env::var("GALLERY_RECIPES").is_ok_and(|mode| mode == "overwrite") {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/teaching/recipes.rs");
        std::fs::write(path, &expected).unwrap();
        return;
    }
    let compiled = include_str!("teaching/recipes.rs").replace("\r\n", "\n");
    assert!(
        compiled == expected,
        "the workbenches' code changed; regenerate it as this test says"
    );
}

#[test]
fn the_first_lesson_shows_the_function_that_built_its_result() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "compose");
    let lesson = find(&ui, &root, "compose-lesson");
    let steps = find(&ui, &lesson, "compose-step");
    for (index, part) in [
        "Label::new(\"Hello\")",
        "Column::new([",
        "Group::titled(\"Hello\"",
        "Element::spacer(\"space\")",
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            ui.focus(&steps).unwrap();
            press(&mut ui, KeyCode::ArrowRight);
            settle(&mut ui);
        }
        let shown = code(&ui, &lesson).unwrap();
        assert!(shown.starts_with("fn step_"), "{shown}");
        assert!(shown.contains(part), "step {index}: {shown}");
    }
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_second_lesson_adds_and_removes_guests() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "remember");
    let card = find(&ui, &root, "guests");
    let add = find(&ui, &card, "add-guest");
    let field = find(&ui, &card, "guest-name");
    let disabled = |ui: &Runtime| component(ui, &add).details.semantics.unwrap().disabled;
    assert!(disabled(&ui), "an empty name cannot be added");
    Driver::new(&mut ui).replace_text(&field, "Ada").unwrap();
    settle(&mut ui);
    assert!(disabled(&ui), "nobody is on the list twice");
    Driver::new(&mut ui).replace_text(&field, "Linus").unwrap();
    settle(&mut ui);
    click(&mut ui, &add);
    assert_eq!(text(&ui, "guest-count"), ["3 on the list"]);
    let chip = find(&ui, &card, "Linus");
    ui.focus(&chip).unwrap();
    press(&mut ui, KeyCode::Delete);
    assert_eq!(text(&ui, "guest-count"), ["2 on the list"]);
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_third_lesson_s_rating_works_by_pointer_and_keyboard_and_shows_its_parts() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "build");
    let rating = find(&ui, &root, "rating");
    assert_eq!(text(&ui, "rating-text"), ["3 of 5"]);
    let [x, y, width, height] = ui.bounds(&rating).unwrap().unwrap().values();
    let last = Point::new(x + width - 4.0, y + height / 2.0).unwrap();
    pointer_click(&mut ui, last);
    settle(&mut ui);
    assert_eq!(text(&ui, "rating-text"), ["5 of 5"]);
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(text(&ui, "rating-text"), ["5 of 5"]);
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(text(&ui, "rating-text"), ["4 of 5"]);
    let lesson = find(&ui, &root, "build-lesson");
    let next = find(&ui, &lesson, "build-next");
    for part in [
        "struct Rating {",
        "fn update(",
        "fn measure(",
        "fn paint(",
        "fn pointer_input(",
        "fn keyboard_event(",
        "fn inspect(",
        "fn use_rating(",
    ] {
        let shown = code(&ui, &lesson).unwrap();
        assert!(shown.contains(part), "{part} is missing from {shown}");
        if part != "fn use_rating(" {
            click(&mut ui, &next);
            settle(&mut ui);
        }
    }
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}
