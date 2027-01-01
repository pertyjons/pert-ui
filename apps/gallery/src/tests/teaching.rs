//! What the gallery teaches: the code beside the examples, the workbenches
//! and the lessons.
use super::support::*;
use pert_ui::prelude::*;
use pert_ui::testing::*;
use pert_ui::{
    Clipboard, ClipboardError, ComponentInspection, InspectValue, TextCommand, TextCommandOutcome,
};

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
        let (doc, decorations) = crate::code::source_document(&code, None)
            .unwrap_or_else(|error| panic!("{place}: {error}"));
        assert_eq!(doc.revision(), decorations.revision());
        assert_eq!(doc.to_string(), code, "{place}");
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
    let card = find(&ui, &page(&ui, &root, "controls"), "shared-controls");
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
    assert!(shown.contains("RadioGroup::new(mode.clone()"), "{shown}");
    assert!(
        !shown.contains("proposal_example"),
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
    assert_eq!(text(&ui, "bench-result")[0], "Pressed once.");
    let strip = find(&ui, &bench, "button-variants");
    let frameless = find(&ui, &find(&ui, &strip, "frameless"), "example");
    click(&mut ui, &frameless);
    assert_eq!(text(&ui, "bench-result")[0], "Pressed 2 times.");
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

mod recipes;

/// One workbench's recipes as the file `teaching/recipes/<workbench>.rs`.
fn recipe_file(recipes: &[&crate::pages::bench::Recipe]) -> String {
    let mut file = String::from(
        "// Generated from the workbenches; see tests/teaching.rs.\n\
         #![allow(dead_code, unused_imports, unused_variables)]\n\
         use pert_ui::parameter::*;\nuse pert_ui::prelude::*;\nuse pert_ui::windowing::*;\n",
    );
    for recipe in recipes {
        // A parameter's control comes with the host that its application keeps.
        let (made, kept) = if recipe.name.starts_with("dial") {
            ("(element, host)", "ui.keep_alive(host);\n")
        } else {
            ("element", "")
        };
        file.push_str(&format!(
            "\nfn {}(ui: &mut Runtime) -> Result<Element, AppError> {{\nlet {made} = {{\n{}\n}};\n{kept}Ok(element)\n}}\n",
            recipe.name, recipe.code
        ));
    }
    file.push_str("\npub(super) const ALL: &[(&str, super::Build)] = &[\n");
    for recipe in recipes {
        file.push_str(&format!("({0:?}, {0}),\n", recipe.name));
    }
    file.push_str("];\n");
    file
}

/// The files below `recipes` are what the workbenches show today. A workbench
/// whose code changed regenerates its file: `GALLERY_RECIPES=overwrite cargo
/// test -p pert-ui-gallery recipes`, and the next build compiles the result.
#[test]
fn the_compiled_recipes_are_the_ones_shown() {
    let recipes = crate::pages::bench::recipes();
    let workbench = |recipe: &crate::pages::bench::Recipe| {
        let (workbench, _) = recipe.name.rsplit_once('_').unwrap();
        workbench.to_owned()
    };
    let overwrite = std::env::var("GALLERY_RECIPES").is_ok_and(|mode| mode == "overwrite");
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/teaching/recipes");
    let grouped: Vec<_> = recipes.iter().collect();
    for recipes in grouped.chunk_by(|a, b| workbench(a) == workbench(b)) {
        let expected = recipe_file(recipes);
        let name = workbench(recipes[0]);
        let path = format!("{folder}/{name}.rs");
        if overwrite {
            std::fs::write(path, &expected).unwrap();
            continue;
        }
        let compiled = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        assert!(
            compiled == expected,
            "the code of the `{name}` workbench changed; regenerate it as this test says"
        );
    }
}

/// What is below `root`: each component's address, size, properties, meaning
/// and paints, without its identity.
fn built(ui: &Runtime, root: &WidgetId) -> Vec<String> {
    let parts = below(ui, root);
    let found = ui.inspect().components;
    let parts = parts.iter().map(|id| {
        let item = ui.inspection_id(id).unwrap();
        let item = found.iter().find(|found| found.id == item).unwrap();
        format!(
            "{} {:?} {:?} {:?} {:?}",
            item.key,
            ui.bounds(id).unwrap(),
            item.details.properties,
            item.details.semantics,
            item.details.box_model,
        )
    });
    parts.collect()
}

/// The code of a workbench builds what its preview shows: mounted the same way,
/// both make the same components.
#[test]
fn a_recipe_builds_what_its_preview_shows() {
    let shown = |build: &dyn Fn(&mut Runtime) -> Result<Element, pert_ui::AppError>| {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(500.0, 300.0, 1.0).unwrap())
            .unwrap();
        let element = build(&mut ui).unwrap();
        let root = ui
            .mount_tree(Column::new([element]).align(Align::Stretch).key("root"))
            .unwrap();
        settle(&mut ui);
        let drawn = ui.paint().unwrap();
        (built(&ui, &root), drawn)
    };
    let previews = crate::pages::bench::recipes();
    assert_eq!(previews.len(), recipes::all().count());
    for (recipe, (name, build)) in previews.iter().zip(recipes::all()) {
        assert_eq!(recipe.name, *name);
        let made = shown(build);
        for preview in &recipe.previews {
            let preview = shown(preview);
            assert_eq!(made.0, preview.0, "{}", recipe.code);
            assert!(made.1 == preview.1, "drawn otherwise: {}", recipe.code);
        }
    }
}

