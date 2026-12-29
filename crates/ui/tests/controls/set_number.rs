//! Setting a number without a gesture, through the public facade.
use crate::support::{self, frame, key};
use pert_ui::{SetNumberOutcome as Set, *};

fn ui() -> Runtime {
    let ui = support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
        .unwrap();
    ui
}

/// Mounts and shows `component`.
fn mount(ui: &mut Runtime, key: &'static str, component: impl Component + 'static) -> WidgetId {
    let id = ui.mount_tree(Element::new(key, component)).unwrap();
    frame(ui);
    id
}

#[test]
fn a_parameter_control_takes_a_number_as_one_edit() {
    let mut ui = ui();
    let spec = ParameterSpec::new("Level", 0.0, 2.0, 1.0).unwrap();
    let (level, host) = ui
        .parameter(ParameterId::new(1, 1, "level").unwrap(), spec)
        .unwrap();
    let now = |level: &Parameter<f32>| {
        let snapshot = level.snapshot().get().unwrap();
        assert!(snapshot.preview.is_none());
        (snapshot.base, snapshot.revision.get())
    };
    let slider = mount(&mut ui, "control-1", Slider::new(level.clone()));
    let inline = mount(&mut ui, "control-2", InlineSlider::new(level.clone()));
    let number = InlineDecimal::for_parameter(level.clone());
    let number = mount(&mut ui, "control-3", number);
    // Each writes the exact number, also between the steps of its keys.
    for (index, (id, value)) in [(&slider, 0.3), (&inline, 1.234), (&number, 0.1)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(ui.set_number(id, value).unwrap(), Set::Set);
        assert_eq!(now(&level), (value as f32, index as u64 + 1));
        frame(&mut ui);
        // The value already: no edit.
        assert_eq!(ui.set_number(id, value).unwrap(), Set::Set);
        for wrong in [
            -0.1,
            -1e-46,
            2.000_000_01,
            2.1,
            f64::NAN,
            f64::INFINITY,
            1e300,
        ] {
            assert_eq!(ui.set_number(id, wrong).unwrap(), Set::Refused, "{wrong}");
        }
        assert_eq!(now(&level), (value as f32, index as u64 + 1));
        assert!(ui.focused().is_none());
    }
    // Text that is typed but not confirmed is somebody's, and stays.
    for id in [&inline, &number] {
        ui.focus(id).unwrap();
        frame(&mut ui);
        key(&mut ui, KeyCode::Enter);
        frame(&mut ui);
        assert_eq!(ui.set_number(id, 1.0).unwrap(), Set::Unavailable);
        key(&mut ui, KeyCode::Escape);
        frame(&mut ui);
    }
    // So is a key that is down.
    ui.focus(&slider).unwrap();
    frame(&mut ui);
    ui.key_input(KeyCode::ArrowUp, KeyAction::Press).unwrap();
    assert_eq!(ui.set_number(&slider, 1.0).unwrap(), Set::Unavailable);
    key(&mut ui, KeyCode::Escape);
    ui.key_input(KeyCode::ArrowUp, KeyAction::Release).unwrap();
    assert_eq!(now(&level).1, 3);
    host.replace_spec(level.spec().unwrap().read_only())
        .unwrap();
    // Before and after the controls have seen that it takes no edits.
    for _ in 0..2 {
        for id in [&slider, &inline, &number] {
            assert_eq!(ui.set_number(id, 1.0).unwrap(), Set::Unavailable);
        }
        frame(&mut ui);
    }
    assert_eq!(now(&level).0, 0.1);
}

#[test]
fn a_number_field_saves_what_its_rules_allow() {
    let mut ui = ui();
    let value = ui.signal(5_i64);
    let rule = |value: i64| match value {
        4 => Err(InputRejection::new("Not four")),
        value => Ok(value.max(1)),
    };
    let field = IntegerInput::new(value.clone()).range(0, 10).unwrap();
    let field = mount(&mut ui, "control-4", field.normalize(rule).unwrap());
    for (number, expected, outcome) in [
        (7.0, 7, Set::Set),
        (4.0, 7, Set::Refused),
        // The rule would store another number.
        (0.0, 7, Set::Refused),
        (11.0, 7, Set::Refused),
        (2.5, 7, Set::Refused),
    ] {
        assert_eq!(ui.set_number(&field, number).unwrap(), outcome, "{number}");
        frame(&mut ui);
        assert_eq!(value.get().unwrap(), expected);
    }
    ui.focus(&field).unwrap();
    frame(&mut ui);
    ui.text_input("1").unwrap();
    assert_eq!(ui.set_number(&field, 3.0).unwrap(), Set::Unavailable);
    key(&mut ui, KeyCode::Escape);
    assert_eq!(ui.set_number(&field, 3.0).unwrap(), Set::Set);
    assert_eq!(value.get().unwrap(), 3);

    let plain = ui.signal(0.5_f64);
    let decimal = mount(&mut ui, "control-5", InlineDecimal::new(plain.clone()));
    assert_eq!(ui.set_number(&decimal, 0.123_456_789).unwrap(), Set::Set);
    assert_eq!(plain.get().unwrap(), 0.123_456_789);
    let locked = mount(
        &mut ui,
        "control-6",
        DecimalInput::new(plain.clone()).read_only(),
    );
    assert_eq!(ui.set_number(&locked, 1.0).unwrap(), Set::Unavailable);
}

