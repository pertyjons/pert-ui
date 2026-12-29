//! Controls, parameter bindings, toolbar and form examples.
use super::support::*;
use pert_ui::inspection::*;
use pert_ui::prelude::*;
use pert_ui::testing::HostIntegration;
use pert_ui::{AnyValue, ChoiceId, CommandKeyInput, KeyAction, PointerButton, PointerKind};
use std::time::Duration;

#[test]
fn keyboard_opens_and_closes_knob_help() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let help = find(&ui, &root, "knob-help");
    let details = ui.inspection_id(&find(&ui, &help, "details")).unwrap();
    let shown = |ui: &Runtime| {
        ui.inspect()
            .components
            .iter()
            .any(|item| item.id == details && item.visible)
    };
    assert!(!shown(&ui));
    ui.focus(&help).unwrap();
    press(&mut ui, KeyCode::Enter);
    assert!(shown(&ui));
    press(&mut ui, KeyCode::Space);
    assert!(!shown(&ui));
}

#[test]
fn parameter_editors_share_values_cancel_and_host_reset() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    for key in ["editor-0", "editor-1"] {
        let button = find(&ui, &find(&ui, &root, key), "increase");
        click(&mut ui, &button);
    }
    assert_eq!(first_parameter(&mut ui).base, 10.0);
    assert_eq!(text(&ui, "readout").len(), 2);
    assert!(
        text(&ui, "readout")
            .iter()
            .all(|value| value.contains("10.00"))
    );
    let cancel = find(&ui, &root, "cancel-preview");
    click(&mut ui, &cancel);
    assert_eq!(first_parameter(&mut ui).base, 10.0);
    assert!(first_parameter(&mut ui).preview.is_none());
    let reset = find(&ui, &root, "host-reset");
    click(&mut ui, &reset);
    assert_eq!(first_parameter(&mut ui).base, 0.0);
    open(&mut ui, &root, "keyboard");
    let pad = find(&ui, &root, "key-pad");
    ui.focus(&pad).unwrap();
    ui.key_input(KeyCode::KeyA, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::KeyS, KeyAction::Press).unwrap();
    settle(&mut ui);
    assert_eq!(text(&ui, "key-pad"), ["S   Pressed    ·    Held   A + S"]);
    ui.key_input(KeyCode::KeyS, KeyAction::Repeat).unwrap();
    ui.key_input(KeyCode::KeyS, KeyAction::Repeat).unwrap();
    settle(&mut ui);
    assert_eq!(text(&ui, "key-pad"), ["S   Repeat ×2    ·    Held   A + S"]);
    ui.key_input(KeyCode::KeyS, KeyAction::Release).unwrap();
    settle(&mut ui);
    assert_eq!(text(&ui, "key-pad"), ["S   Released    ·    Held   A"]);
    assert!(ui.next_deadline().is_some());
    let flash = ui.paint().unwrap();
    ui.flush(ui.now() + Duration::from_millis(300)).unwrap();
    assert_ne!(flash.commands(), ui.paint().unwrap().commands());
    assert!(ui.next_deadline().is_none());
    ui.clear_focus();
    settle(&mut ui);
    assert!(!text(&ui, "key-pad")[0].contains("Held"));
}

#[test]
fn the_keyboard_takes_pointer_focus_and_respects_reduced_motion() {
    let (mut ui, root) = mounted();
    ui.ui_settings()
        .set_motion(pert_ui::MotionPreference::Reduced)
        .unwrap();
    open(&mut ui, &root, "keyboard");
    let pad = find(&ui, &root, "key-pad");
    let (x, y) = center_of(&ui, &pad);
    pointer_click(&mut ui, Point::new(x, y).unwrap());
    assert_eq!(ui.focused(), Some(pad.clone()));
    ui.key_input(KeyCode::ArrowDown, KeyAction::Press).unwrap();
    settle(&mut ui);
    assert!(text(&ui, "key-pad")[0].contains("Down"));
    assert!(ui.next_deadline().is_none());
    press(&mut ui, KeyCode::Tab);
    assert_ne!(ui.focused(), Some(pad));
    assert!(!text(&ui, "key-pad")[0].contains("Down"));
}

#[test]
fn parameter_host_overlay_and_readonly_are_observable() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let overlay = find(&ui, &root, "toggle-effective");
    click(&mut ui, &overlay);
    assert_eq!(first_parameter(&mut ui).effective, 25.0);
    let increase = find(&ui, &find(&ui, &root, "editor-0"), "increase");
    click(&mut ui, &increase);
    assert_eq!(first_parameter(&mut ui).base, 5.0);
    assert_eq!(first_parameter(&mut ui).effective, 25.0);
    click(&mut ui, &overlay);
    assert_eq!(first_parameter(&mut ui).effective, 5.0);
    let readonly = find(&ui, &root, "toggle-readonly");
    click(&mut ui, &readonly);
    click(&mut ui, &increase);
    assert_eq!(first_parameter(&mut ui).base, 5.0);
    assert!(text(&ui, "status")[0].starts_with("Edit rejected:"));
    click(&mut ui, &readonly);
    click(&mut ui, &increase);
    assert_eq!(first_parameter(&mut ui).base, 10.0);
}

