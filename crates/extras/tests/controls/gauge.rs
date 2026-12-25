use pert_ui::*;
use pert_ui_extras::Gauge;
use std::time::Duration;

#[test]
fn latest_is_independent_of_peak_and_quiet_deadlines_are_per_source() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 100., 1.).unwrap())
        .unwrap();
    let config = SeriesConfig::new(Capacity::new(8).unwrap());
    let (mut output, input) = series_bridge(config);
    let (mut other, second) = series_bridge(config);
    let source = ui.series_source(input, Delivery::Polled);
    let secondary = ui.series_source(second, Delivery::Polled);
    let scale = ParameterSpec::new("Temperature", 0., 100., 20.).unwrap();
    let limit = scale.normalize(&70.).unwrap();
    let gauge = Gauge::new(source.clone(), scale.clone())
        .secondary(secondary)
        .quiet_after(Duration::from_millis(30))
        .bands([(limit, ColorRole::Primary), (limit, ColorRole::Error)])
        .markers([limit, limit]);
    ui.mount_tree(
        Column::new([
            gauge.key("gauge"),
            LevelMeter::new(source, scale).key("meter"),
        ])
        .key("pair"),
    )
    .unwrap();
    let property = |ui: &Runtime, key: &str, name: &str| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == key)
            .unwrap()
            .details
            .properties[name]
            .clone()
    };
    let frame = |ui: &mut Runtime, ms| {
        ui.flush(Duration::from_millis(ms)).unwrap();
    };
    frame(&mut ui, 0);
    while ui.next_deadline() == Some(Duration::ZERO) {
        frame(&mut ui, 0);
    }
    assert_eq!(
        property(&ui, "gauge", "status"),
        InspectValue::Text("missing".into())
    );
    let _ = output.publish(80., Timestamp::new(1));
    let _ = output.publish(40., Timestamp::new(2));
    frame(&mut ui, 20);
    assert_eq!(property(&ui, "gauge", "value"), InspectValue::Number(40.));
    assert_eq!(property(&ui, "meter", "level"), InspectValue::Number(80.));
    let _ = other.publish(0., Timestamp::new(1));
    frame(&mut ui, 40);
    frame(&mut ui, 55);
    assert_eq!(
        property(&ui, "gauge", "status"),
        InspectValue::Text("quiet".into())
    );
    assert_eq!(
        property(&ui, "gauge", "secondary_status"),
        InspectValue::Text("current".into())
    );
    assert_eq!(
        property(&ui, "gauge", "secondary"),
        InspectValue::Number(0.)
    );
    let error = ui
        .theme()
        .palette(ui.theme().mode().unwrap())
        .unwrap()
        .color(ColorRole::Error);
    assert!(
        ui.paint()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c,DrawCommand::FillRect{color,..} if *color==error))
    );
    drop(output);
    drop(other);
    frame(&mut ui, 90);
    assert_eq!(
        property(&ui, "gauge", "status"),
        InspectValue::Text("disconnected".into())
    );
    assert_eq!(ui.next_deadline(), None);
}

#[test]
fn paused_and_hidden_gauges_do_not_keep_a_polling_deadline() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300., 100., 1.).unwrap())
        .unwrap();
    let (_out, input) = series_bridge(SeriesConfig::new(Capacity::new(8).unwrap()));
    let source = ui.series_source(input, Delivery::Polled);
    let active = ui.signal(false);
    let gauge = Gauge::new(source, ParameterSpec::new("Load", 0., 1., 0.).unwrap())
        .running_signal(active.read_only());
    let id = ui.mount_tree(gauge.key("gauge")).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.next_deadline(), None);
    active.set(true).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert!(ui.next_deadline().is_some());
    ui.set_visible(&id, false).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.next_deadline(), None);
}

#[test]
fn quiet_deadline_repaints_and_rejected_samples_do_not_refresh_the_pointer() {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(240., 36., 1.).unwrap())
        .unwrap();
    let (mut output, input) = series_bridge(SeriesConfig::new(Capacity::new(8).unwrap()));
    let source = ui.series_source(input, Delivery::Polled);
    let scale = ParameterSpec::new("Load", 0., 1., 0.).unwrap();
    let gauge = Gauge::new(source, scale).quiet_after(Duration::from_millis(5));
    ui.mount_tree(gauge.key("load")).unwrap();
    let pointer = |ui: &mut Runtime| {
        ui.paint().unwrap().commands().iter().find_map(|c| match c {
            DrawCommand::DrawVector {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
    };
    let palette = ui.theme().palette(ui.theme().mode().unwrap()).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    while ui.next_deadline() == Some(Duration::ZERO) {
        ui.flush(Duration::ZERO).unwrap();
    }
    let _ = output.publish(2., Timestamp::new(1));
    ui.flush(Duration::from_millis(20)).unwrap();
    let details = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .find(|c| c.key == "load")
            .unwrap()
            .details
    };
    assert_eq!(details(&ui).properties["value"], InspectValue::Number(2.));
    assert_eq!(pointer(&mut ui), Some(palette.color(ColorRole::Primary)));
    ui.flush(Duration::from_millis(25)).unwrap();
    assert_eq!(pointer(&mut ui), Some(palette.color(ColorRole::Muted)));
    assert_eq!(
        output.publish(f32::NAN, Timestamp::new(2)),
        PublishOutcome::Invalid
    );
    ui.flush(Duration::from_millis(50)).unwrap();
    assert_eq!(pointer(&mut ui), Some(palette.color(ColorRole::Muted)));
    assert_eq!(details(&ui).properties["value"], InspectValue::Number(2.));
    drop(output);
    ui.flush(Duration::from_millis(75)).unwrap();
    assert_eq!(pointer(&mut ui), None);
    assert!(!details(&ui).properties.contains_key("value"));
}
