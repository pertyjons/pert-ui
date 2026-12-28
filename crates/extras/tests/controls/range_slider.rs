use pert_ui::testing::{Driver, HostIntegration};
use pert_ui::*;
use pert_ui_extras::*;
use std::num::NonZeroU32;
use std::time::Duration;

fn prices(a: i32, b: i32) -> SliderRange {
    SliderRange::stepped(0, 100, a, b, NonZeroU32::MIN).unwrap()
}
fn setup(range: SliderRange) -> (Runtime, Signal<SliderRange>, Signal<bool>, WidgetId) {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(216., 50., 1.).unwrap())
        .unwrap();
    let value = ui.signal(range);
    let enabled = ui.signal(true);
    let slider = RangeSlider::new(&ui, value.clone(), "Prices")
        .unwrap()
        .enabled(&enabled);
    let root = ui.mount_tree(slider.key("prices")).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    (ui, value, enabled, root)
}
fn at(x: f32) -> Point {
    Point::new(x, 24.).unwrap()
}

#[test]
fn values_validate_both_endpoints_and_gap() {
    let step = NonZeroU32::new(5).unwrap();
    assert!(SliderRange::continuous(0., 1., 0.4, f64::NAN).is_err());
    assert!(SliderRange::continuous(0., 1., 0.8, 0.2).is_err());
    assert!(SliderRange::stepped(0, 99, 10, 30, step).is_err());
    assert!(SliderRange::stepped(0, 100, 11, 30, step).is_err());
    let range = SliderRange::stepped(0, 100, 10, 30, step).unwrap();
    assert!(range.with_minimum_gap(21.).is_err());
    assert!(range.with_minimum_gap(12.).is_err());
    assert!(range.with_minimum_gap(f64::NAN).is_err());
}