#[test]
fn no_two_cards_show_one_place_and_no_listing_ends_in_the_middle_of_a_block() {
    let _ = crate::card::places::take();
    let _gallery = mounted();
    let mut places = crate::card::places::take();
    places.sort_by_key(|place| (place.file(), place.line(), place.column()));
    for pair in places.windows(2) {
        let at = |place: &std::panic::Location<'_>| {
            (place.file().to_owned(), place.line(), place.column())
        };
        // The two editors of one parameter are the same example twice.
        if !pair[0].file().ends_with("parameters.rs") {
            assert_ne!(at(pair[0]), at(pair[1]), "two cards made at one place");
        }
    }
    for place in places {
        let code = crate::code::listing(place).unwrap_or_default();
        let helper = code.lines().any(|line| {
            [
                "fn ", "const ", "struct ", "impl ", "impl<", "enum ", "type ",
            ]
            .iter()
            .any(|head| line.starts_with(head))
        });
        // Helpers may follow a statement, but not a value.
        assert_eq!(
            helper,
            code.contains("let example = Column::new("),
            "{place}: {code}"
        );
        assert_eq!(helper, code.ends_with("\n\nexample"), "{place}: {code}");
        // A type is shown with what is implemented for it, and nothing else is.
        for line in code.lines().filter(|line| line.starts_with("impl")) {
            let of = line.split(" for ").last().unwrap_or(line);
            let of = match of.strip_prefix("impl<") {
                // Parameters without bounds of their own: `impl<R, S> Name`.
                Some(generic) => generic.split_once("> ").map_or("", |(_, name)| name),
                None => of.trim_start_matches("impl "),
            };
            let name: String = of.chars().take_while(|c| c.is_alphanumeric()).collect();
            let shown = ["struct ", "enum "]
                .iter()
                .any(|kind| code.contains(&format!("{kind}{name}")));
            assert!(shown, "{place}: {line}");
        }
    }
}

