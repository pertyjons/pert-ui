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

#[test]
fn a_dial_points_from_left_over_the_top_to_the_right() -> Result<(), Box<dyn std::error::Error>> {
    for (value, column) in [(0., 0.2), (50., 0.5), (100., 0.8), (500., 0.8)] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(200., 110., 1.)?)?;
        let (mut output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
        let source = ui.series_source(input, Delivery::Polled);
        let scale = ParameterSpec::new("Speed", 0., 100., 0.)?;
        let gauge = Gauge::new(source, scale.clone())
            .style(pert_ui_extras::GaugeStyle::Dial)
            .bands([(scale.normalize(&70.)?, ColorRole::Error)])
            .markers([scale.normalize(&50.)?]);
        ui.mount_tree(gauge.key("speed"))?;
        while ui.next_deadline() == Some(Duration::ZERO) {
            ui.flush(Duration::ZERO)?;
        }
        let without = ui.paint()?.vectors().len();
        assert_eq!(
            without, 4,
            "two bands, a tick and the hub, no needle before a reading"
        );
        let _ = output.publish(value, Timestamp::new(1));
        ui.flush(ui.next_deadline().ok_or("polled")?)?;
        let scene = ui.paint()?;
        assert_eq!(scene.vectors().len(), without + 1);
        // The hub is drawn last, over the needle.
        let needle = scene.vectors().iter().rev().nth(1).ok_or("needle")?;
        let Some(PathElement::Line(tip)) = needle.path().elements().last() else {
            return Err("a needle is one line".into());
        };
        assert!((tip.x() / 200. - column).abs() < 0.12, "{value}: {tip:?}");
        assert!(tip.y() <= 110. && tip.x() >= 0. && tip.x() <= 200.);
        // The band that starts at 70 covers the right end of the arc.
        let image = cpu::CpuRenderer::new().render(&scene)?;
        let red = ui
            .theme()
            .palette(ui.theme().mode()?)?
            .color(ColorRole::Error);
        let found = image
            .pixels()
            .chunks(4)
            .enumerate()
            .filter(|(_, pixel)| pixel[..3] == red.to_srgb8()[..3]);
        let columns: Vec<usize> = found.map(|(i, _)| i % 200).collect();
        assert!(!columns.is_empty() && columns.iter().all(|&x| x > 130));
    }
    Ok(())
}

#[test]
fn a_dial_draws_in_any_size() -> Result<(), Box<dyn std::error::Error>> {
    for [w, h] in [[1., 1.], [300., 8.], [8., 300.], [40., 40.]] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(w, h, 1.5)?)?;
        let (_output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
        let source = ui.series_source(input, Delivery::Polled);
        let scale = ParameterSpec::new("Speed", 0., 100., 0.)?;
        let gauge = Gauge::new(source, scale).style(pert_ui_extras::GaugeStyle::Dial);
        ui.mount_tree(gauge.key("speed"))?;
        ui.flush(Duration::ZERO)?;
        ui.paint()?;
    }
    Ok(())
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Rig {
    ui: Runtime,
    output: SeriesEndpoint<f32>,
    tick: u64,
}
impl Rig {
    fn new(
        size: [f32; 2],
        look: impl FnOnce(Gauge) -> Gauge,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(size[0], size[1], 1.)?)?;
        let (output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
        let source = ui.series_source(input, Delivery::Polled);
        let scale = ParameterSpec::new("Speed", 0., 100., 0.)?;
        ui.mount_tree(look(Gauge::new(source, scale)).key("speed"))?;
        while ui.next_deadline() == Some(Duration::ZERO) {
            ui.flush(Duration::ZERO)?;
        }
        Ok(Self {
            ui,
            output,
            tick: 0,
        })
    }
    fn publish(&mut self, value: f32) {
        self.tick += 1;
        let _ = self.output.publish(value, Timestamp::new(self.tick));
    }
    fn after(&mut self, ms: u64) -> TestResult {
        self.ui.flush(self.ui.now() + Duration::from_millis(ms))?;
        Ok(())
    }
    fn texts(&mut self) -> Result<Vec<Rect>, Box<dyn std::error::Error>> {
        let scene = self.ui.paint()?;
        let texts = scene.commands().iter().filter_map(|command| match command {
            DrawCommand::DrawMask { rect, .. } => Some(*rect),
            _ => None,
        });
        Ok(texts.collect())
    }
    /// The needle's tip as a part of the width.
    fn tip(&mut self) -> Result<f32, Box<dyn std::error::Error>> {
        let width = self.ui.viewport().width();
        let scene = self.ui.paint()?;
        let needle = scene.vectors().iter().rev().nth(1).ok_or("needle")?;
        match needle.path().elements().last() {
            Some(PathElement::Line(tip)) => Ok(tip.x() / width),
            _ => Err("a needle is one line".into()),
        }
    }
}

