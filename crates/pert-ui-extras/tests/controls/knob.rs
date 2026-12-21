//! The knob shares the slider's edit protocol with a rotary presentation.
use pert_ui::testing::Driver;
use pert_ui::*;
use pert_ui_extras::*;
use std::time::Duration;

#[test]
fn effective_indicator_accepts_only_distinct_positions_and_preserves_base() {
    use std::num::NonZeroU64;
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(100., 100., 1.).unwrap())
        .unwrap();
    let spec = ParameterSpec::stepped("Value", 0, 10, 2)
        .unwrap()
        .with_step(NonZeroU64::new(2).unwrap())
        .unwrap();
    let (param, host) = ui
        .parameter(ParameterId::new(1, 1, "p").unwrap(), spec)
        .unwrap();
    ui.mount_tree(Element::new(
        "dial",
        Knob::new(param.clone()).show_effective(true),
    ))
    .unwrap();
    let mut paint = |value| {
        host.set_effective(value).unwrap();
        ui.flush(ui.now()).unwrap();
        ui.paint().unwrap().commands().len()
    };
    let idle = paint(None);
    assert_eq!(paint(Some(4)), idle + 1);
    for value in [2, 3, -2, 12] {
        assert_eq!(paint(Some(value)), idle);
    }
    assert_eq!(paint(Some(4)), idle + 1);
    host.remove().unwrap();
    ui.flush(ui.now()).unwrap();
    assert_eq!(ui.paint().unwrap().commands().len(), idle);
    assert_eq!(param.snapshot().get().unwrap().base, 2);
}

struct Setup {
    ui: Runtime,
    parameter: Parameter<f32>,
    host: ParameterHost<f32>,
    root: WidgetId,
    knob: WidgetId,
    center: Point,
}

fn setup(knob: impl FnOnce(Parameter<f32>) -> Knob) -> Setup {
    setup_spec(
        ParameterSpec::new("Value", -100.0, 100.0, 0.0).unwrap(),
        knob,
    )
}

fn setup_spec(spec: ParameterSpec<f32>, knob: impl FnOnce(Parameter<f32>) -> Knob) -> Setup {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0).unwrap())
        .unwrap();
    let (parameter, host) = ui
        .parameter(ParameterId::new(1, 1, "value").unwrap(), spec)
        .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "row",
            Row::new([Element::new("knob", knob(parameter.clone()))]),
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
        root,
        knob,
        center,
    }
}

fn pointer(ui: &mut Runtime, point: Point, kind: PointerKind) {
    Driver::new(ui).pointer(point, kind).unwrap();
}

fn base(parameter: &Parameter<f32>) -> f32 {
    parameter.snapshot().get().unwrap().base
}

fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-3, "{actual} != {expected}");
}

fn travel() -> f32 {
    200.0
}

#[test]
fn default_size_is_the_themed_diameter_and_grows_for_the_readout() {
    let plain = setup(Knob::new);
    let diameter = 40.0;
    let bounds = plain.ui.bounds(&plain.knob).unwrap().unwrap();
    assert_eq!((bounds.width(), bounds.height()), (diameter, diameter));
    let readout = setup(|p| Knob::new(p).show_value(true));
    let bounds = readout.ui.bounds(&readout.knob).unwrap().unwrap();
    assert!(bounds.height() > diameter);
    assert!(bounds.width() >= diameter);
}

#[test]
fn press_keeps_the_value_and_vertical_drag_moves_relative_to_it() {
    let Setup {
        mut ui,
        parameter,
        center,
        host: _host,
        ..
    } = setup(Knob::new);
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let snapshot = parameter.snapshot().get().unwrap();
    // The press begins an edit without jumping to the pointer position.
    assert_eq!((snapshot.base, snapshot.preview), (0.0, None));
    // Upward by a quarter of the travel adds a quarter of the 200-wide range.
    let up = center.offset(0.0, -travel() / 4.0).unwrap();
    pointer(&mut ui, up, PointerKind::Move);
    assert_near(parameter.snapshot().get().unwrap().preview.unwrap(), 50.0);
    // Horizontal movement does not change a knob.
    pointer(&mut ui, up.offset(80.0, 0.0).unwrap(), PointerKind::Move);
    assert_near(parameter.snapshot().get().unwrap().preview.unwrap(), 50.0);
    pointer(&mut ui, up, PointerKind::Release(PointerButton::Primary));
    assert_near(base(&parameter), 50.0);
    assert_eq!(parameter.snapshot().get().unwrap().revision.get(), 1);
}

#[test]
fn shift_divides_drag_sensitivity_by_ten() {
    let Setup {
        mut ui,
        parameter,
        center,
        host: _host,
        ..
    } = setup(Knob::new);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let down = center.offset(0.0, travel() / 4.0).unwrap();
    pointer(&mut ui, down, PointerKind::Move);
    pointer(&mut ui, down, PointerKind::Release(PointerButton::Primary));
    assert_near(base(&parameter), -5.0);
}