#[test]
fn standard_controls_and_owned_surfaces_work_in_the_actual_gallery() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "controls");
    // The parameter families page has a checkbox keyed "checkbox" as well.
    let checkbox = find(&ui, &page(&ui, &root, "controls"), "checkbox");
    click(&mut ui, &checkbox);
    ui.flush(Duration::ZERO).unwrap();
    for key in ["checkbox", "toggle"] {
        assert!(ui.inspect().components.iter().any(|c| c.key == key
            && c.details.properties.get("checked") == Some(&InspectValue::Bool(false))));
    }
    let dropdown = find(&ui, &root, "dropdown");
    let anchor = find(&ui, &dropdown, "select");
    click(&mut ui, &anchor);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::Enter);
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.inspect().components.iter().any(|c| c.key == "radio"
        && c.details.properties.get("selected") == Some(&InspectValue::Text("Amiga 1200".into()))));
    open(&mut ui, &root, "popups");
    let menu = find(&ui, &root, "action-menu");
    let trigger = find(&ui, &menu, "trigger");
    click(&mut ui, &trigger);
    press(&mut ui, KeyCode::Enter);
    ui.flush(Duration::ZERO).unwrap();
    assert!(text(&ui, "menu-status").contains(&"Apply selected.".into()));
    let trigger = find(&ui, &root, "popover-trigger");
    click(&mut ui, &trigger);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.focused(), Some(find(&ui, &root, "close-popover")));
    assert!(
        ui.validation_report().issues.is_empty(),
        "{:?}",
        ui.validation_report().issues
    );
    press(&mut ui, KeyCode::Escape);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.focused(), Some(trigger));
    assert!(ui.next_deadline().is_none());
}

#[test]
fn inline_top_row_uses_real_bindings_and_resets_values() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "toolbar");
    let integer = find(&ui, &root, "inline-volume");
    ui.focus(&integer).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(text(&ui, "inline-count-saved"), vec!["Saved integer: 9"]);
    let decimal = find(&ui, &root, "inline-time");
    ui.focus(&decimal).unwrap();
    press(&mut ui, KeyCode::F2);
    ui.text_input("250").unwrap();
    press(&mut ui, KeyCode::Enter);
    assert_eq!(text(&ui, "inline-time-saved"), vec!["Saved time: 0.25 s"]);
    let slider = find(&ui, &root, "inline-glide");
    ui.focus(&slider).unwrap();
    press(&mut ui, KeyCode::F2);
    ui.text_input("1.25").unwrap();
    press(&mut ui, KeyCode::Enter);
    assert!(text(&ui, "inline-glide-saved")[0].contains("saved 1.25"));
    let reset = find(&ui, &root, "inline-reset");
    click(&mut ui, &reset);
    assert_eq!(text(&ui, "inline-count-saved"), vec!["Saved integer: 8"]);
    assert!(ui.next_deadline().is_none());
    ui.paint().unwrap();
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn toolbar_page_collapses_when_narrow_and_drives_real_bindings() {
    let (mut ui, root) = mounted();
    ui.set_viewport(Viewport::new(1400.0, 640.0, 1.0).unwrap())
        .unwrap();
    open(&mut ui, &root, "toolbar");
    let toolbar = find(&ui, &root, "global-toolbar");
    let collapsed = |ui: &Runtime| match ui
        .inspect()
        .components
        .iter()
        .find(|c| c.key == "global-toolbar")
        .unwrap()
        .details
        .properties["collapsed"]
    {
        InspectValue::Number(n) => n,
        _ => unreachable!(),
    };
    assert_eq!(collapsed(&ui), 0.0);
    // The tempo stepper saves one step per press.
    let bpm = find(&ui, &toolbar, "bpm");
    ui.focus(&bpm).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(text(&ui, "tempo-mirror"), vec!["Tempo: 121 bpm"]);
    let record = find(&ui, &toolbar, "record");
    click(&mut ui, &record);
    assert_eq!(text(&ui, "armed-mirror"), vec!["Armed: true"]);
    let name = find(&ui, &toolbar, "name");
    ui.focus(&name).unwrap();
    press(&mut ui, KeyCode::F2);
    ui.text_input("Bass").unwrap();
    press(&mut ui, KeyCode::Enter);
    assert_eq!(text(&ui, "name-mirror"), vec!["Name: Bass"]);
    // The erase options group exists only while the erase tool is selected.
    let hidden = |ui: &Runtime| match ui
        .inspect()
        .components
        .iter()
        .find(|c| c.key == "global-toolbar")
        .unwrap()
        .details
        .properties["hidden"]
    {
        InspectValue::Number(n) => n,
        _ => unreachable!(),
    };
    assert_eq!(hidden(&ui), 1.0);
    let mode = find(&ui, &toolbar, "mode");
    ui.focus(&mode).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(text(&ui, "tool-mirror"), vec!["Tool: erase"]);
    assert_eq!(hidden(&ui), 0.0);
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(text(&ui, "tool-mirror"), vec!["Tool: select"]);
    assert_eq!(hidden(&ui), 1.0);
    // Resize the mounted toolbar, then edit the session inside More.
    let narrow = find(&ui, &root, "narrow-toolbar");
    click(&mut ui, &narrow);
    assert!(collapsed(&ui) >= 1.);
    let more = find(&ui, &find(&ui, &toolbar, "more"), "button");
    click(&mut ui, &more);
    let session = find(&ui, &toolbar, "name");
    ui.focus(&session).unwrap();
    press(&mut ui, KeyCode::F2);
    ui.text_input("Keys").unwrap();
    press(&mut ui, KeyCode::Enter);
    press(&mut ui, KeyCode::Escape);
    click(&mut ui, &narrow);
    assert_eq!(collapsed(&ui), 0.);
    assert_eq!(text(&ui, "name-mirror"), ["Name: Keys"]);
    // Narrowing the window moves groups into the overflow surface; widening
    // restores them and the moved controls keep their bound values.
    ui.set_viewport(Viewport::new(420.0, 640.0, 1.0).unwrap())
        .unwrap();
    settle(&mut ui);
    assert!(collapsed(&ui) >= 1.0);
    assert!(
        ui.validation_report().issues.is_empty(),
        "{:?}",
        ui.validation_report().issues
    );
    ui.set_viewport(Viewport::new(1400.0, 640.0, 1.0).unwrap())
        .unwrap();
    settle(&mut ui);
    assert_eq!(collapsed(&ui), 0.0);
    assert_eq!(text(&ui, "name-mirror"), vec!["Name: Keys"]);
    ui.clear_focus();
    settle(&mut ui);
    assert!(ui.next_deadline().is_none());
    ui.paint().unwrap();
}