#[test]
fn band_commits_once_and_never_resurrects_a_cancelled_edit() {
    let (mut ui, value, enabled, _) = setup(prices(20, 60));
    let mut driver = Driver::new(&mut ui);
    let before = value.revision();
    let mut drag = driver.begin_drag(at(88.)).unwrap();
    drag.move_to(at(200.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(20, 60));
    drag.cancel().unwrap();
    assert_eq!(value.revision(), before);
    driver.drag(at(88.), at(200.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(60, 100));
    assert_eq!(value.revision(), before + 1);
    let mut drag = driver.begin_drag(at(128.)).unwrap();
    drag.move_to(at(80.)).unwrap();
    value.set(prices(60, 90)).unwrap();
    drag.release().unwrap();
    assert_eq!(value.get().unwrap(), prices(60, 90));
    let mut drag = driver.begin_drag(at(128.)).unwrap();
    drag.move_to(at(80.)).unwrap();
    enabled.set(false).unwrap();
    drag.release().unwrap();
    assert_eq!(value.get().unwrap(), prices(60, 90));
}

#[test]
fn coincident_handles_are_reachable_and_keyboard_obeys_the_gap() {
    let (mut ui, value, _, root) = setup(prices(0, 0));
    ui.focus(&root).unwrap();
    let mut driver = Driver::new(&mut ui);
    driver.drag(at(10.), at(30.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(0, 10));
    value.set(prices(100, 100)).unwrap();
    driver.settle().unwrap();
    driver.drag(at(205.), at(185.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(90, 100));
    let limited = prices(20, 60).with_minimum_gap(5.).unwrap();
    value.set(limited).unwrap();
    driver.settle().unwrap();
    driver.key(KeyCode::End).unwrap();
    assert_eq!(value.get().unwrap().start(), 55.);
    driver.key(KeyCode::Space).unwrap();
    driver.key(KeyCode::ArrowRight).unwrap();
    assert_eq!(value.get().unwrap().end(), 61.);
}

#[test]
fn continuous_drag_preserves_the_grab_offset_and_cancel_on_capture_loss() {
    let initial = SliderRange::continuous(-1., 1., -0.5, 0.5).unwrap();
    let (mut ui, value, _, _) = setup(initial);
    let mut driver = Driver::new(&mut ui);
    let mut drag = driver.begin_drag(at(60.)).unwrap();
    drag.move_to(at(110.)).unwrap();
    drop(drag);
    driver.settle().unwrap();
    assert_eq!(value.get().unwrap(), initial);
    driver.drag(at(60.), at(110.)).unwrap();
    assert_eq!(value.get().unwrap().start(), 0.);
}

#[test]
fn continuous_endpoint_can_reach_a_fractional_gap() {
    let initial = SliderRange::continuous(0., 1., 0., 1.)
        .unwrap()
        .with_minimum_gap(0.1)
        .unwrap();
    let (mut ui, value, _, root) = setup(initial);
    ui.focus(&root).unwrap();
    Driver::new(&mut ui).key(KeyCode::End).unwrap();
    let v = value.get().unwrap();
    assert!(v.end() - v.start() >= 0.1);
    assert!((v.start() - 0.9).abs() < 1e-12);
}

#[test]
fn same_frame_steps_observe_each_other_and_endpoints_do_not_write() {
    let (mut ui, value, _, root) = setup(prices(20, 60));
    ui.focus(&root).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    for key in [
        KeyCode::ArrowRight,
        KeyCode::ArrowRight,
        KeyCode::Space,
        KeyCode::End,
    ] {
        ui.key_input(key, KeyAction::Press).unwrap();
        ui.key_input(key, KeyAction::Release).unwrap();
    }
    assert_eq!(value.get().unwrap(), prices(22, 100));
    let before = value.revision();
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
    assert_eq!(value.revision(), before);
    assert!(
        SliderRange::continuous(0., 1., 0., 0.7)
            .unwrap()
            .with_minimum_gap(0.7)
            .is_ok()
    );
    assert!(SliderRange::continuous(-f64::MAX, f64::MAX, 0., 0.).is_err());
}

#[test]
fn keyboard_writes_repaint_the_selected_band() {
    let (mut ui, _, _, root) = setup(prices(20, 60));
    ui.focus(&root).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let band = |ui: &mut Runtime| {
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawShape {
                    geometry: ShapeGeometry::Rect { rect, .. },
                    ..
                } if rect.height() == 2. => Some(rect.width()),
                _ => None,
            })
            .next_back()
            .unwrap()
    };
    let before = band(&mut ui);
    Driver::new(&mut ui).key(KeyCode::ArrowRight).unwrap();
    assert!(band(&mut ui) < before);
}

#[test]
fn themed_thumbs_hover_and_pointer_travel_follow_density() {
    let (mut ui, value, enabled, _) = setup(prices(0, 100));
    ui.theme().set_density(Density::Comfortable).unwrap();
    let metrics = ui.theme().metrics(Density::Comfortable).unwrap();
    let icon = metrics.metric(MetricRole::IconSize);
    let shape = Shape::rounded(Length::new(metrics.metric(MetricRole::CornerRadius)).unwrap());
    let hover = ui
        .theme()
        .palette(ui.theme().mode().unwrap())
        .unwrap()
        .color(ColorRole::SurfaceHover);
    let shows_hover = |ui: &mut Runtime| {
        ui.paint().unwrap().commands().iter().any(|c| {
            matches!(
                c,
                DrawCommand::DrawShape {
                    geometry: ShapeGeometry::Rect { rect, shape: s },
                    fill: Some(Paint::Solid(color)), ..
                } if *color == hover && *s == shape && rect.height() == icon
            )
        })
    };
    let mut driver = Driver::new(&mut ui);
    driver.settle().unwrap();
    driver.pointer(at(10.), PointerKind::Move).unwrap();
    assert!(shows_hover(&mut ui));
    let scene = ui.paint().unwrap();
    let clearance = metrics.metric(MetricRole::FocusWidth) + Painter::FOCUS_CONTRAST_WIDTH;
    let thumbs = scene
        .commands()
        .iter()
        .filter(|c| {
            matches!(
                c,
                DrawCommand::DrawShape { geometry: ShapeGeometry::Rect { rect, shape: s }, .. }
                    if rect.width() == icon - 2. * clearance && rect.height() == icon * 0.65 && *s == shape
            )
        })
        .count();
    assert_eq!(thumbs, 2);
    Driver::new(&mut ui).drag(at(10.), at(108.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(50, 100));
    enabled.set(false).unwrap();
    Driver::new(&mut ui).settle().unwrap();
    assert!(!shows_hover(&mut ui));
}

#[test]
fn a_stationary_press_at_a_decimal_gap_does_not_write() {
    let initial = SliderRange::continuous(0., 1., 0.2, 1.)
        .unwrap()
        .with_minimum_gap(0.8)
        .unwrap();
    let (mut ui, value, _, _) = setup(initial);
    let revision = value.revision();
    let mut driver = Driver::new(&mut ui);
    driver.click_at(at(48.)).unwrap();
    assert_eq!(value.get().unwrap(), initial);
    driver.key(KeyCode::ArrowRight).unwrap();
    assert_eq!(value.revision(), revision);
}

#[test]
fn midpoint_at_maximum_moves_the_start_and_shift_moves_the_pair() {
    let (mut ui, value, _, _) = setup(prices(100, 100));
    assert!(matches!(
        RangeSlider::new(&ui, value.clone(), " "),
        Err(LayoutError::BlankLabel)
    ));
    let mut driver = Driver::new(&mut ui);
    driver.drag(at(208.), at(188.)).unwrap();
    assert_eq!(value.get().unwrap(), prices(90, 100));
    let mut shift = |code| {
        driver
            .chord(
                KeyChord::new(CommandKey::Named(code), Modifiers::default()).shifted(),
                code,
            )
            .unwrap()
    };
    shift(KeyCode::Home);
    assert_eq!(value.get().unwrap(), prices(0, 10));
    shift(KeyCode::ArrowRight);
    assert_eq!(value.get().unwrap(), prices(1, 11));
    shift(KeyCode::End);
    assert_eq!(value.get().unwrap(), prices(90, 100));
}

#[test]
fn same_source_keeps_the_preview_while_escape_and_rebinding_cancel_it() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 200., 1.).unwrap())
        .unwrap();
    let first = ui.signal(prices(20, 60));
    let second = ui.signal(prices(10, 50));
    let slider = |ui: &Runtime, source: &Signal<SliderRange>| {
        RangeSlider::new(ui, source.clone(), "Interval")
            .unwrap()
            .key("range")
    };
    let root = ui
        .mount_tree(Column::new([slider(&ui, &first)]).key("root"))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let tip = |ui: &Runtime| {
        ui.inspect()
            .components
            .iter()
            .any(|c| c.key == "drag-tip" && c.visible)
    };
    let press = PointerKind::Press(PointerButton::Primary);
    let release = PointerKind::Release(PointerButton::Primary);
    let pointer = |ui: &mut Runtime, x, kind| {
        Driver::new(ui)
            .pointer(Point::new(x, 12.).unwrap(), kind)
            .unwrap()
    };
    pointer(&mut ui, 80., press);
    Driver::new(&mut ui).key(KeyCode::Escape).unwrap();
    pointer(&mut ui, 100., release);
    assert_eq!(first.get().unwrap(), prices(20, 60));
    for rebind in [false, true] {
        pointer(&mut ui, 80., press);
        pointer(&mut ui, 100., PointerKind::Move);
        assert!(tip(&ui));
        let snapshot = ui.inspect();
        let properties = &snapshot
            .components
            .iter()
            .find(|c| c.key == "range")
            .unwrap()
            .details
            .properties;
        assert_eq!(properties["active"], InspectValue::Text("range".into()));
        assert_ne!(properties["start"], InspectValue::Number(20.));
        assert_ne!(properties["end"], InspectValue::Number(60.));
        ui.reconcile_children(
            &root,
            vec![slider(&ui, if rebind { &second } else { &first })],
        )
        .unwrap();
        Driver::new(&mut ui).settle().unwrap();
        assert_eq!(tip(&ui), !rebind);
        if !rebind {
            Driver::new(&mut ui).key(KeyCode::Escape).unwrap();
            assert!(!tip(&ui));
        }
        pointer(&mut ui, 100., release);
        assert_eq!(first.get().unwrap(), prices(20, 60));
        assert_eq!(second.get().unwrap(), prices(10, 50));
    }
}

