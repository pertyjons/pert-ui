//! Inline numeric presentation and editing through the public facade.
use crate::support;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use support::{frame, key};
fn mount(ui: &mut Runtime, control: impl Component + 'static) -> WidgetId {
    ui.set_viewport(Viewport::new(600.0, 200.0, 1.0).unwrap())
        .unwrap();
    let root = ui
        .mount_tree(Element::new(
            "root",
            Column::new([
                Element::new("field", control),
                Element::new("next", Button::new("Next", |_| Ok(()))),
            ]),
        ))
        .unwrap();
    frame(ui);
    ui.children(&root).unwrap()[0].clone()
}
fn point(ui: &Runtime, id: &WidgetId) -> Point {
    let [x, y, w, h] = ui.bounds(id).unwrap().unwrap().values();
    Point::new(x + w - 12.0, y + h / 2.0).unwrap()
}
fn property(ui: &Runtime, key: &str) -> InspectValue {
    ui.inspect()
        .components
        .iter()
        .find(|c| c.key == "field")
        .unwrap()
        .details
        .properties[key]
        .clone()
}
fn click(ui: &mut Runtime, id: &WidgetId) {
    let p = point(ui, id);
    support::click_at(ui, p);
    frame(ui);
}
#[test]
fn inline_integer_click_text_precision_keys_wheel_and_idle() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(8_i64);
    let id = mount(
        &mut ui,
        InlineInteger::new(value.clone())
            .range(0, 100)
            .unwrap()
            .label("Vol")
            .unit("%"),
    );
    let bounds = ui.bounds(&id).unwrap();
    ui.focus(&id).unwrap();
    frame(&mut ui);
    assert!(ui.next_deadline().is_none());
    assert!(ui.text_input_state().is_none());
    click(&mut ui, &id);
    assert!(ui.text_input_state().is_some());
    ui.text_input("42").unwrap();
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 8);
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 42);
    assert!(ui.next_deadline().is_none());
    assert!(ui.text_input_state().is_none());
    key(&mut ui, KeyCode::ArrowUp);
    assert_eq!(value.get().unwrap(), 43);
    let p = point(&ui, &id);
    support::pointer_at(
        &mut ui,
        p,
        PointerKind::Scroll(Point::new(0.0, -1.0).unwrap()),
    );
    assert_eq!(value.get().unwrap(), 44);
    frame(&mut ui);
    assert_eq!(ui.bounds(&id).unwrap(), bounds);
    key(&mut ui, KeyCode::F2);
    ui.text_input("999").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 44);
    assert_eq!(property(&ui, "valid"), InspectValue::Bool(false));
    key(&mut ui, KeyCode::Escape);
    frame(&mut ui);
    assert_eq!(
        property(&ui, "display_value"),
        InspectValue::Text("44".into())
    );
    assert!(ui.next_deadline().is_none());
}
#[test]
fn integer_drag_threshold_exact_large_values_and_cancellation() {
    let mut ui = crate::support::noto_runtime();
    let original = i64::MAX - 10;
    let value = ui.signal(original);
    let id = mount(&mut ui, InlineInteger::new(value.clone()));
    let start = point(&ui, &id);
    support::pointer_at(&mut ui, start, PointerKind::Press(PointerButton::Primary));
    support::pointer_at(&mut ui, start.offset(2.0, 0.0).unwrap(), PointerKind::Move);
    assert_eq!(value.get().unwrap(), original);
    support::pointer_at(&mut ui, start.offset(8.0, 0.0).unwrap(), PointerKind::Move);
    frame(&mut ui);
    assert_eq!(
        property(&ui, "display_value"),
        InspectValue::Text((original + 2).to_string())
    );
    assert_eq!(value.get().unwrap(), original);
    key(&mut ui, KeyCode::Escape);
    frame(&mut ui);
    assert_eq!(
        property(&ui, "display_value"),
        InspectValue::Text(original.to_string())
    );
    support::pointer_at(&mut ui, start, PointerKind::Release(PointerButton::Primary));
    support::pointer_at(&mut ui, start, PointerKind::Press(PointerButton::Primary));
    support::pointer_at(
        &mut ui,
        start.offset(8.0, 0.0).unwrap(),
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(value.get().unwrap(), original + 2);
    assert!(ui.text_input_state().is_none());
}

#[test]
fn revoked_numeric_input_discards_drag_before_reenabling_integer_and_decimal() {
    for (decimal, flush_revocation, disables) in [false, true]
        .into_iter()
        .flat_map(|decimal| [(decimal, false), (decimal, true)])
        .flat_map(|(decimal, flush)| [(decimal, flush, false), (decimal, flush, true)])
    {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(600.0, 200.0, 1.0).unwrap())
            .unwrap();
        let integer = ui.signal(5_i64);
        let fraction = ui.signal(5.0_f64);
        let control = |read_only| {
            if decimal {
                let field = InlineDecimal::new(fraction.clone());
                Element::new(
                    "field",
                    if read_only {
                        if disables {
                            field.disabled()
                        } else {
                            field.read_only()
                        }
                    } else {
                        field
                    },
                )
            } else {
                let field = InlineInteger::new(integer.clone());
                Element::new(
                    "field",
                    if read_only {
                        if disables {
                            field.disabled()
                        } else {
                            field.read_only()
                        }
                    } else {
                        field
                    },
                )
            }
        };
        let root = ui
            .mount_tree(Element::new("root", Column::new([control(false)])))
            .unwrap();
        frame(&mut ui);
        let field = ui.children(&root).unwrap()[0].clone();
        let p = point(&ui, &field);
        let moved = p.offset(12.0, 0.0).unwrap();
        support::pointer_at(&mut ui, p, PointerKind::Press(PointerButton::Primary));
        support::pointer_at(&mut ui, moved, PointerKind::Move);
        ui.reconcile_children(&root, vec![control(true)]).unwrap();
        if flush_revocation {
            frame(&mut ui);
            support::pointer_at(&mut ui, moved, PointerKind::Release(PointerButton::Primary));
        }
        ui.reconcile_children(&root, vec![control(false)]).unwrap();
        frame(&mut ui);
        support::pointer_at(&mut ui, moved, PointerKind::Release(PointerButton::Primary));
        support::pointer_at(&mut ui, p.offset(24.0, 0.0).unwrap(), PointerKind::Move);
        assert_eq!(integer.get().unwrap(), 5);
        assert_eq!(fraction.get().unwrap(), 5.0);
        support::drag_between(&mut ui, p, moved);
        if decimal {
            assert!(fraction.get().unwrap() > 5.0);
        } else {
            assert!(integer.get().unwrap() > 5);
        }
    }
}
#[test]
fn decimal_custom_format_converts_units_preserves_unchanged_precision_and_width() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(0.00123456789_f64);
    let format = NumberFormat::new(
        "9999.00 ms",
        |v: f64| format!("{:.2}", v * 1000.0),
        |s| {
            s.parse::<f64>()
                .map(|v| v / 1000.0)
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    )
    .edit_text(|v| (v * 1000.0).to_string());
    let id = mount(
        &mut ui,
        InlineDecimal::new(value.clone())
            .range(0.0, 9.0)
            .unwrap()
            .label("Delay")
            .unit("ms")
            .format(format),
    );
    let bounds = ui.bounds(&id).unwrap();
    click(&mut ui, &id);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(value.get().unwrap(), 0.00123456789);
    click(&mut ui, &id);
    ui.text_input("250").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 0.25);
    assert_eq!(
        property(&ui, "display_value"),
        InspectValue::Text("250.00".into())
    );
    assert_eq!(ui.bounds(&id).unwrap(), bounds);
}
#[test]
fn external_signal_update_wins_over_drag_and_text_before_next_frame() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(5_i64);
    let id = mount(&mut ui, InlineInteger::new(value.clone()));
    click(&mut ui, &id);
    ui.text_input("7").unwrap();
    value.set(20).unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 20);
    key(&mut ui, KeyCode::Escape);
    let p = point(&ui, &id);
    support::pointer_at(&mut ui, p, PointerKind::Press(PointerButton::Primary));
    support::pointer_at(&mut ui, p.offset(8.0, 0.0).unwrap(), PointerKind::Move);
    value.set(30).unwrap();
    support::pointer_at(&mut ui, p, PointerKind::Release(PointerButton::Primary));
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 30);
    assert!(ui.text_input_state().is_none());
}
#[test]
fn slider_typed_values_use_parameter_session_and_cancel_on_focus_loss() {
    let mut ui = crate::support::noto_runtime();
    let (parameter, host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 100.0, 12.34567).unwrap(),
        )
        .unwrap();
    let id = mount(
        &mut ui,
        InlineSlider::new(parameter.clone())
            .label("Amount")
            .unit("%"),
    );
    click(&mut ui, &id);
    assert!(ui.text_input_state().is_some());
    key(&mut ui, KeyCode::Enter);
    assert_eq!(parameter.snapshot().get().unwrap().base, 12.34567);
    click(&mut ui, &id);
    ui.text_input("42.5").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(parameter.snapshot().get().unwrap().base, 42.5);
    assert!(ui.next_deadline().is_none());
    click(&mut ui, &id);
    ui.text_input("66").unwrap();
    ui.clear_focus();
    frame(&mut ui);
    assert_eq!(parameter.snapshot().get().unwrap().base, 42.5);
    click(&mut ui, &id);
    ui.text_input("77").unwrap();
    host.write_base(20.0).unwrap();
    frame(&mut ui);
    assert!(ui.text_input_state().is_none());
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(parameter.snapshot().get().unwrap().base, 20.0);
    assert!(ui.text_input_state().is_none());
}
#[test]
fn slider_custom_parser_rejects_nonfinite_and_out_of_range() {
    let mut ui = crate::support::noto_runtime();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 1.0, 0.5).unwrap(),
        )
        .unwrap();
    let format = NumberFormat::new(
        "999 %",
        |v: f32| format!("{:.0}", v * 100.0),
        |s| {
            s.parse::<f32>()
                .map(|v| v / 100.0)
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    );
    let id = mount(
        &mut ui,
        InlineSlider::new(parameter.clone())
            .unit("%")
            .format(format),
    );
    for text in ["NaN", "200", "bad"] {
        click(&mut ui, &id);
        ui.text_input(text).unwrap();
        key(&mut ui, KeyCode::Enter);
        frame(&mut ui);
        assert_eq!(parameter.snapshot().get().unwrap().base, 0.5);
        assert_eq!(property(&ui, "text_editing"), InspectValue::Bool(true));
        key(&mut ui, KeyCode::Escape);
        frame(&mut ui);
    }
    click(&mut ui, &id);
    ui.text_input("25").unwrap();
    key(&mut ui, KeyCode::Enter);
    assert_eq!(parameter.snapshot().get().unwrap().base, 0.25);
}
#[test]
fn slider_value_scrub_commits_once_and_external_changes_do_not_replay() {
    let mut ui = crate::support::noto_runtime();
    let (parameter, host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 100.0, 50.0).unwrap(),
        )
        .unwrap();
    let id = mount(&mut ui, InlineSlider::new(parameter.clone()));
    let p = point(&ui, &id);
    support::pointer_at(&mut ui, p, PointerKind::Press(PointerButton::Primary));
    support::pointer_at(&mut ui, p.offset(16.0, 0.0).unwrap(), PointerKind::Move);
    assert_eq!(parameter.snapshot().get().unwrap().base, 50.0);
    assert!((parameter.snapshot().get().unwrap().preview.unwrap() - 60.0).abs() < 0.0001);
    support::pointer_at(
        &mut ui,
        p.offset(16.0, 0.0).unwrap(),
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(parameter.snapshot().get().unwrap().revision.get(), 1);
    support::pointer_at(&mut ui, p, PointerKind::Press(PointerButton::Primary));
    support::pointer_at(&mut ui, p.offset(16.0, 0.0).unwrap(), PointerKind::Move);
    host.write_base(15.0).unwrap();
    frame(&mut ui);
    support::pointer_at(&mut ui, p, PointerKind::Release(PointerButton::Primary));
    assert_eq!(parameter.snapshot().get().unwrap().base, 15.0);
}
#[test]
fn hidden_inline_editors_cancel_and_stop_caret_work() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(5_i64);
    let id = mount(&mut ui, InlineInteger::new(value.clone()));
    click(&mut ui, &id);
    ui.text_input("8").unwrap();
    frame(&mut ui);
    assert!(ui.next_deadline().is_some());
    ui.set_visible(&id, false).unwrap();
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 5);
    assert!(ui.next_deadline().is_none());
    ui.set_visible(&id, true).unwrap();
    frame(&mut ui);
    assert_eq!(property(&ui, "text_editing"), InspectValue::Bool(false));
    assert_eq!(
        property(&ui, "display_value"),
        InspectValue::Text("5".into())
    );
}