#[test]
fn the_field_status_page_checks_publishes_and_focuses_the_first_error() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "fields");
    let check = find(&ui, &root, "check-fields");
    click(&mut ui, &check);
    assert!(text(&ui, "field-status-outcome").contains(&"1 error(s), 0 warning(s)".into()));
    assert_eq!(ui.focused(), Some(find(&ui, &root, "status-name")));
    ui.text_input("Ada").unwrap();
    ui.flush(Duration::ZERO).unwrap();
    click(&mut ui, &check);
    assert!(text(&ui, "field-status-outcome").contains(&"0 error(s), 0 warning(s)".into()));
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_progress_page_animates_only_while_its_task_runs_and_is_visible() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "progress");
    assert!(ui.next_deadline().is_none(), "the page starts idle");
    let press = |ui: &mut Runtime, key: &str| {
        let button = find(ui, &root, key);
        click(ui, &button);
    };
    press(&mut ui, "progress-start");
    assert!(text(&ui, "progress-caption").contains(&"Running, extent unknown. Animating.".into()));
    assert!(
        ui.next_deadline().is_some(),
        "indeterminate activity animates"
    );

    // Settings › Motion › Reduced stills the bar and explains why; Full resumes.
    choose_setting(&mut ui, 2, 1);
    assert!(
        ui.next_deadline().is_none(),
        "reduced motion schedules nothing"
    );
    assert!(text(&ui, "progress-caption").contains(
        &"Running, extent unknown. Still under reduced motion (Settings › Motion › Full to animate)."
            .into()
    ));
    choose_setting(&mut ui, 2, 0);
    assert!(ui.next_deadline().is_some());
    assert!(text(&ui, "progress-caption").contains(&"Running, extent unknown. Animating.".into()));

    // Leaving the page hides the bar, which withdraws its deadline; returning
    // resumes it, because the task is still running.
    open(&mut ui, &root, "layout");
    assert!(ui.next_deadline().is_none(), "a hidden bar leaves no wake");
    open(&mut ui, &root, "progress");
    assert!(ui.next_deadline().is_some());

    // A known fraction stops the sweep. The task is still running, so the spinner
    // beside the caption keeps its slow tick, and nothing at frame rate remains.
    press(&mut ui, "progress-step");
    assert!(
        text(&ui, "progress-caption")
            .contains(&"Step 1 of 4. The bar is still; only the spinner ticks.".into())
    );
    let now = ui.inspect().at;
    assert!(
        ui.next_deadline()
            .is_some_and(|at| at > now + Duration::from_millis(17)),
        "only the spinner's step remains"
    );
    press(&mut ui, "progress-start");
    press(&mut ui, "progress-fail");
    assert!(
        ui.next_deadline().is_none(),
        "a finished task leaves no wake"
    );
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn parameter_families_edit_through_controls_and_undo_through_the_host() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "families");
    let page = find(&ui, &root, "families");
    let boolean = find(&ui, &page, "boolean");
    let toggle = find(&ui, &boolean, "toggle");
    ui.focus(&toggle).unwrap();
    press(&mut ui, KeyCode::Space);
    assert_eq!(parameter_base(&mut ui, "bypass"), AnyValue::Boolean(true));
    let choice = find(&ui, &page, "choice");
    let segments = find(&ui, &choice, "segments");
    ui.focus(&segments).unwrap();
    press(&mut ui, KeyCode::End);
    assert_eq!(
        parameter_base(&mut ui, "waveform"),
        AnyValue::Choice(ChoiceId::new("square").unwrap())
    );
    let stepped = find(&ui, &page, "stepped");
    let inline = find(&ui, &stepped, "inline");
    ui.focus(&inline).unwrap();
    ui.key_input(KeyCode::ArrowUp, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::ArrowUp, KeyAction::Repeat).unwrap();
    ui.key_input(KeyCode::ArrowUp, KeyAction::Release).unwrap();
    settle(&mut ui);
    assert_eq!(parameter_base(&mut ui, "voices"), AnyValue::Stepped(10));
    // The host's undo stack was fed by terminal notifications only.
    let undo = find(&ui, &page, "undo");
    for expected in [
        ("voices", AnyValue::Stepped(8)),
        ("waveform", AnyValue::Choice(ChoiceId::new("sine").unwrap())),
        ("bypass", AnyValue::Boolean(false)),
    ] {
        click(&mut ui, &undo);
        assert_eq!(parameter_base(&mut ui, expected.0), expected.1);
    }
}

#[test]
fn the_colors_page_parses_hex_applies_it_and_activates_its_swatch() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "colors");
    let semantics = |ui: &Runtime, key: &str| {
        ui.inspect()
            .components
            .into_iter()
            .find(|item| item.key == key)
            .and_then(|item| item.details.semantics)
            .unwrap()
    };
    assert_eq!(
        semantics(&ui, "swatch-half").value,
        Some(SemanticValue::Text("#ff880080".into()))
    );
    let field = find(&ui, &root, "hex-field");
    ui.focus(&field).unwrap();
    settle(&mut ui);
    let key = |ui: &mut Runtime, code| {
        ui.key_input(code, KeyAction::Press).unwrap();
        ui.key_input(code, KeyAction::Release).unwrap();
        settle(ui);
    };
    key(&mut ui, KeyCode::End);
    for _ in 0.."#2090a0cc".len() {
        key(&mut ui, KeyCode::Backspace);
    }
    // Invalid text is refused and changes nothing.
    ui.text_input("#12345").unwrap();
    key(&mut ui, KeyCode::Enter);
    assert!(text(&ui, "hex-channels")[0].contains("sRGB bytes 32, 144, 160, alpha 204"));
    for _ in 0.."#12345".len() {
        key(&mut ui, KeyCode::Backspace);
    }
    ui.text_input("F80").unwrap();
    key(&mut ui, KeyCode::Enter);
    assert!(text(&ui, "hex-channels")[0].contains("sRGB bytes 255, 136, 0, alpha 255"));
    assert_eq!(
        semantics(&ui, "hex-swatch").value,
        Some(SemanticValue::Text("#ff8800".into()))
    );
    let swatch = find(&ui, &root, "hex-swatch");
    click(&mut ui, &swatch);
    assert!(text(&ui, "hex-activations")[0].starts_with("Activated 1 time(s)"));
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn the_colors_page_picker_edits_the_chosen_color_and_opens_from_a_swatch() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "colors");
    let inline = find(&ui, &root, "picker-inline");
    let alpha = ui.find_descendant(&inline, "alpha").unwrap().unwrap();
    ui.focus(&alpha).unwrap();
    settle(&mut ui);
    let key = |ui: &mut Runtime, code| {
        ui.key_input(code, KeyAction::Press).unwrap();
        ui.key_input(code, KeyAction::Release).unwrap();
        settle(ui);
    };
    key(&mut ui, KeyCode::End);
    // The picker writes the same color the hex entry and swatch present.
    assert!(text(&ui, "hex-channels")[0].contains("alpha 255"));
    // The text field beside it shows the code of the same saved color.
    assert_eq!(text(&ui, "hex-field"), ["#2090a0"]);
    let accent = find(&ui, &root, "accent");
    let swatch = ui.find_descendant(&accent, "swatch").unwrap().unwrap();
    click(&mut ui, &swatch);
    let area = ui.find_descendant(&accent, "area").unwrap().unwrap();
    assert_eq!(ui.focused(), Some(area));
    key(&mut ui, KeyCode::Escape);
    assert!(ui.validation_report().issues.is_empty());
    assert!(ui.next_deadline().is_none());
}