#[test]
fn escape_cancels_a_drag_and_keeps_the_base() {
    let Setup {
        mut ui,
        parameter,
        knob,
        center,
        host: _host,
        ..
    } = setup(Knob::new);
    ui.focus(&knob).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center.offset(0.0, -40.0).unwrap(),
        PointerKind::Move,
    );
    assert!(parameter.snapshot().get().unwrap().preview.is_some());
    ui.key_input(KeyCode::Escape, KeyAction::Press).unwrap();
    let snapshot = parameter.snapshot().get().unwrap();
    assert_eq!((snapshot.base, snapshot.preview), (0.0, None));
    // The release after a cancellation commits nothing.
    pointer(
        &mut ui,
        center.offset(0.0, -40.0).unwrap(),
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&parameter), 0.0);
    assert_eq!(parameter.snapshot().get().unwrap().revision.get(), 0);
}

#[test]
fn double_click_resets_to_the_default_in_one_edit() {
    let Setup {
        mut ui,
        parameter,
        host,
        center,
        ..
    } = setup(Knob::new);
    host.write_base(60.0).unwrap();
    ui.flush(Duration::from_millis(10)).unwrap();
    for time in [20, 200] {
        ui.flush(Duration::from_millis(time)).unwrap();
        pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        pointer(
            &mut ui,
            center,
            PointerKind::Release(PointerButton::Primary),
        );
    }
    assert_eq!(base(&parameter), 0.0);
    // A third press starts a new sequence instead of resetting again.
    host.write_base(30.0).unwrap();
    ui.flush(Duration::from_millis(300)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&parameter), 30.0);
}

#[test]
fn a_click_records_no_edit_and_a_double_click_exactly_one() {
    let Setup {
        mut ui,
        parameter,
        host,
        center,
        ..
    } = setup(Knob::new);
    host.write_base(60.0).unwrap();
    ui.flush(Duration::from_millis(10)).unwrap();
    let revision = |p: &Parameter<f32>| p.snapshot().get().unwrap().revision.get();
    let before = revision(&parameter);
    let click = |ui: &mut Runtime| {
        pointer(ui, center, PointerKind::Press(PointerButton::Primary));
        pointer(ui, center, PointerKind::Release(PointerButton::Primary));
    };
    ui.flush(Duration::from_millis(20)).unwrap();
    click(&mut ui);
    assert_eq!(revision(&parameter), before, "a lone click commits nothing");
    ui.flush(Duration::from_millis(200)).unwrap();
    click(&mut ui);
    assert_eq!(base(&parameter), 0.0);
    assert_eq!(
        revision(&parameter),
        before + 1,
        "the double-click is one committed edit"
    );
}

#[test]
fn rebinding_a_knob_ends_its_click_sequence() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0).unwrap())
        .unwrap();
    let spec = || ParameterSpec::new("Value", -100.0, 100.0, 0.0).unwrap();
    let (first, _first_host) = ui
        .parameter(ParameterId::new(1, 1, "first").unwrap(), spec())
        .unwrap();
    let (second, second_host) = ui
        .parameter(ParameterId::new(1, 2, "second").unwrap(), spec())
        .unwrap();
    second_host.write_base(40.0).unwrap();
    let row = |p: &Parameter<f32>| vec![Element::new("knob", Knob::new(p.clone()))];
    let root = ui
        .mount_tree(Element::new("row", Row::new(row(&first))))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let knob = ui.children(&root).unwrap()[0].clone();
    let bounds = ui.bounds(&knob).unwrap().unwrap();
    let center = Point::new(
        bounds.x() + bounds.width() / 2.0,
        bounds.y() + bounds.width() / 2.0,
    )
    .unwrap();
    ui.flush(Duration::from_millis(20)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    ui.reconcile_children(&root, row(&second)).unwrap();
    ui.flush(Duration::from_millis(100)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&second), 40.0, "no reset across parameters");
}