#[test]
fn read_only_inline_value_allows_selection_copy_and_preserves_explicit_style() {
    use std::{cell::RefCell, rc::Rc};
    struct ClipboardText(Rc<RefCell<String>>);
    impl Clipboard for ClipboardText {
        fn read_text(&mut self) -> Result<String, ClipboardError> {
            Ok(self.0.borrow().clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
            *self.0.borrow_mut() = text.into();
            Ok(())
        }
    }
    let copied = Rc::new(RefCell::new(String::new()));
    let mut ui = crate::support::noto_runtime();
    ui.set_clipboard(ClipboardText(copied.clone())).unwrap();
    let value = ui.signal(123_i64);
    let id = mount(
        &mut ui,
        InlineInteger::new(value.clone())
            .style(TextStyle::Body)
            .label("Read-only")
            .unit("units")
            .read_only(),
    );
    assert_eq!(
        property(&ui, "typography"),
        InspectValue::Text("Body".into())
    );
    click(&mut ui, &id);
    assert_eq!(property(&ui, "text_editing"), InspectValue::Bool(true));
    let draft_style = ui
        .inspect()
        .components
        .iter()
        .find(|component| component.key == "editor")
        .unwrap()
        .details
        .properties["typography"]
        .clone();
    assert_eq!(draft_style, InspectValue::Text("Body".into()));
    assert!(ui.text_input_state().is_none());
    let command = KeyCode::primary();
    ui.key_input(command, KeyAction::Press).unwrap();
    key(&mut ui, KeyCode::KeyC);
    ui.key_input(command, KeyAction::Release).unwrap();
    assert_eq!(&*copied.borrow(), "123");
    ui.text_input("999").unwrap();
    key(&mut ui, KeyCode::ArrowUp);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(value.get().unwrap(), 123);
    key(&mut ui, KeyCode::Escape);
    key(&mut ui, KeyCode::F2);
    frame(&mut ui);
    assert_eq!(property(&ui, "text_editing"), InspectValue::Bool(true));
    assert!(ui.next_deadline().is_none());
}
#[test]
fn inline_slider_retains_layout_and_remeasures_changed_default_format_bounds() {
    let mut ui = crate::support::noto_runtime();
    ui.set_profiling(true).unwrap();
    let (parameter, host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 9.0, 5.0).unwrap(),
        )
        .unwrap();
    let id = mount(&mut ui, InlineSlider::new(parameter));
    ui.clear_profile().unwrap();
    for value in [1.0, 9.0, 0.0] {
        host.write_base(value).unwrap();
        frame(&mut ui);
    }
    assert!(ui.profile().stats.iter().all(|s| !matches!(
        s.operation,
        ProfileOperation::Measure | ProfileOperation::Arrange
    )));
    host.replace_spec(ParameterSpec::new("Amount", 0.0, 10000.0, 0.0).unwrap())
        .unwrap();
    frame(&mut ui);
    assert!(
        ui.profile()
            .stats
            .iter()
            .any(|s| s.operation == ProfileOperation::Measure)
    );
    ui.focus(&id).unwrap();
    frame(&mut ui);
    assert!(ui.next_deadline().is_none());
}
#[test]
fn inline_ime_draft_undo_and_caret_stay_inside_the_value_area() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(12_i64);
    let id = mount(
        &mut ui,
        InlineInteger::new(value.clone())
            .range(0, 999)
            .unwrap()
            .label("Count")
            .unit("items"),
    );
    click(&mut ui, &id);
    ui.text_preedit(&TextPreedit::new("34", Some(0..2)).unwrap())
        .unwrap();
    key(&mut ui, KeyCode::Enter);
    assert_eq!(value.get().unwrap(), 12);
    ui.text_input("34").unwrap();
    frame(&mut ui);
    let (_, state) = ui.text_input_state().unwrap();
    let [_, _, w, h] = ui.bounds(&id).unwrap().unwrap().values();
    let [cx, cy, cw, ch] = state.caret.values();
    assert!(cx > 0.0 && cx + cw <= w && cy + ch <= h);
    let command = KeyCode::primary();
    ui.key_input(command, KeyAction::Press).unwrap();
    key(&mut ui, KeyCode::KeyZ);
    ui.key_input(command, KeyAction::Release).unwrap();
    key(&mut ui, KeyCode::Enter);
    assert_eq!(value.get().unwrap(), 12);
}
#[test]
fn invalid_custom_display_is_rejected_before_saving() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(1_i64);
    let format = NumberFormat::new(
        "999",
        |v: i64| {
            if v == 2 {
                "invalid\ntext".into()
            } else {
                v.to_string()
            }
        },
        |s| {
            s.parse::<i64>()
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    );
    let id = mount(&mut ui, InlineInteger::new(value.clone()).format(format));
    click(&mut ui, &id);
    ui.text_input("2").unwrap();
    assert!(ui.key_input(KeyCode::Enter, KeyAction::Press).is_err());
    assert_eq!(value.get().unwrap(), 1);
}