#[test]
fn narrow_track_fits_the_thumbs_and_skips_an_empty_selection() {
    let (mut ui, _, _, _) = setup(prices(100, 100));
    ui.set_viewport(Viewport::new(3., 32., 1.).unwrap())
        .unwrap();
    ui.flush(ui.now()).unwrap();
    let scene = ui.paint().unwrap();
    let rects: Vec<_> = scene
        .commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::DrawShape {
                geometry: ShapeGeometry::Rect { rect, .. },
                ..
            } => Some(rect),
            _ => None,
        })
        .collect();
    assert!(rects.iter().all(|rect| rect.width() > 0.));
    assert!(rects[0].height() <= rects[1].height());
}

#[test]
fn external_edits_reuse_bounds_step_origin_and_gap_atomically() {
    let ui = crate::noto_runtime();
    let initial = SliderRange::stepped(-3, 97, 2, 22, NonZeroU32::new(5).unwrap())
        .unwrap()
        .with_minimum_gap(10.)
        .unwrap();
    let value = ui.signal(initial);
    let replace = |start, end| -> Result<(), RuntimeError> {
        value.set(value.get()?.with_endpoints(start, end)?)
    };
    let before = value.revision();
    for (a, b, error) in [
        (f64::NAN, 42., ParameterError::NonFinite),
        (2., f64::INFINITY, ParameterError::NonFinite),
        (22., 2., ParameterError::InvalidRange),
        (-8., 12., ParameterError::OutOfRange),
        (2., 102., ParameterError::OutOfRange),
        (2., 7., ParameterError::OutOfRange),
        (2., 2., ParameterError::OutOfRange),
        (0., 22., ParameterError::OffLattice),
        (2., 23., ParameterError::OffLattice),
        (2.5, 22., ParameterError::OffLattice),
    ] {
        assert!(matches!(replace(a, b), Err(RuntimeError::Parameter(e)) if e == error));
        assert_eq!(value.get().unwrap(), initial);
        assert_eq!(value.revision(), before);
    }
    replace(87., 97.).unwrap();
    assert_eq!(value.revision(), before + 1);
    assert_eq!(
        value.get().unwrap().with_endpoints(2., 22.).unwrap(),
        initial
    );
    assert_eq!(
        prices(20, 60).with_endpoints(10., 10.).unwrap(),
        prices(10, 10)
    );
    let large = SliderRange::stepped(i32::MIN, i32::MAX, 0, 1, NonZeroU32::MIN).unwrap();
    assert_eq!(
        large.with_endpoints(f64::EPSILON, 1.),
        Err(ParameterError::OffLattice)
    );
    let fractional = SliderRange::continuous(-1., 1., 0., 1.)
        .unwrap()
        .with_minimum_gap(0.25)
        .unwrap();
    assert_eq!(
        fractional.with_endpoints(-0.125, 0.125).unwrap().start(),
        -0.125
    );
    assert_eq!(
        fractional.with_endpoints(0., 0.24),
        Err(ParameterError::OutOfRange)
    );
}