#[test]
fn slow_presses_and_a_drag_before_a_press_are_not_a_double_click() {
    let Setup {
        mut ui,
        parameter,
        host,
        center,
        ..
    } = setup(Knob::new);
    host.write_base(60.0).unwrap();
    ui.flush(Duration::from_millis(10)).unwrap();
    for time in [20, 800] {
        ui.flush(Duration::from_millis(time)).unwrap();
        pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        pointer(
            &mut ui,
            center,
            PointerKind::Release(PointerButton::Primary),
        );
    }
    assert_eq!(base(&parameter), 60.0);
    // A press that moved the value was a drag; a quick press after it is not
    // the second half of a double-click.
    ui.flush(Duration::from_millis(2000)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let up = center.offset(0.0, -travel() / 20.0).unwrap();
    pointer(&mut ui, up, PointerKind::Move);
    pointer(&mut ui, up, PointerKind::Release(PointerButton::Primary));
    assert_near(base(&parameter), 70.0);
    ui.flush(Duration::from_millis(2100)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_near(base(&parameter), 70.0);
}

#[test]
fn keyboard_and_wheel_match_the_slider() {
    let Setup {
        mut ui,
        parameter,
        knob,
        center,
        host: _host,
        ..
    } = setup(Knob::new);
    ui.focus(&knob).unwrap();
    let tap = |ui: &mut Runtime, code| {
        ui.key_input(code, KeyAction::Press).unwrap();
        ui.key_input(code, KeyAction::Release).unwrap();
    };
    tap(&mut ui, KeyCode::ArrowUp);
    assert_near(base(&parameter), 2.0);
    tap(&mut ui, KeyCode::PageDown);
    assert_near(base(&parameter), -18.0);
    tap(&mut ui, KeyCode::End);
    assert_near(base(&parameter), 100.0);
    tap(&mut ui, KeyCode::Home);
    assert_near(base(&parameter), -100.0);
    tap(&mut ui, KeyCode::Backspace);
    assert_eq!(base(&parameter), 0.0);
    pointer(
        &mut ui,
        center,
        PointerKind::Scroll(Point::new(0.0, -1.0).unwrap()),
    );
    assert_near(base(&parameter), 2.0);
}

#[test]
fn inspection_reports_slider_semantics() {
    let Setup { mut ui, host, .. } = setup(Knob::new);
    host.write_base(25.0).unwrap();
    ui.flush(ui.now()).unwrap();
    let snapshot = ui.inspect();
    let component = snapshot
        .components
        .iter()
        .find(|c| c.key == "knob")
        .unwrap();
    let semantics = component.details.semantics.as_ref().unwrap();
    assert_eq!(semantics.role, SemanticRole::Slider);
    assert_eq!(semantics.name.as_deref(), Some("Value"));
    assert_eq!(
        component.details.properties["value"],
        InspectValue::Number(25.0)
    );
}

#[test]
fn arc_origin_changes_in_place_and_only_the_painted_arc() {
    let Setup {
        mut ui,
        parameter,
        root,
        knob,
        host: _host,
        ..
    } = setup(Knob::new);
    // At the default value the minimum origin fills a value arc.
    let primary = Palette::dark().color(ColorRole::Primary);
    let active = |scene: &DisplayList| {
        scene
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::DrawVector { paint: pert_ui::Paint::Solid(color), .. } if *color == primary))
            .count()
    };
    let minimum = active(&ui.paint().unwrap());
    let bounds = ui.bounds(&knob).unwrap();
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "knob",
            Knob::new(parameter.clone()).arc_origin(ArcOrigin::Default),
        )],
    )
    .unwrap();
    ui.flush(ui.now()).unwrap();
    assert_eq!(ui.children(&root).unwrap(), vec![knob.clone()]);
    assert_eq!(ui.bounds(&knob).unwrap(), bounds);
    // The default origin at the default value draws no value arc.
    let at_default = active(&ui.paint().unwrap());
    assert_eq!(at_default, 1, "only the radial pointer remains active");
    assert!(minimum > at_default);
    assert_eq!(base(&parameter), 0.0);
}

#[test]
fn removal_during_a_drag_cancels_the_edit() {
    let Setup {
        mut ui,
        parameter,
        root,
        center,
        host: _host,
        ..
    } = setup(Knob::new);
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center.offset(0.0, -40.0).unwrap(),
        PointerKind::Move,
    );
    assert!(parameter.snapshot().get().unwrap().preview.is_some());
    ui.reconcile_children(&root, Vec::new()).unwrap();
    ui.flush(ui.now()).unwrap();
    let snapshot = parameter.snapshot().get().unwrap();
    assert_eq!((snapshot.base, snapshot.preview), (0.0, None));
    assert_eq!(snapshot.revision.get(), 0);
}

#[test]
fn a_press_without_movement_commits_the_exact_starting_value() {
    // Shared with the slider: a Shift press keeps a slider relative, and
    // releasing it unmoved must not commit a normalized round trip.
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
        .unwrap();
    let (parameter, host) = ui
        .parameter(
            ParameterId::new(1, 1, "value").unwrap(),
            ParameterSpec::new("Value", 0.0, 100.0, 50.0).unwrap(),
        )
        .unwrap();
    host.write_base(60.0).unwrap();
    let root = ui
        .mount_tree(Element::new(
            "row",
            Row::new([Element::new("slider", Slider::new(parameter.clone()))]),
        ))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let slider = ui.children(&root).unwrap()[0].clone();
    let bounds = ui.bounds(&slider).unwrap().unwrap();
    let point = Point::new(
        bounds.x() + bounds.width() / 3.0,
        bounds.y() + bounds.height() / 2.0,
    )
    .unwrap();
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    pointer(&mut ui, point, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, point, PointerKind::Release(PointerButton::Primary));
    assert_eq!(base(&parameter), 60.0);
}