#[test]
fn slider_text_steps_are_drafts_and_bad_format_cannot_commit() {
    let mut ui = crate::support::noto_runtime();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "value").unwrap(),
            ParameterSpec::new("Value", 0.0, 100.0, 10.0).unwrap(),
        )
        .unwrap();
    let format = NumberFormat::new(
        "999",
        |v: f32| {
            if v == 12.0 {
                "invalid\ntext".into()
            } else {
                v.to_string()
            }
        },
        |s| {
            s.parse::<f32>()
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    )
    .edit_text(|v| v.to_string());
    let id = mount(&mut ui, InlineSlider::new(parameter.clone()).format(format));
    click(&mut ui, &id);
    key(&mut ui, KeyCode::ArrowUp);
    assert_eq!(parameter.snapshot().get().unwrap().base, 10.0);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(parameter.snapshot().get().unwrap().base, 11.0);
    click(&mut ui, &id);
    ui.text_input("12").unwrap();
    assert!(ui.key_input(KeyCode::Enter, KeyAction::Press).is_err());
    assert_eq!(parameter.snapshot().get().unwrap().base, 11.0);
}

#[test]
fn dynamic_unit_overrides_literal_suffix_and_uses_explicit_editing_units() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(0.25_f64);
    let format = NumberFormat::new(
        "9999 ms",
        |v: f64| {
            if v < 1.0 {
                format!("{:.0}", v * 1000.0)
            } else {
                format!("{v:.2}")
            }
        },
        |s| {
            s.parse::<f64>()
                .map_err(|_| NumberInputError::InvalidNumber)
        },
    )
    .unit(|v| if v < 1.0 { "ms".into() } else { "s".into() })
    .edit_text(|v| v.to_string())
    .edit_unit("s");
    let id = mount(
        &mut ui,
        InlineDecimal::new(value.clone())
            .unit("ignored")
            .format(format),
    );
    assert_eq!(property(&ui, "unit"), InspectValue::Text("ms".into()));
    click(&mut ui, &id);
    assert_eq!(property(&ui, "unit"), InspectValue::Text("s".into()));
    ui.text_input("2.5").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(value.get().unwrap(), 2.5);
    assert_eq!(property(&ui, "unit"), InspectValue::Text("s".into()));
    assert_eq!(
        property(&ui, "display_value"),
        InspectValue::Text("2.50".into())
    );
}