#[test]
fn knobs_and_the_first_fader_edit_the_shared_parameter() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let knob = find(&ui, &root, "knob");
    let centered = find(&ui, &root, "knob-centered");
    ui.focus(&knob).unwrap();
    press(&mut ui, KeyCode::End);
    assert_eq!(first_parameter(&mut ui).base, 100.0);
    let row = find(&ui, &root, "fader-row");
    let a = find(&ui, &find(&ui, &row, "A"), "fader");
    let b = find(&ui, &find(&ui, &row, "B"), "fader");
    ui.focus(&b).unwrap();
    press(&mut ui, KeyCode::Home);
    assert_eq!(first_parameter(&mut ui).base, 100.0);
    ui.focus(&a).unwrap();
    press(&mut ui, KeyCode::Home);
    assert_eq!(first_parameter(&mut ui).base, -100.0);
    ui.focus(&centered).unwrap();
    press(&mut ui, KeyCode::Backspace);
    assert_eq!(first_parameter(&mut ui).base, 0.0);
}

#[test]
fn the_property_grid_page_aligns_sections_and_checks_its_name() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "properties");
    let width = |ui: &Runtime, key: &str| {
        ui.inspect()
            .components
            .into_iter()
            .find(|item| item.key == key)
            .and_then(|item| item.details.properties.get("label_width").cloned())
            .unwrap()
    };
    assert_eq!(width(&ui, "general-grid"), InspectValue::Number(140.0));
    assert_eq!(width(&ui, "appearance-grid"), InspectValue::Number(140.0));
    let x = |ui: &Runtime, key: &str| ui.bounds(&find(ui, &root, key)).unwrap().unwrap().x();
    assert_eq!(x(&ui, "name-input"), x(&ui, "offset-input"));
    // Keyboard resizing on one grid moves both columns once it commits.
    let general = find(&ui, &root, "general-grid");
    ui.focus(&general).unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(width(&ui, "appearance-grid"), InspectValue::Number(148.0));
    assert_eq!(x(&ui, "name-input"), x(&ui, "offset-input"));
    assert!(text(&ui, "property-width")[0].contains("148"));
    let reset = find(&ui, &root, "property-reset-width");
    click(&mut ui, &reset);
    assert_eq!(width(&ui, "general-grid"), InspectValue::Number(140.0));

    assert_eq!(text(&ui, "preview-name"), ["Paula 01"]);
    // An empty name fails the gallery's rule; focus moves to its editor.
    let name = find(&ui, &root, "name-input");
    ui.focus(&name).unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::End);
    for _ in 0.."Paula 01".len() {
        press(&mut ui, KeyCode::Backspace);
    }
    let check = find(&ui, &root, "property-check");
    click(&mut ui, &check);
    assert_eq!(text(&ui, "preview-name"), ["Unnamed channel"]);
    assert_eq!(text(&ui, "property-outcome")[0], "1 error(s)");
    assert_eq!(ui.focused(), Some(name));
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn the_colors_page_quick_pick_chooses_a_named_color_and_refuses_a_disabled_one() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "colors");
    let status = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|item| item.key == "named-picker")
            .and_then(|item| item.details.properties.get("status").cloned())
    };
    let opener = find(&ui, &root, "named-open");
    click(&mut ui, &opener);
    settle(&mut ui);
    assert_eq!(status(&ui), Some(InspectValue::Text("Open".into())));
    ui.text_input("steel").unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    assert_eq!(text(&ui, "named-status"), ["Chose Steel blue."]);
    assert!(text(&ui, "hex-channels")[0].contains("sRGB bytes 70, 130, 180, alpha 255"));
    assert_eq!(status(&ui), Some(InspectValue::Text("Closed".into())));
    // The disabled row is offered, but choosing it is refused and the picker
    // stays open.
    click(&mut ui, &opener);
    settle(&mut ui);
    ui.text_input("ultra").unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::Enter);
    settle(&mut ui);
    assert_eq!(status(&ui), Some(InspectValue::Text("Open".into())));
    assert_eq!(text(&ui, "named-status"), ["Chose Steel blue."]);
    assert!(ui.validation_report().issues.is_empty());
}

