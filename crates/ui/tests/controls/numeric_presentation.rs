//! Readout units and invalid numeric drafts as shown and as reported.
use crate::support;
use pert_ui::*;
use support::frame;
use support::key;
use support::widget;

fn ui(width: f32, height: f32) -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(width, height, 1.0).unwrap())
        .unwrap();
    ui
}

fn details(ui: &Runtime, key: &str) -> ComponentDetails {
    ui.inspect()
        .components
        .into_iter()
        .find(|c| c.key == key)
        .unwrap()
        .details
}

#[test]
fn dynamic_readout_units_can_be_empty_and_remeasure_without_a_value_change() {
    let mut ui = ui(600.0, 200.0);
    let source = ui.signal(1.0_f64);
    let format = NumberFormat::new(
        "000",
        |_| "100".into(),
        |_| Err(NumberInputError::InvalidNumber),
    )
    .unit(|value: f64| match value as i32 {
        0 => String::new(),
        1 => "%".into(),
        _ => "long unit".into(),
    });
    let root = ui
        .mount_tree(Element::new(
            "root",
            Row::new([Element::new(
                "readout",
                InlineReadout::formatted(source.read_only(), format).unit("fallback"),
            )]),
        ))
        .unwrap();
    frame(&mut ui);
    let readout = widget(&ui, &root, "readout");
    let first = ui.bounds(&readout).unwrap().unwrap().width();
    assert_eq!(
        details(&ui, "readout").properties["unit"],
        InspectValue::Text("%".into())
    );
    source.set(0.0).unwrap();
    frame(&mut ui);
    let empty = ui.bounds(&readout).unwrap().unwrap().width();
    assert_eq!(
        details(&ui, "readout").properties["unit"],
        InspectValue::Text(String::new())
    );
    assert!(empty < first);
    source.set(2.0).unwrap();
    frame(&mut ui);
    assert!(ui.bounds(&readout).unwrap().unwrap().width() > first);
    let text = ui.signal("100".to_owned());
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "readout",
            InlineReadout::new(text.read_only()).unit("literal"),
        )],
    )
    .unwrap();
    frame(&mut ui);
    assert_eq!(
        details(&ui, "readout").properties["unit"],
        InspectValue::Text("literal".into())
    );
    let no_dynamic = NumberFormat::new(
        "000",
        |_: f64| "100".into(),
        |_| Err(NumberInputError::InvalidNumber),
    );
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "readout",
            InlineReadout::formatted(source.read_only(), no_dynamic).unit("fallback"),
        )],
    )
    .unwrap();
    frame(&mut ui);
    assert_eq!(
        details(&ui, "readout").properties["unit"],
        InspectValue::Text("fallback".into())
    );
}

#[test]
fn visibly_invalid_numeric_drafts_report_invalid_slider_semantics() {
    let mut ui = ui(600.0, 200.0);
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(1, 1, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 100.0, 10.0).unwrap(),
        )
        .unwrap();
    let row = ui
        .mount_tree(Element::new("field", InlineSlider::new(parameter.clone())))
        .unwrap();
    frame(&mut ui);
    ui.focus(&row).unwrap();
    key(&mut ui, KeyCode::F2);
    frame(&mut ui);
    ui.text_input("invalid").unwrap();
    key(&mut ui, KeyCode::Enter);
    frame(&mut ui);
    assert!(
        details(&ui, "field")
            .properties
            .contains_key("validation_error")
    );
    assert!(details(&ui, "field").semantics.unwrap().invalid);
    assert_eq!(parameter.snapshot().get().unwrap().base, 10.0);
}