#[test]
fn inline_height_and_secondary_caption_follow_theme_caption_metrics() {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(8_i64);
    let id = mount(&mut ui, InlineInteger::new(value).label("Vol").unit("%"));
    assert_eq!(
        property(&ui, "typography"),
        InspectValue::Text("Monospace".into())
    );
    let before = ui.bounds(&id).unwrap().unwrap().values();
    let pixels_before = ui
        .paint()
        .unwrap()
        .masks()
        .iter()
        .map(|m| m.height())
        .max()
        .unwrap();
    let metrics = ui
        .theme()
        .metrics(Density::Standard)
        .unwrap()
        .with_metric(MetricRole::CaptionSize, Length::new(24.0).unwrap())
        .unwrap();
    ui.theme().set_metrics(Density::Standard, metrics).unwrap();
    frame(&mut ui);
    assert!(ui.bounds(&id).unwrap().unwrap().height() > before[3]);
    assert!(
        ui.paint()
            .unwrap()
            .masks()
            .iter()
            .map(|m| m.height())
            .max()
            .unwrap()
            > pixels_before
    );
    click(&mut ui, &id);
    let (_, state) = ui.text_input_state().unwrap();
    assert!(state.caret.height() > 12.0);
}

#[test]
fn inline_slider_pointer_endpoints_match_the_painted_track() {
    let mut ui = crate::support::noto_runtime();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "value").unwrap(),
            ParameterSpec::new("Value", 0.0, 100.0, 50.0).unwrap(),
        )
        .unwrap();
    mount(&mut ui, InlineSlider::new(parameter.clone()).label("Value"));
    let scene = ui.paint().unwrap();
    let outline = ui
        .theme()
        .palette(ThemeMode::Dark)
        .unwrap()
        .color(ColorRole::Outline);
    let [x, y, w, h] = scene
        .commands()
        .iter()
        .filter(|cmd| support::paints_with(cmd, outline))
        .filter_map(support::extent)
        .find(|rect| rect.height() == 2.0 && rect.width() > 2.0)
        .unwrap()
        .values();
    // The track is one rounded shape, so its rectangle includes the caps.
    for (x, value) in [(x, 0.0), (x + w, 100.0)] {
        let p = Point::new(x, y + h / 2.0).unwrap();
        support::click_at(&mut ui, p);
        assert_eq!(parameter.snapshot().get().unwrap().base, value);
    }
}