#[test]
fn a_listing_holds_what_connects_the_example() {
    let (mut ui, root) = mounted();
    let mut listing = |page_key: &str, card: &str| {
        open(&mut ui, &root, page_key);
        let card = find(&ui, &page(&ui, &root, page_key), card);
        let listing = find(&ui, &card, "listing");
        assert!(ui.reveal(&listing).unwrap().is_revealed());
        settle(&mut ui);
        code(&ui, &card).unwrap()
    };
    for (page, card, helper) in [
        ("input", "editor-0", "fn parameter_editor("),
        ("input", "editor-1", "fn parameter_editor("),
        ("input", "working-range", "preview_or_base()"),
        ("popups", "surfaces", "let popover_action ="),
        ("surfaces", "notifications", "let banner_action ="),
    ] {
        let source = listing(page, card);
        assert!(source.contains(helper), "{card} omits {helper}: {source}");
    }
    let browser = listing("files", "browser-section");
    for part in [
        "slot.set(controller.clone())",
        "ui.keep_alive(mailbox)",
        "controller.on_open(",
    ] {
        assert!(browser.contains(part), "{part} is missing from {browser}");
    }
    let gradients = listing("gradients", "kinds");
    for part in [
        "Gradient::linear(Point::default(), Point::new(width, 0.)?",
        "Gradient::radial(",
        "Gradient::sweep(",
        "Gradient::linear(Point::default(), Point::new(40., 0.)?",
        "const STOPS",
    ] {
        assert!(gradients.contains(part), "{part}: {gradients}");
    }
}

#[test]
fn the_rating_leaves_modified_keys_to_commands() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "build");
    let rating = find(&ui, &root, "rating");
    ui.focus(&rating).unwrap();
    for modifier in [KeyCode::AltLeft, KeyCode::ControlLeft, KeyCode::ShiftLeft] {
        ui.key_input(modifier, KeyAction::Press).unwrap();
        press(&mut ui, KeyCode::ArrowLeft);
        ui.key_input(modifier, KeyAction::Release).unwrap();
        assert_eq!(text(&ui, "rating-text"), ["3 of 5"], "{modifier:?}");
    }
    // A key it acts on already keeps working when a modifier joins.
    ui.key_input(KeyCode::ArrowLeft, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::ArrowLeft, KeyAction::Repeat).unwrap();
    ui.key_input(KeyCode::ArrowLeft, KeyAction::Release)
        .unwrap();
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)
        .unwrap();
    settle(&mut ui);
    assert_eq!(text(&ui, "rating-text"), ["1 of 5"]);
    // Two held keys are owned apart from each other.
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(text(&ui, "rating-text"), ["1 of 5"]);
    ui.key_input(KeyCode::ArrowRight, KeyAction::Repeat)
        .unwrap();
    ui.key_input(KeyCode::ArrowRight, KeyAction::Release)
        .unwrap();
    settle(&mut ui);
    assert_eq!(text(&ui, "rating-text"), ["2 of 5"]);
}

