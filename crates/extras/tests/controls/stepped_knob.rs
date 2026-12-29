//! A knob over a stepped `Parameter<i64>`: whole steps, exact integers.
use pert_ui::testing::Driver;
use pert_ui::*;
use pert_ui_extras::*;
use std::num::NonZeroU64;

struct Setup {
    ui: Runtime,
    parameter: Parameter<i64>,
    host: ParameterHost<i64>,
    knob: WidgetId,
    center: Point,
}

fn setup(spec: ParameterSpec<i64>) -> Setup {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0).unwrap())
        .unwrap();
    let (parameter, host) = ui
        .parameter(ParameterId::new(1, 1, "voices").unwrap(), spec)
        .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "row",
            Row::new([Element::new(
                "knob",
                Knob::new(parameter.clone()).show_value(true),
            )]),
        ))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let knob = ui.children(&root).unwrap()[0].clone();
    let bounds = ui.bounds(&knob).unwrap().unwrap();
    let center = Point::new(
        bounds.x() + bounds.width() / 2.0,
        bounds.y() + bounds.width() / 2.0,
    )
    .unwrap();
    Setup {
        ui,
        parameter,
        host,
        knob,
        center,
    }
}

fn pointer(ui: &mut Runtime, point: Point, kind: PointerKind) {
    Driver::new(ui).pointer(point, kind).unwrap();
}

fn tap(ui: &mut Runtime, code: KeyCode) {
    ui.key_input(code, KeyAction::Press).unwrap();
    ui.key_input(code, KeyAction::Release).unwrap();
}

fn base(parameter: &Parameter<i64>) -> i64 {
    parameter.snapshot().get().unwrap().base
}

fn travel() -> f32 {
    200.0
}

fn property(ui: &Runtime, name: &str) -> InspectValue {
    ui.inspect()
        .components
        .iter()
        .find(|c| c.key == "knob")
        .unwrap()
        .details
        .properties[name]
        .clone()
}