/// While a value is typed, the three inline numeric rows route keys to the draft
/// before application key commands, and text commands act on the draft.
#[test]
fn inline_rows_in_text_mode_route_plain_keys_and_text_commands_to_the_draft() {
    #[derive(Clone, Default)]
    struct Memory(std::rc::Rc<std::cell::RefCell<String>>);
    impl Clipboard for Memory {
        fn read_text(&mut self) -> Result<String, ClipboardError> {
            Ok(self.0.borrow().clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
            *self.0.borrow_mut() = text.to_owned();
            Ok(())
        }
    }
    fn type_five(ui: &mut Runtime) -> KeyDispatch {
        let mut input = CommandKeyInput::new(
            KeyCode::Digit5,
            KeyAction::Press,
            CommandKey::Character('5'),
        );
        input.has_text = true;
        let dispatch = ui.command_key_input(input).unwrap();
        ui.command_key_input(CommandKeyInput::new(
            KeyCode::Digit5,
            KeyAction::Release,
            CommandKey::Character('5'),
        ))
        .unwrap();
        dispatch
    }
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(600.0, 200.0, 1.0).unwrap())
        .unwrap();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 100.0, 10.0).unwrap(),
        )
        .unwrap();
    let integer = ui.signal(1_i64);
    let decimal = ui.signal(1.0_f64);
    let hits = std::rc::Rc::new(std::cell::Cell::new(0_u32));
    let counter = hits.clone();
    ui.register_command(
        "Five",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Character('5'),
            Modifiers::default(),
        )],
        move |_, _| {
            counter.set(counter.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    let clipboard = Memory::default();
    ui.set_clipboard(clipboard.clone()).unwrap();
    let controls = [
        (
            "slider",
            Element::new("field", InlineSlider::new(parameter)),
        ),
        (
            "integer",
            Element::new("field", InlineInteger::new(integer)),
        ),
        (
            "decimal",
            Element::new("field", InlineDecimal::new(decimal)),
        ),
    ];
    for (name, element) in controls {
        let root = ui
            .mount_tree(Element::new(name, Column::new([element])))
            .unwrap();
        frame(&mut ui);
        let id = ui.children(&root).unwrap()[0].clone();
        ui.focus(&id).unwrap();
        frame(&mut ui);
        // At rest the row is no text editor: the key command runs.
        let before = hits.get();
        type_five(&mut ui);
        assert_eq!(hits.get(), before + 1, "{name} at rest");
        assert_eq!(
            ui.text_command(&id, TextCommand::Copy).unwrap(),
            TextCommandOutcome::NotAnEditor,
            "{name} at rest"
        );
        key(&mut ui, KeyCode::F2);
        frame(&mut ui);
        let dispatch = type_five(&mut ui);
        assert!(dispatch.deliver_text, "{name} claims the typed text");
        assert_eq!(hits.get(), before + 1, "{name} in text mode");
        // The selected value copies like the chord would.
        clipboard.0.borrow_mut().clear();
        assert_eq!(
            ui.text_command(&id, TextCommand::Copy).unwrap(),
            TextCommandOutcome::Handled,
            "{name} copies"
        );
        assert!(!clipboard.0.borrow().is_empty(), "{name} copies");
        key(&mut ui, KeyCode::Escape);
        ui.unmount(&root).unwrap();
        frame(&mut ui);
    }
}

#[test]
fn restyling_an_open_slider_preserves_its_draft_selection_and_session() {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 120.0, 1.0).unwrap())
        .unwrap();
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 100.0, 12.0).unwrap(),
        )
        .unwrap();
    let field = |style| Element::new("field", InlineSlider::new(parameter.clone()).style(style));
    let root = ui
        .mount_tree(Element::new("row", Row::new([field(TextStyle::Micro)])))
        .unwrap();
    frame(&mut ui);
    let id = ui.children(&root).unwrap()[0].clone();
    click(&mut ui, &id);
    ui.text_input("432").unwrap();
    key(&mut ui, KeyCode::ArrowLeft);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press).unwrap();
    key(&mut ui, KeyCode::ArrowLeft);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)
        .unwrap();
    frame(&mut ui);
    let focused = ui.focused();
    let (_, before) = ui.text_input_state().unwrap();
    let original = parameter.snapshot().get().unwrap();
    ui.reconcile_children(&root, vec![field(TextStyle::Heading)])
        .unwrap();
    frame(&mut ui);
    let (_, after) = ui.text_input_state().unwrap();
    assert_eq!(ui.focused(), focused);
    assert_eq!(after.session, before.session);
    assert!(after.caret.height() > before.caret.height());
    assert_eq!(
        parameter.snapshot().get().unwrap().edit_source,
        original.edit_source
    );
    ui.text_input(".").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(parameter.snapshot().get().unwrap().base, 4.2);
}