#[test]
fn only_a_visible_number_is_set() {
    let mut ui = ui();
    let (text, number) = (ui.signal(String::new()), ui.signal(1_i64));
    let field = mount(&mut ui, "control-7", TextField::new(text));
    assert_eq!(ui.set_number(&field, 1.0).unwrap(), Set::NotOffered);
    let page = Tab::new("page", "Page", Element::new("label", Label::new("Shown")));
    let hidden = Element::new("number", IntegerInput::new(number.clone()));
    let root = mount(
        &mut ui,
        "tabs",
        Tabs::new([page, Tab::new("other", "Other", hidden)]),
    );
    let hidden = ui.find_descendant(&root, "number").unwrap().unwrap();
    let refused = ui.set_number(&hidden, 2.0);
    assert!(matches!(refused, Err(RuntimeError::Hidden)));
    ui.unmount(&root).unwrap();
    let gone = ui.set_number(&hidden, 2.0);
    assert!(matches!(gone, Err(RuntimeError::Unmounted)));
    assert_eq!(number.get().unwrap(), 1);
}

/// Each call sees the parameter as it is, not as the last flush left it.
#[test]
fn a_number_meets_the_parameter_as_it_is_now() {
    let mut ui = ui();
    let spec = ParameterSpec::new("Level", 0.0, 0.7, 0.5).unwrap();
    let id = ParameterId::new(1, 1, "level").unwrap();
    let (level, host) = ui.parameter(id, spec).unwrap();
    let base = |level: &Parameter<f32>| level.snapshot().get().unwrap().base;
    let previews = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = previews.clone();
    let _monitor = host.on_outcome(|_| Ok(())).unwrap();
    host.on_preview(move |_| {
        seen.set(seen.get() + 1);
        Ok(())
    })
    .unwrap();
    let (may_edit, enabled) = (ui.signal(true), ui.signal(true));
    let slider = Slider::new(level.clone()).editable(may_edit.read_only());
    let slider = mount(&mut ui, "slider", slider.enabled(enabled.read_only()));
    let field = InlineDecimal::for_parameter(level.clone()).editable(may_edit.read_only());
    let field = mount(&mut ui, "field", field.enabled(enabled.read_only()));
    let other = mount(&mut ui, "other", Slider::new(level.clone()));
    for id in [&slider, &field] {
        // One after another without a flush, and after a write of the host.
        previews.set(0);
        assert_eq!(ui.set_number(id, 0.2).unwrap(), Set::Set);
        assert_eq!(ui.set_number(id, 0.3).unwrap(), Set::Set);
        assert_eq!(previews.get(), 2);
        host.write_base(0.4).unwrap();
        // The bound as it is shown, though `0.7_f32` is a little less.
        assert_eq!(ui.set_number(id, 0.7).unwrap(), Set::Set);
        assert_eq!(base(&level), 0.7);
        frame(&mut ui);

        // Another view holds the parameter. Its preview is not the value.
        ui.focus(&other).unwrap();
        frame(&mut ui);
        ui.key_input(KeyCode::Home, KeyAction::Press).unwrap();
        for flushed in [false, true] {
            assert_eq!(level.snapshot().get().unwrap().preview, Some(0.0));
            for number in [0.0, 0.7, 0.1, 9.0] {
                let outcome = ui.set_number(id, number).unwrap();
                assert_eq!(outcome, Set::Unavailable, "{number} {flushed}");
            }
            frame(&mut ui);
        }
        let shown = ui.inspect().components;
        assert!(shown.iter().all(|shown| {
            let semantics = shown.details.semantics.as_ref();
            semantics.is_none_or(|semantics| !semantics.invalid)
        }));
        key(&mut ui, KeyCode::Escape);
        ui.key_input(KeyCode::Home, KeyAction::Release).unwrap();
        frame(&mut ui);
        assert_eq!(base(&level), 0.7);

        // Permission that ends and returns, without a flush in between.
        for permission in [&may_edit, &enabled] {
            permission.set(false).unwrap();
            for number in [0.7, 0.1, 9.0] {
                assert_eq!(ui.set_number(id, number).unwrap(), Set::Unavailable);
            }
            permission.set(true).unwrap();
            assert_eq!(ui.set_number(id, 0.65).unwrap(), Set::Set);
        }
        let spec = level.spec().unwrap();
        host.replace_spec(spec.clone().read_only()).unwrap();
        assert_eq!(ui.set_number(id, 0.5).unwrap(), Set::Unavailable);
        host.replace_spec(spec).unwrap();
        assert_eq!(ui.set_number(id, 0.5).unwrap(), Set::Set);
        assert_eq!(ui.set_number(id, 0.6).unwrap(), Set::Set);
        frame(&mut ui);
    }
}