#[test]
fn toolbar_stop_is_a_command_button_enabled_while_playing() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "toolbar");
    let toolbar = find(&ui, &root, "global-toolbar");
    let f7 = |ui: &mut Runtime| {
        for action in [KeyAction::Press, KeyAction::Release] {
            ui.command_key_input(CommandKeyInput::new(
                KeyCode::F7,
                action,
                CommandKey::Named(KeyCode::F7),
            ))
            .unwrap();
        }
        settle(ui);
    };
    // Other pages have "message" labels too: read the status bar's own.
    let message = find(&ui, &find(&ui, &root, "status-bar"), "message");
    let message = ui.inspection_id(&message).unwrap();
    let stopped = |ui: &Runtime| {
        ui.inspect()
            .components
            .iter()
            .find(|c| c.id == message)
            .and_then(|c| c.details.properties.get("text").cloned())
            == Some(InspectValue::Text("Stop pressed (synthetic).".into()))
    };
    // Nothing plays yet, so the command and its button are disabled.
    f7(&mut ui);
    assert!(!stopped(&ui));
    let play = find(&ui, &toolbar, "play");
    click(&mut ui, &play);
    let stop = find(&ui, &find(&ui, &toolbar, "stop"), "button");
    click(&mut ui, &stop);
    settle(&mut ui);
    assert!(stopped(&ui));
    click(&mut ui, &play);
    f7(&mut ui);
    assert!(stopped(&ui));
}

#[test]
fn the_progress_page_clock_ticks_until_stopped_also_without_focus() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "progress");
    assert!(ui.next_deadline().is_none(), "nothing runs before Start");
    let start = find(&ui, &root, "clock-start");
    click(&mut ui, &start);
    let now = ui.inspect().at;
    assert!(ui.next_deadline().is_some(), "the timer is scheduled");
    // Focus elsewhere, then cancelled input: the application timer runs on.
    ui.clear_focus();
    ui.cancel_input().unwrap();
    ui.flush(now + Duration::from_secs(1)).unwrap();
    ui.flush(now + Duration::from_secs(2)).unwrap();
    assert_eq!(text(&ui, "clock-ticks"), ["Ticks: 2"]);
    let stop = find(&ui, &root, "clock-stop");
    click(&mut ui, &stop);
    ui.flush(now + Duration::from_secs(5)).unwrap();
    // Two Starts in a row start one clock, which Stop ends.
    ui.focus(&start).unwrap();
    for _ in 0..2 {
        ui.key_input(KeyCode::Enter, KeyAction::Press).unwrap();
        ui.key_input(KeyCode::Enter, KeyAction::Release).unwrap();
    }
    settle(&mut ui);
    click(&mut ui, &stop);
    settle(&mut ui);
    assert!(
        ui.next_deadline().is_none(),
        "Stop ends every clock started"
    );
    assert_eq!(text(&ui, "clock-ticks"), ["Ticks: 2"]);
    assert!(
        ui.next_deadline().is_none(),
        "nothing is scheduled once stopped"
    );
}

#[test]
fn the_power_mapped_parameter_spreads_its_low_end() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "families");
    let page = find(&ui, &root, "families");
    let power = find(&ui, &page, "power");
    let slider = find(&ui, &power, "slider");
    ui.focus(&slider).unwrap();
    press(&mut ui, KeyCode::Home);
    assert_eq!(parameter_base(&mut ui, "drive"), AnyValue::Continuous(0.0));
    press(&mut ui, KeyCode::End);
    assert_eq!(parameter_base(&mut ui, "drive"), AnyValue::Continuous(10.0));
    // Halfway along the travel: 2.5 with the exponent of two, where a linear
    // mapping would give 5.
    press(&mut ui, KeyCode::Home);
    for _ in 0..5 {
        press(&mut ui, KeyCode::PageUp);
    }
    let AnyValue::Continuous(half) = parameter_base(&mut ui, "drive") else {
        panic!("a continuous parameter");
    };
    assert!((half - 2.5).abs() < 0.05, "{half}");
}

#[test]
fn a_controlled_checkbox_waits_for_its_proposal_to_be_accepted() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "controls");
    let checkbox = find(&ui, &root, "controlled-checkbox");
    let checked = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == "controlled-checkbox")
            .unwrap()
            .details
            .properties["checked"]
            .clone()
    };
    ui.focus(&checkbox).unwrap();
    press(&mut ui, KeyCode::Space);
    assert_eq!(checked(&ui), InspectValue::Bool(false));
    assert_eq!(text(&ui, "proposal-value"), ["Proposed: on"]);
    let accept = find(&ui, &root, "accept-proposal");
    click(&mut ui, &accept);
    assert_eq!(checked(&ui), InspectValue::Bool(true));
    assert_eq!(text(&ui, "proposal-value"), ["No pending change"]);
}

#[test]
fn sorting_the_dropdown_changes_navigation_and_keeps_the_saved_value() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "controls");
    let sort = find(&ui, &root, "sort-sources");
    ui.focus(&sort).unwrap();
    press(&mut ui, KeyCode::Space);
    assert_eq!(text(&ui, "saved-source"), ["Saved source: local"]);
    let chooser = find(&ui, &root, "source-choice");
    let anchor = find(&ui, &chooser, "select");
    click(&mut ui, &anchor);
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::Enter);
    assert_eq!(text(&ui, "saved-source"), ["Saved source: studio"]);
    ui.focus(&sort).unwrap();
    press(&mut ui, KeyCode::Space);
    assert_eq!(text(&ui, "saved-source"), ["Saved source: studio"]);
    click(&mut ui, &anchor);
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::Enter);
    assert_eq!(text(&ui, "saved-source"), ["Saved source: local"]);
}

#[test]
fn the_open_source_list_accepts_a_newly_delivered_option() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "controls");
    let update = find(&ui, &root, "reload-sources");
    click(&mut ui, &update);
    let chooser = find(&ui, &root, "source-choice");
    let anchor = find(&ui, &chooser, "select");
    click(&mut ui, &anchor);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !ui
        .inspect()
        .components
        .iter()
        .filter(|c| c.visible)
        .any(|c| {
            c.details
                .semantics
                .as_ref()
                .is_some_and(|s| s.items.iter().any(|i| i.name.as_deref() == Some("Remote")))
        })
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the second option did not appear"
        );
        std::thread::sleep(Duration::from_millis(20));
        settle(&mut ui);
    }
    assert_eq!(text(&ui, "saved-source"), ["Saved source: local"]);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::Enter);
    assert_eq!(text(&ui, "saved-source"), ["Saved source: remote"]);
}