#[test]
fn typing_a_numeric_starter_opens_inline_text_mode_and_preserves_escape_undo_and_commands() {
    use std::cell::Cell;
    use std::rc::Rc;

    // 1. InlineInteger: focus holding 20, type 80 (both as separate keystrokes
    //    and as a single multi-char text_input), Enter commits once; Escape
    //    restores 20; read-only/disabled/non-starter/decimal-starter ignored.
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
        .unwrap();
    let saves = Rc::new(Cell::new(0usize));
    let saves_cb = saves.clone();
    let int_val = ui.signal(20_i64);
    let ro_val = ui.signal(7_i64);
    let dec_val = ui.signal(1.5_f64);
    let locale_val = ui.signal(3.0_f64);
    let (param, _host) = ui
        .parameter(
            ParameterId::new(1, 2, "gain").unwrap(),
            ParameterSpec::new("Gain", -60.0, 12.0, 0.0).unwrap(),
        )
        .unwrap();
    let locale = NumberLocale::new(',', Some(' ')).unwrap();
    let root = ui
        .mount_tree(Element::new(
            "col",
            Column::new([
                Element::new(
                    "int",
                    InlineInteger::new(int_val.clone()).on_save(move |_, _| {
                        saves_cb.set(saves_cb.get() + 1);
                        Ok(())
                    }),
                ),
                Element::new("ro", InlineInteger::new(ro_val.clone()).read_only()),
                Element::new("dec", InlineDecimal::new(dec_val.clone())),
                Element::new(
                    "loc",
                    InlineDecimal::new(locale_val.clone()).format(NumberFormat::localized_decimal(
                        locale,
                        Some(1),
                        "99,9",
                    )),
                ),
                Element::new("slider", InlineSlider::new(param.clone())),
            ]),
        ))
        .unwrap();
    frame(&mut ui);

    let int_id = ui.find(&root, &["int"]).unwrap().unwrap();
    let ro_id = ui.find(&root, &["ro"]).unwrap().unwrap();
    let dec_id = ui.find(&root, &["dec"]).unwrap().unwrap();
    let loc_id = ui.find(&root, &["loc"]).unwrap().unwrap();
    let slider_id = ui.find(&root, &["slider"]).unwrap().unwrap();

    // Multi-char text_input("80") + Enter -> 80 after one save.
    ui.focus(&int_id).unwrap();
    frame(&mut ui);
    // Letters and decimal separators do not start editing on InlineInteger.
    ui.text_input("a").unwrap();
    ui.text_input(".").unwrap();
    assert_eq!(ui.focused(), Some(int_id.clone()));
    ui.text_input("80").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(int_val.get().unwrap(), 80);
    assert_eq!(saves.get(), 1);

    // Separate native-style keystrokes: '2', '0' then Escape restores 80.
    ui.focus(&int_id).unwrap();
    frame(&mut ui);
    let send_digit = |ui: &mut Runtime, code: KeyCode, ch: char| {
        let dispatch = ui
            .command_key_input(CommandKeyInput {
                physical: code,
                action: KeyAction::Press,
                base: Some(CommandKey::Character(ch)),
                logical: Some(CommandKey::Character(ch)),
                has_text: true,
                composing: false,
            })
            .unwrap();
        assert!(dispatch.deliver_text, "unbound digit '{ch}' delivers text");
        let mut buf = [0u8; 4];
        ui.text_input(ch.encode_utf8(&mut buf)).unwrap();
        ui.command_key_input(CommandKeyInput {
            physical: code,
            action: KeyAction::Release,
            base: Some(CommandKey::Character(ch)),
            logical: Some(CommandKey::Character(ch)),
            has_text: false,
            composing: false,
        })
        .unwrap();
    };
    send_digit(&mut ui, KeyCode::Digit2, '2');
    send_digit(&mut ui, KeyCode::Digit0, '0');
    key(&mut ui, KeyCode::Escape);
    frame(&mut ui);
    assert_eq!(int_val.get().unwrap(), 80);
    assert_eq!(saves.get(), 1);

    // Undo after starting by typing restores the previous value (80 -> type 9 -> undo -> 80).
    ui.focus(&int_id).unwrap();
    frame(&mut ui);
    ui.text_input("9").unwrap();
    frame(&mut ui);
    let primary = KeyCode::primary();
    ui.key_input(primary, KeyAction::Press).unwrap();
    key(&mut ui, KeyCode::KeyZ);
    ui.key_input(primary, KeyAction::Release).unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(int_val.get().unwrap(), 80);

    // Read-only inline integer ignores typed digits.
    ui.focus(&ro_id).unwrap();
    frame(&mut ui);
    ui.text_input("99").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(ro_val.get().unwrap(), 7);

    // InlineDecimal starts on '.', ',' and '-' (including localized comma + Unicode minus).
    ui.focus(&dec_id).unwrap();
    frame(&mut ui);
    ui.text_input(".25").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(dec_val.get().unwrap(), 0.25);

    ui.focus(&loc_id).unwrap();
    frame(&mut ui);
    ui.text_input("\u{2212}4,5").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(locale_val.get().unwrap(), -4.5);

    // InlineSlider starts editing on typed sign/digits and commits on Enter;
    // Escape cancels without changing base; control chars never open a session.
    ui.focus(&slider_id).unwrap();
    frame(&mut ui);
    ui.text_input("1\n2").unwrap();
    frame(&mut ui);
    assert_eq!(ui.focused(), Some(slider_id.clone()));
    assert!(param.snapshot().get().unwrap().edit_source.is_none());

    ui.text_input("-6.5").unwrap();
    key(&mut ui, KeyCode::Escape);
    frame(&mut ui);
    assert_eq!(param.snapshot().get().unwrap().base, 0.0);

    ui.focus(&slider_id).unwrap();
    frame(&mut ui);
    ui.text_input("-6.5").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(param.snapshot().get().unwrap().base, -6.5);
}