/// A callback that fails has the value already, and nothing stays open.
#[test]
fn a_failed_report_leaves_no_draft() {
    let mut ui = ui();
    let failing = |_: &mut EventContext, _| Err(ApplicationError::from("the disk is full").into());
    let count = ui.signal(1_i64);
    let field = IntegerInput::new(count.clone()).on_save(failing);
    let field = mount(&mut ui, "field", field);
    assert!(ui.set_number(&field, 2.0).is_err());
    assert_eq!(count.get().unwrap(), 2);
    assert_eq!(ui.set_number(&field, 2.0).unwrap(), Set::Set);
    let spec = ParameterSpec::stepped("Voices", 1, 9, 1).unwrap();
    let id = ParameterId::new(1, 1, "voices").unwrap();
    let (voices, _host) = ui.parameter(id, spec).unwrap();
    let field = IntegerInput::for_parameter(voices.clone()).on_save(failing);
    let field = mount(&mut ui, "voices", field);
    assert!(ui.set_number(&field, 2.0).is_err());
    let snapshot = voices.snapshot().get().unwrap();
    assert_eq!((snapshot.base, snapshot.edit_source), (2, None));
}

#[test]
fn the_strips_of_a_color_picker_take_a_number() {
    let mut ui = ui();
    let color = ui.signal(Color::from_srgb8(255, 0, 0, 255));
    let picker = mount(
        &mut ui,
        "picker",
        ColorPicker::new(color.clone()).alpha(true),
    );
    let parts = ui.children(&picker).unwrap();
    let number = |ui: &Runtime, id: &WidgetId| {
        let id = ui.inspection_id(id).unwrap();
        let all = ui.inspect().components;
        let shown = all.into_iter().find(|shown| shown.id == id).unwrap();
        match shown.details.semantics.and_then(|shown| shown.value) {
            Some(SemanticValue::Number { value, .. }) => Some(value),
            _ => None,
        }
    };
    let strips: Vec<_> = (parts.iter())
        .filter(|id| number(&ui, id).is_some())
        .cloned()
        .collect();
    let [hue, alpha] = &strips[..] else {
        panic!("{strips:?}");
    };
    assert_eq!(ui.set_number(&parts[0], 0.5).unwrap(), Set::NotOffered);
    assert_eq!(ui.set_number(hue, 120.0).unwrap(), Set::Set);
    assert_eq!(ui.set_number(alpha, 0.5).unwrap(), Set::Set);
    assert_eq!(ui.set_number(hue, 360.000_001).unwrap(), Set::Refused);
    assert_eq!(ui.set_number(alpha, -1e-46).unwrap(), Set::Refused);
    frame(&mut ui);
    assert_eq!(number(&ui, hue), Some(120.0));
    assert_eq!(number(&ui, alpha), Some(0.5));
    assert_eq!(color.get().unwrap().to_hex(), "#00ff0080");
}

/// The dialog is named also where a press would tell of the menu open in it.
#[test]
fn the_dialog_that_blocks_a_component_is_named() {
    let mut ui = ui();
    let (dialog, chosen) = (DialogController::new(&ui), ui.signal(1));
    let level = ui.signal(1_i64);
    let choices = [Choice::new(1, "One"), Choice::new(2, "Two")];
    let select = Select::new(&ui, chosen, choices).unwrap();
    let below = Element::new("level", IntegerInput::new(level.clone()));
    let content = Element::new("choice", select);
    let root = mount(&mut ui, "main", Dialog::new(dialog.clone(), below, content));
    let level = ui.find_descendant(&root, "level").unwrap().unwrap();
    assert_eq!(ui.blocking_dialog(&level).unwrap(), None);
    dialog.open().unwrap();
    frame(&mut ui);
    let corner = ui.press_target(&ui.primary_window(), Point::default());
    let Ok(PressTarget::Blocked { surface, .. }) = corner else {
        panic!("{corner:?}");
    };
    let select = ui.find_descendant(&root, "choice").unwrap().unwrap();
    ui.focus(&ui.find_descendant(&select, "select").unwrap().unwrap())
        .unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    let refused = ui.set_number(&level, 2.0);
    assert!(matches!(refused, Err(RuntimeError::ModalBlocked)));
    let blocking = ui.blocking_dialog(&level).unwrap().unwrap();
    assert_eq!(blocking, surface);
    let mut all = ui.inspect().components.into_iter();
    assert!(all.any(|shown| {
        let semantics = shown.details.semantics.as_ref();
        shown.visible && semantics.is_some_and(|shown| shown.role == SemanticRole::ListBox)
    }));
    assert_eq!(ui.blocking_dialog(&select).unwrap(), None);
}