#[test]
fn tooltip_and_semantics_follow_format_changes_during_capture() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400., 160., 1.).unwrap())
        .unwrap();
    let initial = SliderRange::continuous(0., 1., 0.125, 0.625).unwrap();
    let value = ui.signal(initial);
    let revision = value.revision();
    let percent = |r: &SliderRange| format!("{:.0} – {:.0}%", r.start() * 100., r.end() * 100.);
    let time = NumberFormat::new(
        "999 ms",
        |v: f64| {
            if v < 0.5 {
                format!("{:.0}", v * 1000.)
            } else {
                format!("{v:.2}")
            }
        },
        |_| panic!("display must not parse"),
    )
    .unit(|v| if v < 0.5 { "ms".into() } else { "s".into() });
    let label = value.map(percent).unwrap();
    let slider = |ui: &Runtime| RangeSlider::new(ui, value.clone(), "Filter").unwrap();
    let root = ui
        .mount_tree(
            Column::new([slider(&ui)
                .format(|_| "old".into())
                .format(percent)
                .key("range")])
            .key("root"),
        )
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let pointer = |ui: &mut Runtime, x, kind| {
        Driver::new(ui)
            .pointer(Point::new(x, 12.).unwrap(), kind)
            .unwrap()
    };
    let check = |ui: &Runtime, text: &str| {
        let snapshot = ui.inspect();
        let slider = snapshot
            .components
            .iter()
            .find(|c| c.key == "range")
            .unwrap();
        assert_eq!(
            slider.details.semantics.as_ref().unwrap().value,
            Some(SemanticValue::Text(text.into()))
        );
        assert_eq!(
            slider.details.properties["start"],
            InspectValue::Number(0.25)
        );
        assert_eq!(
            slider.details.properties["end"],
            InspectValue::Number(0.625)
        );
        assert!(snapshot.components.iter().any(|c| c.visible
            && c.details.properties.get("text") == Some(&InspectValue::Text(text.into()))));
        assert_eq!(value.revision(), revision);
    };
    pointer(&mut ui, 30., PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, 52., PointerKind::Move);
    check(&ui, "25 – 62%");
    assert_eq!(label.get().unwrap(), percent(&initial));
    for (control, text) in [
        (
            slider(&ui).format(move |r| {
                format!(
                    "{} to {}",
                    time.display_text(r.start()),
                    time.display_text(r.end())
                )
            }),
            "250 ms to 0.62 s",
        ),
        (slider(&ui), "0.25 – 0.625"),
        (slider(&ui).format(percent), "25 – 62%"),
    ] {
        ui.reconcile_children(&root, vec![control.key("range")])
            .unwrap();
        Driver::new(&mut ui).settle().unwrap();
        check(&ui, text);
    }
    pointer(&mut ui, 52., PointerKind::Release(PointerButton::Primary));
    assert_eq!(label.get().unwrap(), "25 – 62%");
    assert_eq!(
        value.get().unwrap(),
        initial.with_endpoints(0.25, 0.625).unwrap()
    );
    assert_eq!(value.revision(), revision + 1);
}