#[test]
fn small_drag_movements_add_up_to_whole_steps() {
    let Setup {
        mut ui,
        parameter,
        center,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Voices", 1, 7, 1).unwrap());
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    // Each move is a tenth of one step's travel: alone it reaches no step.
    let step = travel() / 6.0;
    let mut seen = Vec::new();
    for i in 1..=20 {
        let at = center.offset(0.0, -step * i as f32 / 10.0).unwrap();
        pointer(&mut ui, at, PointerKind::Move);
        let preview = parameter.snapshot().get().unwrap().preview.unwrap_or(1);
        if seen.last() != Some(&preview) {
            seen.push(preview);
        }
    }
    assert_eq!(seen, [1, 2, 3], "the dial visits each whole value in turn");
    let end = center.offset(0.0, -step * 2.0).unwrap();
    pointer(&mut ui, end, PointerKind::Release(PointerButton::Primary));
    assert_eq!(base(&parameter), 3);
    assert_eq!(
        property(&ui, "normalized"),
        InspectValue::Number((2.0_f32 / 6.0).to_string().parse().unwrap()),
        "the dial shows the value's own position"
    );
}

#[test]
fn a_drag_within_one_step_records_no_edit() {
    let Setup {
        mut ui,
        parameter,
        center,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Voices", 1, 7, 4).unwrap());
    let revision = parameter.snapshot().get().unwrap().revision;
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let nudge = center.offset(0.0, -travel() / 60.0).unwrap();
    pointer(&mut ui, nudge, PointerKind::Move);
    pointer(&mut ui, nudge, PointerKind::Release(PointerButton::Primary));
    let snapshot = parameter.snapshot().get().unwrap();
    assert_eq!((snapshot.base, snapshot.preview), (4, None));
    assert_eq!(snapshot.revision, revision, "nothing was committed");
}

#[test]
fn keys_and_wheel_move_by_steps_and_reset_restores_the_default() {
    let Setup {
        mut ui,
        parameter,
        knob,
        center,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Voices", 1, 7, 4).unwrap());
    ui.focus(&knob).unwrap();
    tap(&mut ui, KeyCode::ArrowUp);
    assert_eq!(base(&parameter), 5);
    // Shift is not finer than a step.
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    tap(&mut ui, KeyCode::ArrowDown);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)
        .unwrap();
    assert_eq!(base(&parameter), 4);
    // Six steps: a tenth of them rounds down to nothing, so a page is one.
    tap(&mut ui, KeyCode::PageUp);
    assert_eq!(base(&parameter), 5);
    tap(&mut ui, KeyCode::End);
    assert_eq!(base(&parameter), 7);
    tap(&mut ui, KeyCode::Home);
    assert_eq!(base(&parameter), 1);
    pointer(
        &mut ui,
        center,
        PointerKind::Scroll(Point::new(0.0, -1.0).unwrap()),
    );
    assert_eq!(base(&parameter), 2);
    tap(&mut ui, KeyCode::Backspace);
    assert_eq!(base(&parameter), 4);
    tap(&mut ui, KeyCode::End);
    // A double-click restores the default in one edit.
    for _ in 0..2 {
        pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        pointer(
            &mut ui,
            center,
            PointerKind::Release(PointerButton::Primary),
        );
    }
    assert_eq!(base(&parameter), 4);
}

#[test]
fn a_large_integer_is_shown_kept_and_stepped_exactly() {
    let Setup {
        mut ui,
        parameter,
        knob,
        center,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Seed", 0, 4_294_967_295, 4_294_967_295).unwrap());
    assert_eq!(
        property(&ui, "value"),
        InspectValue::Text("4294967295".into())
    );
    assert_eq!(
        property(&ui, "readout"),
        InspectValue::Text("4294967295".into())
    );
    // Touching and releasing the dial keeps the value.
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&parameter), 4_294_967_295);
    ui.focus(&knob).unwrap();
    tap(&mut ui, KeyCode::ArrowDown);
    assert_eq!(base(&parameter), 4_294_967_294);
    ui.flush(ui.now()).unwrap();
    assert_eq!(
        property(&ui, "value"),
        InspectValue::Text("4294967294".into())
    );
}

#[test]
fn a_value_above_two_to_the_24_steps_by_exactly_one() {
    let Setup {
        mut ui,
        parameter,
        knob,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Seed", 0, 1 << 40, (1 << 24) + 1).unwrap());
    ui.focus(&knob).unwrap();
    tap(&mut ui, KeyCode::ArrowUp);
    assert_eq!(base(&parameter), (1 << 24) + 2);
}

#[test]
fn a_coarse_lattice_with_a_negative_minimum_stays_on_the_lattice() {
    let spec = ParameterSpec::stepped("Octave", -3, 5, -1)
        .unwrap()
        .with_step(NonZeroU64::new(2).unwrap())
        .unwrap();
    let Setup {
        mut ui,
        parameter,
        knob,
        center,
        host: _host,
        ..
    } = setup(spec);
    ui.focus(&knob).unwrap();
    tap(&mut ui, KeyCode::ArrowUp);
    assert_eq!(base(&parameter), 1);
    tap(&mut ui, KeyCode::Home);
    assert_eq!(base(&parameter), -3);
    // A quarter of the travel is one of four steps.
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let up = center.offset(0.0, -travel() / 4.0).unwrap();
    pointer(&mut ui, up, PointerKind::Move);
    pointer(&mut ui, up, PointerKind::Release(PointerButton::Primary));
    assert_eq!(base(&parameter), -1);
}

#[test]
fn a_single_value_domain_shows_and_keeps_its_value() {
    let Setup {
        mut ui,
        parameter,
        knob,
        center,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Fixed", 5, 5, 5).unwrap());
    ui.focus(&knob).unwrap();
    tap(&mut ui, KeyCode::ArrowUp);
    tap(&mut ui, KeyCode::End);
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let up = center.offset(0.0, -travel()).unwrap();
    pointer(&mut ui, up, PointerKind::Move);
    pointer(&mut ui, up, PointerKind::Release(PointerButton::Primary));
    assert_eq!(base(&parameter), 5);
    assert_eq!(property(&ui, "value"), InspectValue::Text("5".into()));
}

#[test]
fn a_nudge_within_one_step_keeps_the_double_click() {
    let Setup {
        mut ui,
        parameter,
        center,
        host,
        ..
    } = setup(ParameterSpec::stepped("Voices", 1, 7, 4).unwrap());
    host.write_base(6).unwrap();
    ui.flush(ui.now()).unwrap();
    let nudge = center.offset(0.0, -1.0).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, nudge, PointerKind::Move);
    pointer(&mut ui, nudge, PointerKind::Release(PointerButton::Primary));
    assert_eq!(base(&parameter), 6);
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&parameter), 4, "the second press is a double-click");
}