#[test]
fn a_double_click_needs_the_second_press_near_the_first_and_pairs_are_consumed() {
    let Setup {
        mut ui,
        parameter,
        host,
        center,
        ..
    } = setup(Knob::new);
    let click = |ui: &mut Runtime, time: u64, at: Point| {
        ui.flush(Duration::from_millis(time)).unwrap();
        pointer(ui, at, PointerKind::Press(PointerButton::Primary));
        pointer(ui, at, PointerKind::Release(PointerButton::Primary));
    };
    host.write_base(60.0).unwrap();
    // Five pixels away horizontally: two single clicks.
    let aside = center.offset(5.0, 0.0).unwrap();
    click(&mut ui, 10, center);
    click(&mut ui, 100, aside);
    assert_eq!(base(&parameter), 60.0);
    // Four quick presses in place are two double clicks: each resets.
    click(&mut ui, 1000, center);
    click(&mut ui, 1100, center);
    assert_eq!(base(&parameter), 0.0);
    host.write_base(25.0).unwrap();
    click(&mut ui, 1200, center);
    assert_eq!(base(&parameter), 25.0, "the third press starts a new pair");
    click(&mut ui, 1300, center);
    assert_eq!(base(&parameter), 0.0);
}

#[test]
fn a_refused_press_does_not_arm_a_double_click() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0).unwrap())
        .unwrap();
    let (parameter, host) = ui
        .parameter(
            ParameterId::new(1, 1, "value").unwrap(),
            ParameterSpec::new("Value", -100.0, 100.0, 0.0).unwrap(),
        )
        .unwrap();
    let allowed = ui.signal(false);
    let knob = ui
        .mount_tree(Element::new(
            "knob",
            Knob::new(parameter.clone()).enabled(&allowed),
        ))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let bounds = ui.bounds(&knob).unwrap().unwrap();
    let center = Point::new(
        bounds.x() + bounds.width() / 2.0,
        bounds.y() + bounds.width() / 2.0,
    )
    .unwrap();
    host.write_base(60.0).unwrap();
    ui.flush(Duration::from_millis(10)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    allowed.set(true).unwrap();
    ui.flush(Duration::from_millis(100)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&parameter), 60.0);
}

#[test]
fn an_enabled_knob_whose_edit_is_refused_does_not_arm_a_double_click() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0).unwrap())
        .unwrap();
    let (parameter, host) = ui
        .parameter(
            ParameterId::new(1, 1, "value").unwrap(),
            ParameterSpec::new("Value", -100.0, 100.0, 0.0).unwrap(),
        )
        .unwrap();
    // A sink that fails while `failing` is set faults the parameter, and a
    // faulted parameter refuses new edits although the knob is enabled.
    let failing = std::rc::Rc::new(std::cell::Cell::new(true));
    let sink = failing.clone();
    let monitor = host
        .on_outcome(move |_| {
            if sink.get() {
                Err(SinkError::new(SinkErrorKind::Full, "busy"))
            } else {
                Ok(())
            }
        })
        .unwrap();
    let knob = ui
        .mount_tree(Element::new("knob", Knob::new(parameter.clone())))
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let bounds = ui.bounds(&knob).unwrap().unwrap();
    let center = Point::new(
        bounds.x() + bounds.width() / 2.0,
        bounds.y() + bounds.width() / 2.0,
    )
    .unwrap();
    ui.focus(&knob).unwrap();
    ui.key_input(KeyCode::ArrowUp, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::ArrowUp, KeyAction::Release).unwrap();
    ui.flush(Duration::from_millis(10)).unwrap();
    assert!(monitor.snapshot().is_faulted());
    let stepped = base(&parameter);
    // The refused press begins no edit and counts nothing.
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    assert_eq!(parameter.snapshot().get().unwrap().edit_source, None);
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    // Recover, then press again within the double-click interval.
    failing.set(false);
    let retained = monitor.snapshot().terminal.unwrap();
    host.retry_outcome(&retained.token).unwrap();
    assert!(!monitor.snapshot().is_faulted());
    ui.flush(Duration::from_millis(100)).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    assert!(
        parameter.snapshot().get().unwrap().edit_source.is_some(),
        "the recovered press begins an edit"
    );
    pointer(
        &mut ui,
        center,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(base(&parameter), stepped, "no reset to the default");
    assert_ne!(stepped, 0.0);
}