#[test]
fn formatting_never_reopens_a_dismissed_or_cancelled_preview() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(400., 160., 1.).unwrap())
        .unwrap();
    let value = ui.signal(prices(20, 60));
    let slider = |ui: &Runtime| RangeSlider::new(ui, value.clone(), "Filter").unwrap();
    let root = ui
        .mount_tree(Column::new([slider(&ui).key("range")]).key("root"))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let describe = |ui: &mut Runtime, unit: &'static str| {
        ui.reconcile_children(
            &root,
            vec![
                slider(ui)
                    .format(move |r| format!("{}..{} {unit}", r.start(), r.end()))
                    .key("range"),
            ],
        )
        .unwrap();
        Driver::new(ui).settle().unwrap();
    };
    let check = |ui: &Runtime, text: &str, visible: bool| {
        let snapshot = ui.inspect();
        let slider = snapshot
            .components
            .iter()
            .find(|c| c.key == "range")
            .unwrap();
        assert_eq!(
            slider.details.semantics.as_ref().unwrap().value,
            Some(SemanticValue::Text(text.into()))
        );
        assert_eq!(
            snapshot
                .components
                .iter()
                .any(|c| c.key == "drag-tip" && c.visible),
            visible
        );
    };
    let pointer = |ui: &mut Runtime, x, kind| {
        Driver::new(ui)
            .pointer(Point::new(x, 12.).unwrap(), kind)
            .unwrap()
    };
    describe(&mut ui, "s");
    check(&ui, "20..60 s", false);
    for dismiss in [true, false] {
        pointer(&mut ui, 80., PointerKind::Press(PointerButton::Primary));
        pointer(&mut ui, 124., PointerKind::Move);
        check(&ui, "45..85 s", true);
        if dismiss {
            pointer(&mut ui, 124., PointerKind::Press(PointerButton::Secondary));
            pointer(
                &mut ui,
                124.,
                PointerKind::Release(PointerButton::Secondary),
            );
            describe(&mut ui, "ms");
            check(&ui, "45..85 ms", false);
            Driver::new(&mut ui).key(KeyCode::Escape).unwrap();
            describe(&mut ui, "s");
        } else {
            value
                .set(value.get().unwrap().with_endpoints(10., 50.).unwrap())
                .unwrap();
            describe(&mut ui, "ms");
            check(&ui, "10..50 ms", false);
        }
        pointer(&mut ui, 124., PointerKind::Release(PointerButton::Primary));
    }
    assert_eq!(value.get().unwrap(), prices(10, 50));
}