#[test]
fn typing_starter_respects_commands_localized_integer_slider_busy_and_parameter_rows() {
    use std::cell::Cell;
    use std::rc::Rc;

    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(420.0, 260.0, 1.0).unwrap())
        .unwrap();

    // Register a competing application shortcut on plain '5'.
    let cmd_runs = Rc::new(Cell::new(0usize));
    let cmd_cb = cmd_runs.clone();
    ui.register_command(
        "Jump 5",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Character('5'),
            Modifiers::default(),
        )],
        move |_, _| {
            cmd_cb.set(cmd_cb.get() + 1);
            Ok(())
        },
    )
    .unwrap();

    let int_val = ui.signal(10_i64);
    let loc_int = ui.signal(12_i64);
    let semi_dec = ui.signal(1.0_f64);
    let (slider_param, _slider_host) = ui
        .parameter(
            ParameterId::new(2, 1, "level").unwrap(),
            ParameterSpec::new("Level", -10.0, 10.0, 2.0).unwrap(),
        )
        .unwrap();
    let (int_param, _int_host) = ui
        .parameter(
            ParameterId::new(2, 2, "voices").unwrap(),
            ParameterSpec::stepped("Voices", 1_i64, 64_i64, 8_i64).unwrap(),
        )
        .unwrap();
    let (dec_param, _dec_host) = ui
        .parameter(
            ParameterId::new(2, 3, "cutoff").unwrap(),
            ParameterSpec::new("Cutoff", 20.0_f32, 20000.0_f32, 1000.0_f32).unwrap(),
        )
        .unwrap();
    let (ro_param, _ro_host) = ui
        .parameter(
            ParameterId::new(2, 4, "locked").unwrap(),
            ParameterSpec::stepped("Locked", 0_i64, 10_i64, 4_i64).unwrap(),
        )
        .unwrap();
    let semi_locale = NumberLocale::new(';', None).unwrap();
    let int_locale = NumberLocale::new(',', Some(' ')).unwrap();

    let root = ui
        .mount_tree(Element::new(
            "col",
            Column::new([
                Element::new("int", InlineInteger::new(int_val.clone())),
                Element::new(
                    "loc-int",
                    InlineInteger::new(loc_int.clone())
                        .format(NumberFormat::localized_integer(int_locale, "9 999")),
                ),
                Element::new(
                    "semi-dec",
                    InlineDecimal::new(semi_dec.clone()).format(NumberFormat::localized_decimal(
                        semi_locale,
                        Some(2),
                        "99;99",
                    )),
                ),
                Element::new("slider", InlineSlider::new(slider_param.clone())),
                Element::new("p-int", InlineInteger::for_parameter(int_param.clone())),
                Element::new("p-dec", InlineDecimal::for_parameter(dec_param.clone())),
                Element::new(
                    "p-ro",
                    InlineInteger::for_parameter(ro_param.clone()).read_only(),
                ),
            ]),
        ))
        .unwrap();
    frame(&mut ui);

    let int_id = ui.find(&root, &["int"]).unwrap().unwrap();
    let loc_int_id = ui.find(&root, &["loc-int"]).unwrap().unwrap();
    let semi_dec_id = ui.find(&root, &["semi-dec"]).unwrap().unwrap();
    let slider_id = ui.find(&root, &["slider"]).unwrap().unwrap();
    let p_int_id = ui.find(&root, &["p-int"]).unwrap().unwrap();
    let p_dec_id = ui.find(&root, &["p-dec"]).unwrap().unwrap();
    let p_ro_id = ui.find(&root, &["p-ro"]).unwrap().unwrap();

    // 1. At rest, the bound command '5' wins over type-to-edit.
    let press_five = |ui: &mut Runtime| {
        let dispatch = ui
            .command_key_input(CommandKeyInput {
                physical: KeyCode::Digit5,
                action: KeyAction::Press,
                base: Some(CommandKey::Character('5')),
                logical: Some(CommandKey::Character('5')),
                has_text: true,
                composing: false,
            })
            .unwrap();
        ui.command_key_input(CommandKeyInput {
            physical: KeyCode::Digit5,
            action: KeyAction::Release,
            base: Some(CommandKey::Character('5')),
            logical: Some(CommandKey::Character('5')),
            has_text: false,
            composing: false,
        })
        .unwrap();
        dispatch
    };
    ui.focus(&int_id).unwrap();
    frame(&mut ui);
    let at_rest = press_five(&mut ui);
    assert!(!at_rest.deliver_text, "command shortcut wins at rest");
    assert_eq!(cmd_runs.get(), 1);
    assert_eq!(int_val.get().unwrap(), 10);

    // Once text mode opens on an unbound digit ('3'), '5' goes to the draft instead.
    ui.text_input("3").unwrap();
    let in_edit = press_five(&mut ui);
    assert!(in_edit.deliver_text, "in text mode, '5' inserts into draft");
    ui.text_input("5").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(cmd_runs.get(), 1);
    assert_eq!(int_val.get().unwrap(), 35);

    // 2. Localized integer accepts Unicode minus and non-standard decimal
    //    separator ';' opens text mode on InlineDecimal.
    ui.focus(&loc_int_id).unwrap();
    frame(&mut ui);
    ui.text_input("\u{2212}25").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(loc_int.get().unwrap(), -25);

    ui.focus(&semi_dec_id).unwrap();
    frame(&mut ui);
    ui.text_input(";75").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(semi_dec.get().unwrap(), 0.75);

    // 3. InlineSlider undo restores resting value, and typing while holding a
    //    pointer press on the value slot is ignored (self.busy() guard).
    ui.focus(&slider_id).unwrap();
    frame(&mut ui);
    ui.text_input("7").unwrap();
    let primary = KeyCode::primary();
    ui.key_input(primary, KeyAction::Press).unwrap();
    key(&mut ui, KeyCode::KeyZ);
    ui.key_input(primary, KeyAction::Release).unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(slider_param.snapshot().get().unwrap().base, 2.0);

    let slider_rect = ui.bounds(&slider_id).unwrap().unwrap();
    let value_pt = Point::new(
        slider_rect.x() + slider_rect.width() - 8.0,
        slider_rect.y() + slider_rect.height() / 2.0,
    )
    .unwrap();
    ui.pointer_input(PointerEvent::new(
        value_pt,
        PointerKind::Press(PointerButton::Primary),
    ))
    .unwrap();
    ui.text_input("9").unwrap();
    frame(&mut ui);
    assert_eq!(
        ui.inspect()
            .components
            .iter()
            .find(|c| c.key == "slider")
            .and_then(|c| c.details.properties.get("text_editing")),
        Some(&InspectValue::Bool(false)),
        "typing while holding value slot press must not open text mode"
    );
    ui.pointer_input(PointerEvent::new(
        value_pt,
        PointerKind::Release(PointerButton::Primary),
    ))
    .unwrap();
    // Press+release without dragging opens text mode normally; cancel it.
    key(&mut ui, KeyCode::Escape);
    frame(&mut ui);

    // 4. Parameter-backed InlineInteger / InlineDecimal support type-to-edit,
    //    and read-only parameter rows ignore typed starters.
    ui.focus(&p_int_id).unwrap();
    frame(&mut ui);
    ui.text_input("16").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(int_param.snapshot().get().unwrap().base, 16);

    ui.focus(&p_dec_id).unwrap();
    frame(&mut ui);
    ui.text_input("440.5").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(dec_param.snapshot().get().unwrap().base, 440.5);

    ui.focus(&p_ro_id).unwrap();
    frame(&mut ui);
    ui.text_input("9").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert_eq!(ro_param.snapshot().get().unwrap().base, 4);
}