#[test]
fn a_drag_shows_the_step_it_reached_not_the_pointer() {
    let Setup {
        mut ui,
        parameter,
        center,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Voices", 1, 7, 1).unwrap());
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    // A step and a quarter up: the value rounds to 2 and the dial stays on it.
    let at = center.offset(0.0, -travel() / 6.0 * 1.25).unwrap();
    pointer(&mut ui, at, PointerKind::Move);
    assert_eq!(parameter.snapshot().get().unwrap().preview, Some(2));
    assert_eq!(
        property(&ui, "normalized"),
        InspectValue::Number((1.0_f32 / 6.0).to_string().parse().unwrap())
    );
    pointer(&mut ui, at, PointerKind::Release(PointerButton::Primary));
}

#[test]
fn an_odd_integer_above_two_to_the_53_stays_exact() {
    let odd = (1_i64 << 53) + 1;
    let Setup {
        mut ui,
        parameter,
        knob,
        host: _host,
        ..
    } = setup(ParameterSpec::stepped("Seed", 0, i64::MAX, odd).unwrap());
    assert_eq!(property(&ui, "value"), InspectValue::Text(odd.to_string()));
    ui.focus(&knob).unwrap();
    tap(&mut ui, KeyCode::ArrowUp);
    assert_eq!(base(&parameter), odd + 1);
    tap(&mut ui, KeyCode::ArrowUp);
    assert_eq!(base(&parameter), odd + 2);
    ui.flush(ui.now()).unwrap();
    assert_eq!(
        property(&ui, "value"),
        InspectValue::Text((odd + 2).to_string())
    );
}

#[test]
fn a_double_click_at_the_default_still_previews_before_it_commits() {
    use std::{cell::RefCell, rc::Rc};
    let Setup {
        mut ui,
        parameter,
        center,
        host,
        ..
    } = setup(ParameterSpec::stepped("Voices", 1, 7, 4).unwrap());
    let previews = Rc::new(RefCell::new(Vec::new()));
    let outcomes = Rc::new(RefCell::new(Vec::new()));
    let seen = outcomes.clone();
    let _monitor = host
        .on_outcome(move |event| {
            seen.borrow_mut().push(event.outcome.clone());
            Ok(())
        })
        .unwrap();
    let heard = previews.clone();
    host.on_preview(move |event| {
        heard.borrow_mut().push(event.value);
        Ok(())
    })
    .unwrap();
    // The value already is the default: the reset is still one complete
    // begin, preview and commit, as the documented reset protocol says.
    for _ in 0..2 {
        pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        pointer(
            &mut ui,
            center,
            PointerKind::Release(PointerButton::Primary),
        );
    }
    ui.flush(ui.now()).unwrap();
    assert_eq!(base(&parameter), 4);
    assert_eq!(previews.borrow().as_slice(), [4]);
    assert!(
        matches!(
            outcomes.borrow().as_slice(),
            [
                EditOutcome::Cancelled,
                EditOutcome::Committed { value: 4, .. }
            ]
        ),
        "{:?}",
        outcomes.borrow()
    );
}

#[test]
fn shift_does_not_change_stepped_drag_travel() {
    for shifts in [[false, false], [true, true], [false, true], [true, false]] {
        let Setup {
            mut ui,
            parameter,
            center,
            host: _host,
            ..
        } = setup(ParameterSpec::stepped("Count", 0, 20, 0).unwrap());
        if shifts[0] {
            ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
        }
        pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        for (i, shift) in shifts.into_iter().enumerate() {
            if i == 1 && shift != shifts[0] {
                ui.key_input(
                    KeyCode::ShiftLeft,
                    if shift {
                        KeyAction::Press
                    } else {
                        KeyAction::Release
                    },
                )
                .unwrap();
            }
            let at = center.offset(0.0, -((i + 1) as f32 * 10.0)).unwrap();
            pointer(&mut ui, at, PointerKind::Move);
            assert_eq!(
                parameter.snapshot().get().unwrap().preview,
                Some(i as i64 + 1)
            );
            if i == 1 {
                pointer(&mut ui, at, PointerKind::Release(PointerButton::Primary));
            }
        }
        assert_eq!(base(&parameter), 2);
    }
}

/// A number for a tool is one edit, and never moved to the nearest step.
#[test]
fn a_stepped_knob_takes_whole_steps_only() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 200.0, 1.0).unwrap())
        .unwrap();
    let step = std::num::NonZeroU64::new(2).unwrap();
    let spec = ParameterSpec::stepped("Voices", 1, 9, 1).unwrap();
    let spec = spec.with_step(step).unwrap();
    let id = ParameterId::new(1, 1, "voices").unwrap();
    let (voices, _host) = ui.parameter(id, spec).unwrap();
    let knob = ui
        .mount_tree(Element::new("knob", Knob::new(voices.clone())))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    for (number, expected, outcome) in [
        (5.0, 5, SetNumberOutcome::Set),
        (5.5, 5, SetNumberOutcome::Refused),
        (6.0, 5, SetNumberOutcome::Refused),
        (7.0, 7, SetNumberOutcome::Set),
        (1e19, 7, SetNumberOutcome::Refused),
    ] {
        assert_eq!(ui.set_number(&knob, number).unwrap(), outcome, "{number}");
        assert_eq!(voices.snapshot().get().unwrap().base, expected);
    }
    assert_eq!(voices.snapshot().get().unwrap().revision.get(), 2);
}