#[test]
fn shared_control_height_tracks_a_button_in_every_density() -> Result<(), Box<dyn std::error::Error>>
{
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(560., 100., 1.25)?)?;
    let slider = RangeSlider::new(&ui, ui.signal(prices(20, 60)), "Prices")?;
    let root = ui.mount_tree(
        Row::new([
            slider.key("range"),
            Button::new("Apply", |_| Ok(())).key("apply"),
        ])
        .key("filters"),
    )?;
    for density in [Density::Compact, Density::Standard, Density::Comfortable] {
        let theme = ui.theme();
        theme.set_density(density)?;
        let defaults = theme.metrics(density)?;
        for height in [defaults.metric(MetricRole::ControlHeight), 52.] {
            theme.set_metrics(
                density,
                defaults.with_metric(MetricRole::ControlHeight, Length::new(height)?)?,
            )?;
            ui.flush(ui.now())?;
            for key in ["range", "apply"] {
                assert_eq!(
                    ui.bounds(&ui.find(&root, &[key])?.unwrap())?
                        .unwrap()
                        .height(),
                    height,
                    "{key} {density:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn on_change_reports_only_committed_user_intervals() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(216., 50., 1.)?)?;
    let value = ui.signal(prices(20, 60));
    let observed = value.clone();
    let writes = ui.signal(Vec::new());
    let log = writes.clone();
    let slider = RangeSlider::new(&ui, value.clone(), "Prices")?.on_change(move |_, written| {
        assert_eq!(observed.get()?, written);
        let mut history = log.get()?;
        history.push(written);
        log.set(history)
    });
    let root = ui.mount_tree(slider.key("prices"))?;
    ui.flush(Duration::ZERO)?;
    let mut driver = Driver::new(&mut ui);
    let mut drag = driver.begin_drag(at(88.))?;
    drag.move_to(at(200.))?;
    assert!(writes.get()?.is_empty());
    drag.cancel()?;
    driver.drag(at(88.), at(200.))?;
    assert_eq!(writes.get()?, [prices(60, 100)]);
    value.set(prices(0, 60))?;
    driver.settle()?;
    ui.focus(&root)?;
    ui.key_input(KeyCode::Home, KeyAction::Press)?;
    ui.key_input(KeyCode::Home, KeyAction::Release)?;
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    ui.key_input(KeyCode::ArrowRight, KeyAction::Repeat)?;
    assert_eq!(
        writes.get()?,
        [prices(60, 100), prices(1, 60), prices(2, 60)]
    );
    Ok(())
}

#[test]
fn on_change_follows_redescription_and_does_not_replay_errors()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(216., 50., 1.)?)?;
    let value = ui.signal(prices(20, 60));
    let slider = |ui: &Runtime| RangeSlider::new(ui, value.clone(), "Prices").unwrap();
    let root = ui.mount_tree(
        Column::new([slider(&ui)
            .on_change(|_, _| panic!("old handler"))
            .key("range")])
        .key("root"),
    )?;
    ui.flush(Duration::ZERO)?;
    let id = ui.find_descendant(&root, "range")?.unwrap();
    ui.focus(&id)?;
    let calls = ui.signal(0);
    let count = calls.clone();
    let binding = value.clone();
    let changed = slider(&ui).on_change(move |_, _| {
        count.set(count.get()? + 1)?;
        if count.get()? == 1 {
            return Err(RuntimeError::StaleCommand);
        }
        binding.set(prices(10, 50))
    });
    ui.reconcile_children(&root, vec![changed.key("range")])?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(
        ui.key_input(KeyCode::ArrowRight, KeyAction::Press)
            .unwrap_err(),
        RuntimeError::StaleCommand
    );
    assert_eq!(value.get()?, prices(21, 60));
    ui.flush(Duration::ZERO)?;
    assert_eq!(calls.get()?, 1);
    ui.key_input(KeyCode::ArrowRight, KeyAction::Release)?;
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    ui.key_input(KeyCode::ArrowRight, KeyAction::Release)?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(value.get()?, prices(10, 50));
    ui.reconcile_children(&root, vec![slider(&ui).key("range")])?;
    ui.flush(Duration::ZERO)?;
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    assert_eq!(value.get()?, prices(11, 50));
    assert_eq!(calls.get()?, 2);
    Ok(())
}

#[test]
fn a_read_only_interval_keeps_focus_and_refuses_edits_until_it_is_editable_again() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 48., 1.).unwrap())
        .unwrap();
    let start = prices(20, 60);
    let value = ui.signal(start);
    let editable = ui.signal(true);
    let name = ui.signal(String::from("Prices"));
    let slider = RangeSlider::new(&ui, &value, &name)
        .unwrap()
        .editable(&editable);
    let root = ui.mount_tree(slider.key("range")).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let state = |ui: &Runtime| {
        let snapshot = ui.inspect();
        let semantics = snapshot.components[0].details.semantics.clone().unwrap();
        (semantics.name, semantics.read_only, semantics.disabled)
    };
    assert_eq!(state(&ui), (Some("Prices".into()), false, false));

    // Revocation during a drag writes nothing.
    let mut driver = Driver::new(&mut ui);
    let press = PointerKind::Press(PointerButton::Primary);
    driver
        .pointer(Point::new(60., 24.).unwrap(), press)
        .unwrap();
    driver
        .pointer(Point::new(90., 24.).unwrap(), PointerKind::Move)
        .unwrap();
    editable.set(false).unwrap();
    name.set("Costs".into()).unwrap();
    driver.settle().unwrap();
    driver
        .pointer(
            Point::new(90., 24.).unwrap(),
            PointerKind::Release(PointerButton::Primary),
        )
        .unwrap();
    assert_eq!(value.get().unwrap(), start);
    assert_eq!(state(&ui), (Some("Costs".into()), true, false));

    // It stays a Tab stop, and its keys change nothing.
    ui.focus(&root).unwrap();
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::ArrowRight, KeyAction::Release)
        .unwrap();
    assert_eq!(value.get().unwrap(), start);
    editable.set(true).unwrap();
    ui.flush(Duration::from_millis(100)).unwrap();
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press).unwrap();
    assert_ne!(value.get().unwrap(), start);

    // A bound name that reads blank keeps the last one and fails the update.
    name.set("  ".into()).unwrap();
    assert!(ui.flush(Duration::from_millis(200)).is_err());
    assert_eq!(state(&ui).0.as_deref(), Some("Costs"));
}