#[test]
fn a_gliding_needle_arrives_and_then_rests() -> TestResult {
    let look = |gauge: Gauge| {
        let gauge = gauge.style(pert_ui_extras::GaugeStyle::Dial);
        gauge.glide(Duration::from_millis(200))
    };
    let mut rig = Rig::new([200., 110.], look)?;
    rig.publish(0.);
    rig.after(20)?;
    let left = rig.tip()?;
    assert!(left < 0.2, "the first reading shows at once: {left}");
    rig.publish(100.);
    rig.after(20)?;
    rig.after(60)?;
    let between = rig.tip()?;
    assert!(between > left + 0.02 && between < 0.8, "{between}");
    rig.after(300)?;
    rig.after(20)?;
    let right = rig.tip()?;
    assert!(right > 0.8, "{right}");
    let report = rig.ui.flush(rig.ui.now() + Duration::from_millis(20))?;
    assert_eq!(report.components_updated, 0, "nothing moves any more");

    let mut rig = Rig::new([200., 110.], look)?;
    rig.ui.ui_settings().set_motion(MotionPreference::Reduced)?;
    rig.publish(0.);
    rig.after(20)?;
    rig.publish(100.);
    rig.after(20)?;
    assert_eq!(rig.tip()?, right);
    Ok(())
}

#[test]
fn a_readout_adds_a_line_below_the_scale_and_drops_ends_that_do_not_fit() -> TestResult {
    for style in [
        pert_ui_extras::GaugeStyle::Linear,
        pert_ui_extras::GaugeStyle::Dial,
    ] {
        let look = |gauge: Gauge| gauge.style(style).readout(|value| format!("{value:.0} km"));
        let mut rig = Rig::new([240., 140.], look)?;
        assert_eq!(rig.texts()?.len(), 3, "the ends and a dash");
        rig.publish(40.);
        rig.after(20)?;
        let texts = rig.texts()?;
        assert_eq!(texts.len(), 3);
        for text in &texts {
            assert!(
                text.y() > 100. && text.y() + text.height() <= 140.,
                "{text:?}"
            );
            assert!(text.x() >= 0. && text.x() + text.width() <= 240.);
        }
        let details = &rig.ui.inspect().components[0].details;
        let value = details.semantics.as_ref().and_then(|s| s.value.clone());
        assert_eq!(value, Some(SemanticValue::Text("40 km (current)".into())));

        let mut narrow = Rig::new([60., 60.], look)?;
        narrow.publish(40.);
        narrow.after(20)?;
        assert_eq!(narrow.texts()?.len(), 1, "the value alone");
    }
    Ok(())
}

#[test]
fn a_gradient_runs_from_the_low_end_to_the_high_one() -> TestResult {
    for style in [
        pert_ui_extras::GaugeStyle::Linear,
        pert_ui_extras::GaugeStyle::Dial,
    ] {
        let colors = ScaleGradient::new([
            (NormalizedValue::MIN, ColorRole::Success),
            (NormalizedValue::MAX, ColorRole::Error),
        ])?;
        let mut rig = Rig::new([200., 110.], |gauge| gauge.style(style).gradient(colors))?;
        let image = cpu::CpuRenderer::new().render(&rig.ui.paint()?)?;
        let theme = rig.ui.theme();
        let palette = theme.palette(theme.mode()?)?;
        let columns = |role| {
            let color: [u8; 4] = palette.color(role).to_srgb8();
            let near = move |pixel: &[u8]| (0..3).all(|i| pixel[i].abs_diff(color[i]) < 10);
            let pixels = image.pixels().chunks(4).enumerate();
            let found = pixels.filter(move |(_, pixel)| near(pixel));
            found.map(|(i, _)| i % 200).collect::<Vec<_>>()
        };
        let (low, high) = (columns(ColorRole::Success), columns(ColorRole::Error));
        assert!(
            !low.is_empty() && low.iter().all(|&x| x < 60),
            "{style:?} {low:?}"
        );
        assert!(
            !high.is_empty() && high.iter().all(|&x| x > 140),
            "{style:?} {high:?}"
        );
    }
    Ok(())
}

#[test]
fn describing_a_paused_gauge_again_keeps_it_paused() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(200., 100., 1.)?)?;
    let (_output, input) = series_bridge(SeriesConfig::new(Capacity::new(8)?));
    let source = ui.series_source(input, Delivery::Polled);
    let running = ui.signal(false);
    let describe = || {
        let scale = ParameterSpec::new("Speed", 0., 100., 0.).unwrap();
        let gauge = Gauge::new(source.clone(), scale).running_signal(&running);
        vec![gauge.readout(|value| value.to_string()).key("speed")]
    };
    let root = ui.mount_tree(Element::new("root", Container::default()).children(describe()))?;
    ui.flush(Duration::ZERO)?;
    let paused = |ui: &Runtime| {
        let tree = ui.inspect();
        let gauge = tree.components.iter().find(|c| c.key == "speed");
        gauge.map(|c| c.details.properties["paused"].clone())
    };
    assert_eq!(paused(&ui), Some(InspectValue::Bool(true)));
    ui.reconcile_children(&root, describe())?;
    assert_eq!(paused(&ui), Some(InspectValue::Bool(true)));
    Ok(())
}