#[test]
fn stepped_knobs_move_in_whole_steps_and_keep_the_seed_exact() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let voices = find(&ui, &root, "knob-voices");
    ui.focus(&voices).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(parameter_base(&mut ui, "voice-count"), AnyValue::Stepped(5));
    press(&mut ui, KeyCode::End);
    assert_eq!(parameter_base(&mut ui, "voice-count"), AnyValue::Stepped(7));
    press(&mut ui, KeyCode::Backspace);
    assert_eq!(parameter_base(&mut ui, "voice-count"), AnyValue::Stepped(4));
    let host = find(&ui, &root, "host-voices");
    click(&mut ui, &host);
    assert_eq!(parameter_base(&mut ui, "voice-count"), AnyValue::Stepped(1));
    let seed = find(&ui, &root, "knob-seed");
    ui.focus(&seed).unwrap();
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(
        parameter_base(&mut ui, "seed"),
        AnyValue::Stepped(4_294_967_294)
    );
    settle(&mut ui);
    let readout = ui
        .inspect()
        .components
        .into_iter()
        .find(|item| item.key == "knob-seed")
        .unwrap()
        .details
        .properties["readout"]
        .clone();
    assert_eq!(readout, InspectValue::Text("4294967294".into()));
}

#[test]
fn help_follows_the_side_where_the_pointer_rests() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "popups");
    let target = find(&ui, &root, "sides-target");
    ui.reveal(&target).unwrap();
    settle(&mut ui);
    let [x, y, w, h] = ui.bounds(&target).unwrap().unwrap().values();
    // Cross directly from NE to SE without leaving the same anchor.
    let wait = |ui: &mut Runtime| {
        ui.flush(ui.now() + Duration::from_millis(500)).unwrap();
    };
    pointer_at(&mut ui, x + w - 4., y + 4., PointerKind::Move);
    wait(&mut ui);
    let popup = |ui: &Runtime| ui.bounds(&find(ui, &target, "help")).unwrap().unwrap();
    let ne = popup(&ui);
    assert!(ne.x() > x + w && ne.y() + ne.height() < y);
    pointer_at(&mut ui, x + w - 8., y + 8., PointerKind::Move);
    assert_eq!(popup(&ui), ne);
    pointer_at(&mut ui, x + w - 4., y + h - 4., PointerKind::Move);
    assert!(ui.children(&target).unwrap().is_empty());
    wait(&mut ui);
    let se = popup(&ui);
    assert!(se.x() > x + w && se.y() > y + h);
    // Leaving cancels help even when the last coordinates are inside.
    pointer_at(&mut ui, x + w - 4., y + h - 4., PointerKind::Leave);
    wait(&mut ui);
    assert!(ui.children(&target).unwrap().is_empty());
    pointer_at(&mut ui, x + w - 4., y + h - 4., PointerKind::Move);
    wait(&mut ui);
    assert_eq!(popup(&ui), se);
    // A click hides it.
    pointer_at(
        &mut ui,
        x + w - 4.0,
        y + h - 4.0,
        PointerKind::Press(PointerButton::Primary),
    );
    pointer_at(
        &mut ui,
        x + w - 4.0,
        y + h - 4.0,
        PointerKind::Release(PointerButton::Primary),
    );
    wait(&mut ui);
    assert!(ui.children(&target).unwrap().is_empty());
}

#[test]
fn channel_strip_and_property_grid_parameters_stay_live_and_editable() {
    let (mut ui, root) = mounted();
    let numeric_value = |ui: &Runtime, key: &str| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == key && c.visible)
            .and_then(|c| c.details.semantics)
            .and_then(|s| match s.value {
                Some(SemanticValue::Number { value, .. }) => Some(value),
                _ => None,
            })
            .expect("visible numeric control with a live parameter value")
    };
    open(&mut ui, &root, "toolbar");
    let strip = find(&ui, &root, "channel-strip");
    for key in ["pan", "send", "level"] {
        let control = find(&ui, &strip, key);
        let before = numeric_value(&ui, key);
        ui.focus(&control).unwrap();
        settle(&mut ui);
        press(&mut ui, KeyCode::ArrowRight);
        let after = numeric_value(&ui, key);
        assert!(
            after > before,
            "channel strip {key} should be editable: before={before}, after={after}"
        );
    }
    open(&mut ui, &root, "properties");
    let knob = find(&ui, &root, "level-input");
    let before = numeric_value(&ui, "level-input");
    ui.focus(&knob).unwrap();
    settle(&mut ui);
    press(&mut ui, KeyCode::ArrowRight);
    let after = numeric_value(&ui, "level-input");
    assert!(
        after > before,
        "property grid level knob should be editable: before={before}, after={after}"
    );
}