#[test]
fn a_fixed_denial_ends_a_drag_and_a_new_name_binding_keeps_the_last_name() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 48., 1.).unwrap())
        .unwrap();
    let start = prices(20, 60);
    let value = ui.signal(start);
    let describe =
        |ui: &Runtime, name: pert_ui::TextSource| RangeSlider::new(ui, &value, name).unwrap();
    let root = ui
        .mount_tree(Column::new([describe(&ui, "Prices".into()).key("range")]).key("root"))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let at = |x| Point::new(x, 12.).unwrap();
    let mut driver = Driver::new(&mut ui);
    driver
        .pointer(at(60.), PointerKind::Press(PointerButton::Primary))
        .unwrap();
    driver.pointer(at(90.), PointerKind::Move).unwrap();

    // Denied and allowed again before any flush.
    let denied = describe(&ui, "Prices".into()).read_only().key("range");
    ui.reconcile_children(&root, vec![denied]).unwrap();
    let allowed = describe(&ui, "Prices".into()).key("range");
    ui.reconcile_children(&root, vec![allowed]).unwrap();
    ui.flush(ui.now()).unwrap();
    Driver::new(&mut ui)
        .pointer(at(90.), PointerKind::Release(PointerButton::Primary))
        .unwrap();
    assert_eq!(value.get().unwrap(), start);

    let blank = ui.signal(String::from(" "));
    let renamed = describe(&ui, (&blank).into()).key("range");
    ui.reconcile_children(&root, vec![renamed]).unwrap();
    assert!(ui.flush(ui.now()).is_err());
    let snapshot = ui.inspect();
    let slider = snapshot
        .components
        .iter()
        .find(|component| component.key == "range")
        .unwrap();
    let semantics = slider.details.semantics.as_ref().unwrap();
    assert_eq!(semantics.name.as_deref(), Some("Prices"));
}