/// How wide the text of a decimal field from 0 to 1 is painted, when all of it
/// lies inside its clip.
fn whole_text(value: f64, step: f64, stretched: bool) -> Option<f32> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(216.0, 60.0, 1.0).unwrap())
        .unwrap();
    let field = InlineDecimal::new(ui.signal(value))
        .range(0.0, 1.0)
        .unwrap()
        .step(step)
        .unwrap();
    let row = if stretched {
        Column::new([Element::new("field", field)])
            .align(Align::Stretch)
            .key("root")
    } else {
        Row::new([Element::new("field", field)]).key("root")
    };
    ui.mount_tree(row).unwrap();
    frame(&mut ui);
    let scene = ui.paint().unwrap();
    let mut texts = scene.commands().iter().filter_map(|command| match command {
        DrawCommand::DrawMask { rect, clip, .. } => Some((*rect, *clip)),
        _ => None,
    });
    let (rect, clip) = texts.next()?;
    assert!(texts.next().is_none(), "one text");
    let whole = clip.is_none_or(|clip| {
        clip.x() <= rect.x() + 1.0 && rect.x() + rect.width() <= clip.x() + clip.width() + 1.0
    });
    whole.then_some(rect.width())
}
#[test]
fn a_decimal_between_whole_bounds_shows_every_digit() {
    // A digit of the monospaced style is at least seven pixels wide.
    for (value, stretched, digits) in [(0.51, false, 4.0), (0.51, true, 4.0), (0.5151, true, 6.0)] {
        let width = whole_text(value, 0.01, stretched);
        assert!(
            width.is_some_and(|width| width >= digits * 7.0),
            "{value}, stretched: {stretched}: {width:?}"
        );
    }
}