#[test]
fn control_matrix_page_switches_density_and_mode_and_aligns_one_row() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "matrix");
    let page = page(&ui, &root, "matrix");
    let heights_match = |ui: &Runtime| {
        let expected = ui
            .theme()
            .metrics(ui.theme().density().unwrap())
            .unwrap()
            .metric(MetricRole::ControlHeight);
        for key in [
            "row-button",
            "row-select",
            "row-multi",
            "row-field",
            "row-search",
            "row-check",
            "row-toggle",
            "row-inline-select",
            "row-inline-int",
            "row-segmented",
        ] {
            let h = ui.bounds(&find(ui, &page, key)).unwrap().unwrap().height();
            assert!(
                (h - expected).abs() < 0.01,
                "{key}: height {h} != {expected}"
            );
        }
    };
    heights_match(&ui);
    // The segments step through the theme's own density and mode.
    let step = |ui: &mut Runtime, group: &str, key: KeyCode| {
        let control = find(ui, &find(ui, &page, group), "segments");
        ui.focus(&control).unwrap();
        settle(ui);
        press(ui, key);
    };
    step(&mut ui, "matrix-density", KeyCode::ArrowLeft);
    assert_eq!(ui.theme().density().unwrap(), pert_ui::Density::Compact);
    heights_match(&ui);
    step(&mut ui, "matrix-density", KeyCode::ArrowRight);
    step(&mut ui, "matrix-density", KeyCode::ArrowRight);
    assert_eq!(ui.theme().density().unwrap(), pert_ui::Density::Comfortable);
    heights_match(&ui);
    step(&mut ui, "matrix-mode", KeyCode::ArrowRight);
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Light);
    step(&mut ui, "matrix-density", KeyCode::ArrowLeft);
    assert_eq!(ui.theme().density().unwrap(), pert_ui::Density::Standard);
    heights_match(&ui);
    step(&mut ui, "matrix-mode", KeyCode::ArrowLeft);
    assert_eq!(ui.theme().mode().unwrap(), ThemeMode::Dark);
    // Parameter-backed rows stay alive with distinct default, read-only and
    // disabled semantics.
    let state = |key: &str| {
        let id = ui.inspection_id(&find(&ui, &page, key)).unwrap();
        let sem = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.id == id)
            .and_then(|c| c.details.semantics)
            .expect(key);
        (sem.disabled, sem.read_only)
    };
    assert_eq!(state("m-sld-def"), (false, false));
    assert_eq!(state("m-sld-ro"), (false, true));
    assert_eq!(state("m-sld-dis"), (true, false));
    assert_eq!(state("m-knb-def"), (false, false));
    assert_eq!(state("m-knb-ro"), (false, true));
    assert_eq!(state("m-knb-dis"), (true, false));
    assert!(ui.validation_report().issues.is_empty());
    let _ = ui.paint().unwrap();
}

#[test]
fn working_range_keeps_valid_typed_values_beyond_the_arc() {
    use pert_ui::testing::Driver;
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let field = find(&ui, &root, "working-field");
    let mut driver = Driver::new(&mut ui);
    for value in ["110", "121"] {
        driver.runtime_mut().focus(&field).unwrap();
        driver.key(KeyCode::F2).unwrap();
        driver.type_text(value).unwrap();
        driver.key(KeyCode::Enter).unwrap();
        assert_eq!(
            text(driver.runtime(), "working-status"),
            ["Above working range · 110.00"]
        );
    }
    driver.key(KeyCode::Escape).unwrap();
    assert_eq!(
        text(driver.runtime(), "working-status"),
        ["Above working range · 110.00"]
    );
}

#[test]
fn price_filter_edits_one_interval_with_two_keyboard_handles() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let filter = find(&ui, &root, "price-range");
    ui.focus(&filter).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    press(&mut ui, KeyCode::Space);
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(text(&ui, "price-status"), ["$21.00 – $59.00"]);
    let reset = find(&ui, &root, "price-reset");
    click(&mut ui, &reset);
    assert_eq!(text(&ui, "price-status"), ["$20.00 – $60.00"]);
}

#[test]
fn wheel_trial_accumulates_only_while_focused() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let pad = find(&ui, &root, "wheel-trial");
    ui.reveal(&pad).unwrap();
    settle(&mut ui);
    let center = ui.bounds(&pad).unwrap().unwrap().center();
    ui.focus(&pad).unwrap();
    settle(&mut ui);
    let scroll = PointerKind::Scroll(pert_ui::Point::new(0., -5.).unwrap());
    let send = |ui: &mut Runtime| {
        ui.pointer_input(pert_ui::PointerEvent::new(center, scroll))
            .unwrap();
        settle(ui);
    };
    for _ in 0..8 {
        send(&mut ui);
    }
    assert_eq!(
        text(&ui, "wheel-result"),
        ["Per event 58.0% · Per 40 px 51.0%"]
    );
    press(&mut ui, KeyCode::Home);
    send(&mut ui);
    ui.clear_focus();
    settle(&mut ui);
    ui.focus(&pad).unwrap();
    settle(&mut ui);
    for _ in 0..7 {
        send(&mut ui);
    }
    assert_eq!(
        text(&ui, "wheel-result"),
        ["Per event 58.0% · Per 40 px 50.0%"]
    );
    ui.clear_focus();
    send(&mut ui);
    assert_eq!(
        text(&ui, "wheel-result"),
        ["Per event 58.0% · Per 40 px 50.0%"]
    );
}

#[test]
fn the_slider_follows_only_a_confirmed_range_extension() {
    use pert_ui::testing::Driver;
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let field = find(&ui, &root, "typed-field");
    let reading = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == "typed-slider")
            .and_then(|c| c.details.semantics)
            .and_then(|s| match s.value {
                Some(SemanticValue::Number { value, minimum, .. }) => Some((value, minimum)),
                _ => None,
            })
    };
    ui.reveal(&field).unwrap();
    ui.focus(&field).unwrap();
    let mut driver = Driver::new(&mut ui);
    driver.key(KeyCode::F2).unwrap();
    driver.type_text("10").unwrap();
    driver.key(KeyCode::Escape).unwrap();
    assert_eq!(reading(driver.runtime()), Some((50., Some(20.))));
    driver.key(KeyCode::F2).unwrap();
    driver.type_text("10").unwrap();
    driver.key(KeyCode::Enter).unwrap();
    assert_eq!(reading(driver.runtime()), Some((10., Some(10.))));
}

#[test]
fn the_channel_overview_tracks_the_inspector_and_stacks_when_narrow() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "properties");
    let page = page(&ui, &root, "properties");
    let bounds = |ui: &Runtime, key| ui.bounds(&find(ui, &page, key)).unwrap().unwrap();
    let preview = bounds(&ui, "channel-preview");
    assert!(preview.x() + preview.width() <= bounds(&ui, "inspector").x());
    assert!(bounds(&ui, "color-input").width() <= 96.);
    let enabled = find(&ui, &page, "enabled-input");
    let before = ui.paint().unwrap().gradients().to_vec();
    click(&mut ui, &enabled);
    assert_eq!(text(&ui, "preview-summary"), ["Audio processing off"]);
    assert_ne!(before, ui.paint().unwrap().gradients());
    click(&mut ui, &enabled);
    let voices = find(&ui, &page, "voices-input");
    ui.focus(&voices).unwrap();
    press(&mut ui, KeyCode::ArrowUp);
    assert!(text(&ui, "preview-summary")[0].contains("4 voices"));
    press(&mut ui, KeyCode::Enter);
    assert!(text(&ui, "preview-summary")[0].contains("5 voices"));
    ui.set_viewport(Viewport::new(680., 800., 1.).unwrap())
        .unwrap();
    settle(&mut ui);
    let preview = bounds(&ui, "channel-preview");
    assert!(preview.y() + preview.height() <= bounds(&ui, "inspector").y());
    assert!(text(&ui, "preview-summary")[0].contains("5 voices"));
}