#[test]
fn changing_the_face_preserves_the_drag() {
    let Setup {
        mut ui,
        parameter,
        host: _host,
        root,
        knob,
        center,
    } = setup(Knob::new);
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center.offset(0.0, -20.0).unwrap(),
        PointerKind::Move,
    );
    let before = parameter.snapshot().get().unwrap();
    let bounds = ui.bounds(&knob).unwrap();
    for variant in [
        KnobVariant::Diode,
        KnobVariant::Orbit,
        KnobVariant::Bakelite,
    ] {
        ui.reconcile_children(
            &root,
            vec![Element::new(
                "knob",
                Knob::new(parameter.clone()).variant(variant),
            )],
        )
        .unwrap();
        ui.flush(ui.now()).unwrap();
        let now = parameter.snapshot().get().unwrap();
        assert_eq!(
            (now.preview, now.edit_source),
            (before.preview, before.edit_source)
        );
        assert_eq!(ui.bounds(&knob).unwrap(), bounds);
    }
    pointer(
        &mut ui,
        center.offset(0.0, -20.0).unwrap(),
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(Some(base(&parameter)), before.preview);
}

#[test]
fn compact_faces_show_the_active_extent_on_both_sides_of_default() {
    let mut pictures = Vec::new();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for variant in [
            KnobVariant::Bakelite,
            KnobVariant::Orbit,
            KnobVariant::Diode,
        ] {
            let Setup { mut ui, host, .. } =
                setup(|p| Knob::new(p).variant(variant).arc_origin(ArcOrigin::Default));
            ui.set_viewport(Viewport::new(40.0, 40.0, 1.25).unwrap())
                .unwrap();
            ui.theme().set_mode(mode).unwrap();
            ui.theme().set_density(Density::Compact).unwrap();
            let primary = ui
                .theme()
                .palette(mode)
                .unwrap()
                .color(ColorRole::Primary)
                .to_srgb8();
            let mut counts = Vec::new();
            for v in [-100.0, -50.0, 0.0, 50.0, 100.0] {
                host.write_base(v).unwrap();
                ui.flush(ui.now()).unwrap();
                let frame = pert_ui::cpu::CpuRenderer::new()
                    .render(&ui.paint().unwrap())
                    .unwrap();
                let count = frame
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel.iter().zip(primary).all(|(a, b)| a.abs_diff(b) < 30))
                    .count();
                counts.push(count);
                if v == 50.0 {
                    assert!(!pictures.contains(&frame.pixels().to_vec()));
                    pictures.push(frame.pixels().to_vec());
                }
            }
            assert!(counts[2] > 0, "{variant:?} pointer at rest");
            assert!(
                counts[0] > counts[1]
                    && counts[1] > counts[2]
                    && counts[2] < counts[3]
                    && counts[3] < counts[4],
                "{mode:?} {variant:?} {counts:?}"
            );
        }
    }
}

#[test]
fn a_readout_follows_the_selected_style_and_restores_the_live_default() {
    let Setup {
        mut ui,
        parameter,
        root,
        knob,
        host: _host,
        ..
    } = setup(|p| Knob::new(p).show_value(true));
    let bounds = |ui: &Runtime| ui.bounds(&knob).unwrap().unwrap();
    let original = bounds(&ui);
    let describe = |ui: &mut Runtime, dial| {
        ui.reconcile_children(&root, vec![Element::new("knob", dial)])
            .unwrap();
        ui.flush(ui.now()).unwrap();
    };
    let dial = || Knob::new(parameter.clone());
    describe(&mut ui, dial().show_value(true).style(TextStyle::Heading));
    let heading = bounds(&ui);
    assert!(heading.height() > original.height());
    ui.theme()
        .set_metrics(
            Density::Standard,
            ThemeMetrics::default()
                .with_metric(MetricRole::MicroSize, Length::from(32))
                .unwrap(),
        )
        .unwrap();
    ui.flush(ui.now()).unwrap();
    assert_eq!(bounds(&ui), heading);
    describe(&mut ui, dial().show_value(true));
    assert!(bounds(&ui).height() > heading.height());
    let mut hidden = dial();
    assert_eq!(hidden.reconcile(dial().style(TextStyle::Heading)), None);
    assert_eq!(
        hidden.reconcile(dial().variant(KnobVariant::Diode)),
        Some(Invalidation::Paint)
    );
}