#[test]
fn a_refused_name_does_not_postpone_the_end_of_a_denied_drag() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 48., 1.).unwrap())
        .unwrap();
    let start = prices(20, 60);
    let value = ui.signal(start);
    let name = ui.signal(String::from("Prices"));
    let editable = ui.signal(true);
    let slider = RangeSlider::new(&ui, &value, &name)
        .unwrap()
        .editable(&editable);
    ui.mount_tree(Column::new([slider.key("range")]).key("root"))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let at = |x| Point::new(x, 12.).unwrap();
    let mut driver = Driver::new(&mut ui);
    driver
        .pointer(at(60.), PointerKind::Press(PointerButton::Primary))
        .unwrap();
    driver.pointer(at(90.), PointerKind::Move).unwrap();

    name.set(String::from(" ")).unwrap();
    editable.set(false).unwrap();
    assert!(ui.flush(ui.now()).is_err());
    name.set(String::from("Prices")).unwrap();
    editable.set(true).unwrap();
    ui.flush(ui.now()).unwrap();
    Driver::new(&mut ui)
        .pointer(at(90.), PointerKind::Release(PointerButton::Primary))
        .unwrap();
    assert_eq!(value.get().unwrap(), start);
}

/// A drag does not go on with a name that cannot be read.
#[test]
fn a_slider_with_an_unreadable_name_releases_the_pointer() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 48., 1.).unwrap())
        .unwrap();
    let value = ui.signal(prices(20, 60));
    let foreign = crate::noto_runtime().signal(String::from("Prices"));
    let name = ui.signal(String::from("Prices"));
    let slider = |ui: &Runtime, name: &Signal<String>| {
        RangeSlider::new(ui, &value, name).unwrap().key("range")
    };
    let root = ui
        .mount_tree(Column::new([slider(&ui, &name)]).key("root"))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    Driver::new(&mut ui)
        .pointer(
            Point::new(60., 12.).unwrap(),
            PointerKind::Press(PointerButton::Primary),
        )
        .unwrap();
    assert!(ui.interaction_state().pointer_captured);
    let renamed = slider(&ui, &foreign);
    ui.reconcile_children(&root, vec![renamed]).unwrap();
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::ForeignRuntime));
    assert!(!ui.interaction_state().pointer_captured);
}

#[test]
fn the_track_and_a_gauges_marks_stay_visible_without_borders() {
    let drawn = |width: f32, gauge: Option<GaugeStyle>| {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(216., 216., 1.).unwrap())
            .unwrap();
        let theme = ui.theme();
        let density = theme.density().unwrap();
        let metrics = theme.metrics(density).unwrap();
        let metrics = metrics.with_metric(MetricRole::BorderWidth, Length::new(width).unwrap());
        theme.set_metrics(density, metrics.unwrap()).unwrap();
        let control = if let Some(style) = gauge {
            let config = SeriesConfig::new(Capacity::new(8).unwrap());
            let (_output, input) = series_bridge(config);
            let source = ui.series_source(input, Delivery::Polled);
            let scale = ParameterSpec::new("Level", 0., 100., 20.).unwrap();
            let mark = scale.normalize(&70.).unwrap();
            let gauge = Gauge::new(source, scale).markers([mark]).style(style);
            gauge.key("gauge")
        } else {
            let value = ui.signal(prices(20, 60));
            RangeSlider::new(&ui, value, "Prices")
                .unwrap()
                .key("prices")
        };
        ui.mount_tree(control).unwrap();
        ui.flush(Duration::ZERO).unwrap();
        ui.paint().unwrap().commands().to_vec()
    };
    // The track is twice the border's width, a mark as wide as it.
    assert_eq!(drawn(0., None), drawn(0.5, None));
    for style in [GaugeStyle::Linear, GaugeStyle::Dial] {
        assert_eq!(drawn(0., Some(style)), drawn(1., Some(style)));
    }
}