#[test]
fn matrix_edits_follow_across_all_three_states() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "matrix");
    let check = find(&ui, &root, "m-chk-def");
    click(&mut ui, &check);
    for key in ["m-chk-def", "m-chk-ro", "m-chk-dis"] {
        let snapshot = ui.inspect();
        let item = snapshot.components.iter().find(|c| c.key == key).unwrap();
        assert_eq!(
            item.details.properties["checked"],
            InspectValue::Bool(false)
        );
    }
    let initial = parameter_base(&mut ui, "matrix_gain");
    let slider = find(&ui, &root, "m-sld-def");
    ui.focus(&slider).unwrap();
    press(&mut ui, KeyCode::ArrowRight);
    let gain = parameter_base(&mut ui, "matrix_gain");
    assert_ne!(gain, initial);
    let AnyValue::Continuous(value) = gain else {
        panic!("continuous gain")
    };
    for key in ["m-sld-ro", "m-knb-ro", "m-sld-dis", "m-knb-dis"] {
        let item = ui
            .inspect()
            .components
            .into_iter()
            .find(|c| c.key == key)
            .unwrap();
        let InspectValue::Number(shown) = item.details.properties["value"] else {
            panic!("no value")
        };
        assert_eq!(shown as f32, value);
    }
    let ro = find(&ui, &root, "m-sld-ro");
    ui.focus(&ro).unwrap();
    press(&mut ui, KeyCode::ArrowLeft);
    assert_eq!(parameter_base(&mut ui, "matrix_gain"), gain);
}

#[test]
fn the_amount_diagram_tracks_a_drag_and_cancellation_under_an_overlay() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "input");
    let overlay = find(&ui, &root, "toggle-effective");
    click(&mut ui, &overlay);
    let knob = find(&ui, &root, "knob");
    ui.reveal(&knob).unwrap();
    settle(&mut ui);
    let (x, y) = center_of(&ui, &knob);
    pointer_at(&mut ui, x, y, PointerKind::Move);
    pointer_at(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer_at(&mut ui, x, y - 32., PointerKind::Move);
    let preview = first_parameter(&mut ui).preview.unwrap();
    assert!(preview > 0.);
    assert_eq!(text(&ui, "amount-base-value"), ["0.0%"]);
    assert_eq!(
        text(&ui, "amount-preview-value"),
        [format!("{preview:.1}%")]
    );
    assert_eq!(text(&ui, "amount-effective-value"), ["25.0%"]);
    press(&mut ui, KeyCode::Escape);
    pointer_at(
        &mut ui,
        x,
        y - 32.,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(text(&ui, "amount-preview-value"), ["—"]);
    assert_eq!(text(&ui, "amount-base-value"), ["0.0%"]);
    click(&mut ui, &overlay);
    assert_eq!(text(&ui, "amount-effective-value"), ["0.0%"]);
}

#[test]
fn preview_corner_actions_share_grid_values_and_keep_their_hit_areas() {
    let (mut ui, root) = mounted();
    open(&mut ui, &root, "properties");
    let page = page(&ui, &root, "properties");
    let power = find(&ui, &page, "preview-power");
    let eye = find(&ui, &page, "preview-visible");
    let enabled = find(&ui, &page, "enabled-input");
    let title = find(&ui, &page, "preview-name");
    let input = find(&ui, &page, "name-input");
    let long_name = "Channel with a long name ".repeat(8);
    pert_ui::testing::Driver::new(&mut ui)
        .replace_text(&input, &long_name)
        .unwrap();
    for width in [1208., 680.] {
        ui.set_viewport(Viewport::new(width, 800., 1.25).unwrap())
            .unwrap();
        ui.reveal(&power).unwrap();
        settle(&mut ui);
        let bounds = |ui: &Runtime, id| ui.bounds(id).unwrap().unwrap();
        let caption = ui
            .inspect()
            .components
            .into_iter()
            .find(|item| item.key == "preview-name")
            .unwrap();
        assert_eq!(
            caption.details.properties["truncated"],
            InspectValue::Bool(true)
        );
        assert!(
            matches!(&caption.details.properties["shown"], InspectValue::Text(shown) if shown.ends_with('…'))
        );
        let left = bounds(&ui, &power);
        let right = bounds(&ui, &eye);
        let name = bounds(&ui, &title);
        assert!(left.x() + left.width() <= name.x());
        assert!(name.x() + name.width() <= right.x());
        pointer_click(&mut ui, left.center());
        assert_eq!(text(&ui, "preview-summary"), ["Audio processing off"]);
        press(&mut ui, KeyCode::Tab);
        press(&mut ui, KeyCode::Enter);
        assert_eq!(
            text(&ui, "preview-summary"),
            ["Turn on Visible to show this channel."]
        );
        assert_eq!(bounds(&ui, &power), left);
        assert_eq!(bounds(&ui, &eye), right);
        pointer_click(&mut ui, right.center());
        assert_eq!(text(&ui, "preview-summary"), ["Audio processing off"]);
        click(&mut ui, &power);
        assert!(text(&ui, "preview-summary")[0].contains("4 voices"));
        click(&mut ui, &enabled);
        assert_eq!(text(&ui, "preview-summary"), ["Audio processing off"]);
        click(&mut ui, &enabled);
        assert!(text(&ui, "preview-summary")[0].contains("4 voices"));
    }
}