#[test]
fn each_face_uses_live_theme_roles_for_hover_focus_conflict_and_disabled_state() {
    for variant in [
        KnobVariant::Bakelite,
        KnobVariant::Orbit,
        KnobVariant::Diode,
    ] {
        let Setup {
            mut ui,
            host,
            parameter,
            root,
            knob,
            center,
        } = setup(|p| Knob::new(p).variant(variant).show_value(true));
        let palette = Palette::dark()
            .with_color(ColorRole::Primary, Color::from_srgb8(10, 240, 44, 255))
            .with_color(
                ColorRole::SurfaceHover,
                Color::from_srgb8(173, 22, 198, 255),
            );
        ui.theme().set_palette(ThemeMode::Dark, palette).unwrap();
        let uses = |scene: &DisplayList, role| {
            let color = palette.color(role);
            scene.commands().iter().any(|command| match command {
                DrawCommand::DrawVector {
                    paint: pert_ui::Paint::Solid(paint),
                    ..
                } => *paint == color,
                DrawCommand::DrawShape { fill, border, .. } => {
                    let solid = |paint| matches!(paint, Paint::Solid(c) if c == color);
                    fill.is_some_and(solid) || border.is_some_and(|b| solid(b.paint()))
                }
                DrawCommand::DrawMask { paint, .. } => {
                    matches!(paint, Paint::Solid(c) if *c == color)
                }
                DrawCommand::FillRect { color: fill, .. } => *fill == color,
                _ => false,
            })
        };
        ui.flush(ui.now()).unwrap();
        let idle = ui.paint().unwrap();
        assert!(uses(&idle, ColorRole::Primary));
        assert!(uses(&idle, ColorRole::SurfaceContainer));
        pointer(&mut ui, center, PointerKind::Move);
        ui.focus(&knob).unwrap();
        ui.flush(ui.now()).unwrap();
        let hover = ui.paint().unwrap();
        assert!(uses(&hover, ColorRole::SurfaceHover));
        assert!(uses(&hover, ColorRole::FocusRing));
        pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
        pointer(
            &mut ui,
            center.offset(0.0, -10.0).unwrap(),
            PointerKind::Move,
        );
        host.write_base(17.0).unwrap();
        ui.flush(ui.now()).unwrap();
        let rejected = ui.paint().unwrap();
        assert!(uses(&rejected, ColorRole::Error));
        assert!(!uses(&rejected, ColorRole::FocusRing));
        let bounds = ui.bounds(&knob).unwrap().unwrap();
        assert!(bounds.height() > bounds.width());
        let error_border = |scene: &DisplayList| {
            scene
                .commands()
                .iter()
                .find_map(|c| match c {
                    DrawCommand::DrawShape {
                        geometry: ShapeGeometry::Rect { rect, .. },
                        border: Some(b),
                        ..
                    } if b.paint() == Paint::Solid(palette.color(ColorRole::Error)) => {
                        Some((*rect, b.width().get()))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (face, width) = error_border(&rejected);
        assert_eq!(face.height(), face.width());
        assert!(face.height() < bounds.height());
        Driver::new(&mut ui).clear_focus().unwrap();
        let (rest, thin) = error_border(&ui.paint().unwrap());
        assert_eq!(face, rest);
        assert!(thin < width);
        ui.reconcile_children(
            &root,
            vec![Element::new(
                "knob",
                Knob::new(parameter).disabled().variant(variant),
            )],
        )
        .unwrap();
        ui.flush(ui.now()).unwrap();
        let disabled = ui.paint().unwrap();
        assert!(uses(&disabled, ColorRole::Muted));
        assert!(!uses(&disabled, ColorRole::Primary));
        assert!(!uses(&disabled, ColorRole::SurfaceHover));
    }
}

#[test]
fn nonlinear_reset_previews_and_commits_the_exact_typed_default() {
    for (min, max, default, mapping) in [
        (
            0.0,
            128.0,
            1.0,
            ParameterMapping::Power(PowerExponent::new(2.0).unwrap()),
        ),
        (20.0, 20_000.0, 440.0, ParameterMapping::Logarithmic),
    ] {
        let spec = ParameterSpec::new("Value", min, max, default)
            .unwrap()
            .with_mapping(mapping)
            .unwrap();
        let Setup {
            mut ui,
            parameter,
            host,
            knob,
            center,
            ..
        } = setup_spec(spec, Knob::new);
        ui.focus(&knob).unwrap();
        for double_click in [false, true] {
            host.write_base(min).unwrap();
            ui.flush(Duration::from_millis(10)).unwrap();
            let before = parameter.snapshot().get().unwrap().revision.get();
            if double_click {
                for time in [20, 200] {
                    ui.flush(Duration::from_millis(time)).unwrap();
                    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
                    pointer(
                        &mut ui,
                        center,
                        PointerKind::Release(PointerButton::Primary),
                    );
                }
            } else {
                ui.key_input(KeyCode::Backspace, KeyAction::Press).unwrap();
                let snapshot = parameter.snapshot().get().unwrap();
                assert_eq!((snapshot.base, snapshot.preview), (min, Some(default)));
                ui.key_input(KeyCode::Backspace, KeyAction::Release)
                    .unwrap();
            }
            let snapshot = parameter.snapshot().get().unwrap();
            assert_eq!(
                (snapshot.base, snapshot.preview, snapshot.revision.get()),
                (default, None, before + 1)
            );
        }
    }
}

#[test]
fn a_drag_past_the_end_that_moved_the_pointer_still_commits() {
    let Setup {
        mut ui,
        host,
        center,
        ..
    } = setup(Knob::new);
    host.write_base(100.0).unwrap();
    ui.flush(ui.now()).unwrap();
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    let up = center.offset(0.0, -travel() / 4.0).unwrap();
    pointer(&mut ui, up, PointerKind::Move);
    pointer(&mut ui, up, PointerKind::Release(PointerButton::Primary));
    // The value stayed at the maximum, but the continuous knob moved, so its
    // gesture ends in a commit rather than a cancellation.
    let outcome = ui
        .inspect()
        .components
        .iter()
        .find(|c| c.key == "knob")
        .unwrap()
        .details
        .properties
        .get("edit_outcome")
        .cloned();
    assert!(
        matches!(&outcome, Some(InspectValue::Text(text)) if text.starts_with("Committed")),
        "{outcome:?}"
    );
}

#[test]
fn page_keys_step_continuous_controls_by_the_same_bits_as_before() {
    let Setup {
        mut ui,
        parameter,
        knob,
        host: _host,
        ..
    } = setup_spec(
        ParameterSpec::new("Value", 0.0, 1.0, 0.0).unwrap(),
        Knob::new,
    );
    ui.focus(&knob).unwrap();
    ui.key_input(KeyCode::PageUp, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::PageUp, KeyAction::Release).unwrap();
    assert_eq!(base(&parameter).to_bits(), (0.01_f32 * 10.0).to_bits());
}

#[test]
fn a_knob_turned_through_many_values_adds_no_coverage_resource()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(120.0, 120.0, 1.25)?)?;
    let (level, _host) = ui.parameter(
        ParameterId::new(1, 1, "level")?,
        ParameterSpec::new("Level", 0.0, 1.0, 0.0)?,
    )?;
    let knob = ui.mount_tree(Element::new("level", Knob::new(level.clone())))?;
    ui.flush(ui.now())?;
    ui.focus(&knob)?;
    let mut values = Vec::new();
    for _ in 0..200 {
        ui.key_input(KeyCode::ArrowUp, KeyAction::Press)?;
        ui.key_input(KeyCode::ArrowUp, KeyAction::Release)?;
        ui.flush(ui.now())?;
        let scene = ui.paint()?;
        assert!(scene.masks().is_empty() && scene.images().is_empty());
        assert!(
            scene
                .commands()
                .iter()
                .any(|c| matches!(c, DrawCommand::DrawShape { .. }))
        );
        values.push(level.snapshot().get()?.base);
    }
    values.dedup();
    assert!(values.len() > 50, "{} distinct values", values.len());
    Ok(())
}

#[test]
fn density_tracks_identical_metric_presets_and_diameter_can_be_overridden() {
    let Setup { mut ui, knob, .. } = setup(Knob::new);
    let theme = ui.theme();
    theme
        .set_metrics(Density::Compact, ThemeMetrics::default())
        .unwrap();
    theme.set_density(Density::Compact).unwrap();
    ui.flush(ui.now()).unwrap();
    assert_eq!(ui.bounds(&knob).unwrap().unwrap().width(), 32.0);
    let custom = setup(|p| Knob::new(p).diameter(Length::from(64)));
    assert_eq!(
        custom.ui.bounds(&custom.knob).unwrap().unwrap().width(),
        64.0
    );
}

#[test]
fn the_dial_never_enters_inline_text_editing() {
    let mut setup = setup(Knob::new);
    assert_eq!(
        setup
            .ui
            .text_command(&setup.knob, TextCommand::BeginEdit)
            .unwrap(),
        TextCommandOutcome::NotAnEditor
    );
}

#[test]
fn travel_changes_on_redescription_and_zero_stroke_omits_the_face() {
    let Setup {
        mut ui,
        parameter,
        root,
        center,
        host: _host,
        ..
    } = setup(Knob::new);
    let describe = |travel| {
        Knob::new(parameter.clone())
            .travel(Length::from(travel))
            .stroke(Length::from(0))
    };
    ui.reconcile_children(&root, vec![Element::new("knob", describe(100_u16))])
        .unwrap();
    ui.flush(ui.now()).unwrap();
    assert!(!ui.paint().unwrap().commands().iter().any(|c| matches!(
        c,
        DrawCommand::DrawShape { .. } | DrawCommand::DrawVector { .. }
    )));
    pointer(&mut ui, center, PointerKind::Press(PointerButton::Primary));
    pointer(
        &mut ui,
        center.offset(0.0, -25.0).unwrap(),
        PointerKind::Release(PointerButton::Primary),
    );
    assert_near(base(&parameter), 50.0);
}

#[test]
fn reference_marks_replace_without_layout_and_paint_once_per_position() {
    use pert_ui::parameter::NormalizedValue;
    let lo = NormalizedValue::MIN;
    let hi = NormalizedValue::MAX;
    let s = setup(Knob::new);
    let new = || Knob::new(s.parameter.clone());
    let mut dial = new().markers([lo, hi]);
    assert_eq!(dial.reconcile(new().markers([hi, lo, hi])), None);
    assert_eq!(
        dial.reconcile(new().markers([lo, hi]).markers([hi])),
        Some(Invalidation::Paint)
    );
    for variant in [
        KnobVariant::Bakelite,
        KnobVariant::Orbit,
        KnobVariant::Diode,
    ] {
        let count = |marks: Vec<_>| {
            let mut s = setup(|p| Knob::new(p).variant(variant).markers(marks));
            s.ui.paint().unwrap().commands().len()
        };
        assert_eq!(count(vec![hi, lo, hi]), count(vec![]) + 2);
    }
}

#[test]
fn working_range_is_paint_only_and_keeps_the_full_domain() {
    use pert_ui::parameter::NormalizedValue;
    let lo = NormalizedValue::MIN;
    let hi = NormalizedValue::MAX;
    let spec = ParameterSpec::new("Speed", 0., 120., 110.).unwrap();
    let end = spec.normalize(&100.).unwrap();
    let mut plain = setup_spec(spec.clone(), Knob::new);
    let mut s = setup_spec(spec, |p| Knob::new(p).working_range(lo, end).unwrap());
    assert_eq!(
        s.ui.paint().unwrap().commands().len(),
        plain.ui.paint().unwrap().commands().len() + 1
    );
    let dial = || Knob::new(s.parameter.clone());
    assert!(matches!(
        dial().working_range(hi, lo),
        Err(ParameterError::InvalidRange)
    ));
    assert!(dial().working_range(lo, lo).is_err());
    let mut current = dial();
    assert_eq!(
        current.reconcile(dial().working_range(lo, end).unwrap()),
        Some(Invalidation::Paint)
    );
    assert_eq!(
        current.reconcile(
            dial()
                .working_range(lo, hi)
                .unwrap()
                .working_range(lo, end)
                .unwrap()
        ),
        None
    );
    let mut driver = Driver::new(&mut s.ui);
    let mut drag = driver.begin_drag(s.center).unwrap();
    drag.move_to(s.center.offset(0., -5.).unwrap()).unwrap();
    assert!(s.parameter.snapshot().get().unwrap().preview.unwrap() > 110.);
    drag.cancel().unwrap();
    assert_eq!(s.parameter.snapshot().get().unwrap().base, 110.);
    driver.key(KeyCode::End).unwrap();
    assert_eq!(s.parameter.snapshot().get().unwrap().base, 120.);
}

#[test]
fn knob_monitor_rejects_drag_wheel_and_keys_but_tracks_host_changes() {
    let mut s = setup(|p| Knob::new(p).read_only().editable(true));
    s.ui.focus(&s.knob).unwrap();
    pointer(
        &mut s.ui,
        s.center,
        PointerKind::Press(PointerButton::Primary),
    );
    let end = s.center.offset(0., -30.).unwrap();
    pointer(&mut s.ui, end, PointerKind::Move);
    assert_eq!(s.parameter.snapshot().get().unwrap().preview, None);
    pointer(&mut s.ui, end, PointerKind::Release(PointerButton::Primary));
    pointer(
        &mut s.ui,
        s.center,
        PointerKind::Scroll(Point::new(0., -1.).unwrap()),
    );
    for action in [KeyAction::Press, KeyAction::Release] {
        s.ui.key_input(KeyCode::End, action).unwrap();
    }
    assert_eq!(base(&s.parameter), 0.);
    s.host.write_base(42.).unwrap();
    s.ui.flush(s.ui.now()).unwrap();
    let details =
        s.ui.inspect()
            .components
            .into_iter()
            .find(|item| item.key == "knob")
            .unwrap()
            .details;
    assert_eq!(details.properties["value"], InspectValue::Number(42.));
    assert!(details.semantics.unwrap().read_only);
}

#[test]
fn knob_monitor_revocation_breaks_a_double_click_pair() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = setup(Knob::new);
    let allowed = s.ui.signal(true);
    s.ui.reconcile_children(
        &s.root,
        vec![Element::new(
            "knob",
            Knob::new(s.parameter.clone()).editable(&allowed),
        )],
    )?;
    s.host.write_base(60.)?;
    s.ui.flush(s.ui.now())?;
    Driver::new(&mut s.ui).click_at(s.center)?;
    for permission in [false, true] {
        allowed.set(permission)?;
        s.ui.flush(s.ui.now())?;
    }
    Driver::new(&mut s.ui).click_at(s.center)?;
    assert_eq!(base(&s.parameter), 60.);
    Driver::new(&mut s.ui).click_at(s.center)?;
    assert_eq!(base(&s.parameter), 0.);
    Ok(())
}