#[test]
fn the_listing_copies_selected_source_or_the_whole_current_example_without_numbers() {
    struct Memory(String);
    impl Clipboard for Memory {
        fn read_text(&mut self) -> Result<String, ClipboardError> {
            Ok(self.0.clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
            self.0 = text.to_owned();
            Ok(())
        }
    }
    let (mut ui, root) = mounted();
    ui.set_clipboard(Memory(String::new())).unwrap();
    open(&mut ui, &root, "compose");
    let lesson = find(&ui, &root, "compose-lesson");
    let doc = find(&ui, &lesson, "source-document");
    ui.focus(&doc).unwrap();
    settle(&mut ui);
    assert!(component(&ui, &doc).details.semantics.unwrap().read_only);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    press(&mut ui, KeyCode::ArrowRight);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)
        .unwrap();
    ui.text_command(&doc, TextCommand::Copy).unwrap();
    assert_eq!(ui.clipboard_text().unwrap(), "fn");
    assert_eq!(
        ui.text_command(&doc, TextCommand::SelectAll).unwrap(),
        TextCommandOutcome::Handled
    );
    assert_eq!(
        ui.text_command(&doc, TextCommand::Copy).unwrap(),
        TextCommandOutcome::Handled
    );
    assert_eq!(ui.clipboard_text().unwrap(), code(&ui, &lesson).unwrap());
    assert_eq!(
        ui.text_command(&doc, TextCommand::Cut).unwrap(),
        TextCommandOutcome::Unavailable
    );
    ui.focus(&find(&ui, &lesson, "compose-step")).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let next = code(&ui, &lesson).unwrap();
    assert!(next.starts_with("fn step_column"));
    assert_eq!(
        component(&ui, &doc).details.properties["bytes"],
        InspectValue::Number(next.len() as f64)
    );
    let button = find(&ui, &lesson, "copy-code");
    click(&mut ui, &button);
    assert_eq!(ui.clipboard_text().unwrap(), next);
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
    pointer_at(&mut ui, x + 5.0, last.y(), PointerKind::Move);
    let now = ui.now();
    ui.flush(now + std::time::Duration::from_millis(500))
        .unwrap();
    assert!(text(&ui, "text").contains(&"Rate 1 of 5".to_owned()));
    pointer_at(&mut ui, last.x(), last.y(), PointerKind::Move);
    assert!(text(&ui, "text").contains(&"Rate 5 of 5".to_owned()));
    ui.pointer_input(PointerEvent::new(last, PointerKind::Move))
        .unwrap();
    assert_eq!(ui.flush(ui.now()).unwrap().components_updated, 0);
    pointer_click(&mut ui, last);
    settle(&mut ui);
    assert_eq!(text(&ui, "rating-text"), ["5 of 5"]);
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(text(&ui, "rating-text"), ["5 of 5"]);
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(text(&ui, "rating-text"), ["4 of 5"]);
    let lesson = find(&ui, &root, "build-lesson");
    let next = find(&ui, &lesson, "build-next");
    let mut notes = std::collections::BTreeSet::new();
    for part in [
        "struct Rating {",
        "fn update(",
        "fn measure(",
        "fn paint(",
        "fn pointer_input(",
        "fn child_surface(",
        "fn keyboard_event(",
        "fn inspect(",
        "fn use_rating(",
    ] {
        let shown = code(&ui, &lesson).unwrap();
        assert!(shown.contains(part), "{part} is missing from {shown}");
        assert_eq!(text(&ui, "rating-text"), ["4 of 5"]);
        let note = text(&ui, "part-note").pop().unwrap();
        assert!(
            notes.insert(note),
            "each part explains its own contribution"
        );
        if part != "fn use_rating(" {
            click(&mut ui, &next);
            settle(&mut ui);
        }
    }
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn a_listing_shows_what_its_types_derive() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "gradients");
    let view = page(&ui, &root, "gradients");
    let parts = |ui: &Runtime, key: &str| -> Vec<WidgetId> {
        let parts = below(ui, &view).into_iter();
        parts.filter(|id| ui.key(id).unwrap() == key).collect()
    };
    for listing in parts(&ui, "listing") {
        assert!(ui.reveal(&listing).unwrap().is_revealed());
    }
    settle(&mut ui);
    let shown: Vec<_> = parts(&ui, "code-lines")
        .iter()
        .filter_map(|id| component(&ui, id).details.properties.remove("code"))
        .filter_map(|code| match code {
            InspectValue::Text(code) if code.contains("enum Sky {") => Some(code),
            _ => None,
        })
        .collect();
    assert!(!shown.is_empty());
    for code in shown {
        let derived = "#[derive(Clone, Copy, PartialEq)]\nenum Sky {";
        assert!(code.contains(derived), "{code}");
    }
}

#[test]
fn floating_workspace_lists_the_window_layer_and_its_panels() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "windows");
    let card = find(&ui, &root, "floating-example");
    let listing = find(&ui, &card, "listing");
    assert!(ui.reveal(&listing).unwrap().is_revealed());
    settle(&mut ui);
    let shown = code(&ui, &card).unwrap();
    assert!(shown.contains("WindowLayer::new"));
    assert!(shown.contains("FloatingWindow::new"));
}
