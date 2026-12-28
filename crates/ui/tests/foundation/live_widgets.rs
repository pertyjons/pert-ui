//! The reusable level and trace widgets through the public facade: what they
//! draw, what they hold, and that they schedule nothing of their own.
use pert_ui::*;
use std::{cell::Cell, rc::Rc, time::Duration};

const FRAME: Duration = Duration::from_nanos(16_666_667);
type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Rig {
    ui: Runtime,
    root: WidgetId,
    endpoint: SeriesEndpoint<f32>,
    now: Duration,
    tick: u64,
}
impl Rig {
    fn new(capacity: usize, build: impl FnOnce(&Runtime, SeriesSource<f32>) -> Element) -> Self {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
            .unwrap();
        let config = SeriesConfig::new(Capacity::new(capacity).unwrap());
        let (endpoint, consumer) = series_bridge::<f32>(config);
        let source = ui.series_source(consumer, Delivery::Polled);
        let element = build(&ui, source);
        let root = ui
            .mount_tree(Element::new("column", Column::new([element])))
            .unwrap();
        // The first update subscribes; the runtime then activates the source.
        while ui.next_deadline() == Some(Duration::ZERO) {
            ui.flush(Duration::ZERO).unwrap();
        }
        Self {
            ui,
            root,
            endpoint,
            now: Duration::ZERO,
            tick: 0,
        }
    }
    fn publish(&mut self, values: &[f32]) {
        for &value in values {
            self.tick += 1;
            let _ = self.endpoint.publish(value, Timestamp::new(self.tick));
        }
    }
    /// Advances one presentation frame and returns how many components updated.
    fn frame(&mut self) -> usize {
        self.now += FRAME;
        self.ui.flush(self.now).unwrap().components_updated
    }
    fn property(&self, key: &str, name: &str) -> InspectValue {
        let snapshot = self.ui.inspect();
        let item = snapshot.components.iter().find(|c| c.key == key).unwrap();
        item.details.properties[name].clone()
    }
    fn role(&self, role: ColorRole) -> Color {
        let theme = self.ui.theme();
        theme.palette(theme.mode().unwrap()).unwrap().color(role)
    }
    fn rects(&mut self, role: ColorRole) -> Vec<[f32; 4]> {
        let color = self.role(role);
        let scene = self.ui.paint().unwrap();
        scene
            .commands()
            .iter()
            .filter_map(|command| match command {
                DrawCommand::FillRect { rect, color: c } if *c == color => Some(rect.values()),
                _ => None,
            })
            .collect()
    }
}
fn unit(name: &str) -> ParameterSpec<f32> {
    ParameterSpec::new(name, 0.0, 1.0, 0.0).unwrap()
}

#[test]
fn the_meter_shows_the_peak_of_what_arrived_and_holds_it_when_nothing_does() {
    let mut rig = Rig::new(64, |_, source| {
        Element::new("meter", LevelMeter::new(source, unit("Level")))
    });
    // Nothing delivered yet: the rest value, muted.
    assert_eq!(
        rig.property("meter", "available"),
        InspectValue::Bool(false)
    );
    assert!(rig.rects(ColorRole::Primary).is_empty());

    rig.publish(&[0.25, 0.75, 0.5]);
    assert_eq!(rig.frame(), 1);
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.75));
    let width = 3.0 * ThemeMetrics::default().metric(MetricRole::ControlWidth);
    let thickness = ThemeMetrics::default().metric(MetricRole::MeterThickness);
    assert_eq!(
        rig.rects(ColorRole::Primary),
        [[0.0, 0.0, width * 0.75, thickness]]
    );

    // A drain that finds nothing updates nobody, so the level simply stays.
    assert_eq!(rig.frame(), 0);
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.75));

    // A lower arrival replaces it: the fold is per arrival, not a lifetime peak.
    rig.publish(&[0.5]);
    rig.frame();
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.5));
}

#[test]
fn partial_meter_levels_leave_a_visible_gap_and_track_in_both_axes_and_themes() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for axis in [Orientation::Horizontal, Orientation::Vertical] {
            let mut rig = Rig::new(8, |_, source| {
                Element::new(
                    "meter",
                    LevelMeter::new(source, unit("Level")).orientation(axis),
                )
            });
            rig.ui.theme().set_mode(mode).unwrap();
            rig.ui.flush(Duration::ZERO).unwrap();
            let size = rig
                .ui
                .bounds(&rig.ui.children(&rig.root).unwrap()[0])
                .unwrap()
                .unwrap();
            let length = if axis == Orientation::Horizontal {
                size.width()
            } else {
                size.height()
            };
            let thickness = ThemeMetrics::default().metric(MetricRole::MeterThickness);

            for level in [0.0, 0.5, 1.0 - thickness / (2.0 * length), 1.0] {
                rig.publish(&[level]);
                rig.frame();
                let fill = rig.rects(ColorRole::Primary);
                let track = rig.rects(ColorRole::Outline);
                if level == 0.0 {
                    assert!(fill.is_empty(), "{mode:?} {axis:?}");
                    assert_eq!(track.len(), 1, "{mode:?} {axis:?}");
                    continue;
                }
                assert_eq!(fill.len(), 1, "{mode:?} {axis:?} {level}");
                if level == 1.0 {
                    assert!(track.is_empty(), "{mode:?} {axis:?}");
                    continue;
                }
                assert_eq!(track.len(), 1, "{mode:?} {axis:?} {level}");
                let gap = if axis == Orientation::Horizontal {
                    track[0][0] - (fill[0][0] + fill[0][2])
                } else {
                    fill[0][1] - (track[0][1] + track[0][3])
                };
                let remaining_track = if axis == Orientation::Horizontal {
                    track[0][2]
                } else {
                    track[0][3]
                };
                assert!(
                    gap > 0.0 && remaining_track > 0.0,
                    "{mode:?} {axis:?} {level}: gap {gap}, track {remaining_track}"
                );
                let expected = (thickness / 2.0).min(length * (1.0 - level) / 2.0);
                assert!(
                    (gap - expected).abs() < 0.001,
                    "{mode:?} {axis:?} {level}: gap {gap}, expected {expected}"
                );
            }
        }
    }
}

#[test]
fn values_outside_the_scale_rest_at_its_ends_and_non_finite_values_are_ignored() {
    let mut rig = Rig::new(64, |_, source| {
        let scale = ParameterSpec::new("Gain", -60.0, 0.0, -60.0).unwrap();
        Element::new("meter", LevelMeter::new(source, scale))
    });
    rig.publish(&[12.0]);
    rig.frame();
    let width = 3.0 * ThemeMetrics::default().metric(MetricRole::ControlWidth);
    assert_eq!(rig.rects(ColorRole::Primary)[0][2], width);
    rig.publish(&[f32::NAN, f32::INFINITY]);
    rig.frame();
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(12.0));
    rig.publish(&[-90.0]);
    rig.frame();
    assert!(rig.rects(ColorRole::Primary).is_empty(), "an empty bar");

    // Semantics carry the value on the scale, under the scale's name.
    let snapshot = rig.ui.inspect();
    let meter = snapshot
        .components
        .iter()
        .find(|c| c.key == "meter")
        .unwrap();
    let semantics = meter.details.semantics.as_ref().unwrap();
    assert_eq!(semantics.role, SemanticRole::Readout);
    assert_eq!(semantics.name.as_deref(), Some("Gain"));
    assert_eq!(
        semantics.value,
        Some(SemanticValue::Number {
            value: -90.0,
            minimum: Some(-60.0),
            maximum: Some(0.0),
        })
    );
}

#[test]
fn a_logarithmic_scale_places_the_level_by_ratio() {
    let mut rig = Rig::new(8, |_, source| {
        let scale = ParameterSpec::new("Rate", 1.0, 100.0, 1.0)
            .unwrap()
            .with_mapping(ParameterMapping::Logarithmic)
            .unwrap();
        Element::new("meter", LevelMeter::new(source, scale))
    });
    rig.publish(&[10.0]);
    rig.frame();
    let width = 3.0 * ThemeMetrics::default().metric(MetricRole::ControlWidth);
    let drawn = rig.rects(ColorRole::Primary)[0][2];
    assert!((drawn - width / 2.0).abs() < 1e-3, "{drawn}");
}

#[test]
fn the_peak_marker_is_released_by_one_deadline_and_nothing_else_is_scheduled() {
    let hold = Duration::from_millis(500);
    let mut rig = Rig::new(64, |_, source| {
        Element::new(
            "meter",
            LevelMeter::new(source, unit("Level")).peak_hold(hold),
        )
    });
    rig.publish(&[0.75]);
    rig.frame();
    assert_eq!(rig.property("meter", "peak"), InspectValue::Number(0.75));
    rig.publish(&[0.25]);
    rig.frame();
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.25));
    assert_eq!(rig.property("meter", "peak"), InspectValue::Number(0.75));
    assert_eq!(rig.rects(ColorRole::OnSurface).len(), 1, "the marker");

    // The data stops. Polling continues at the frame ceiling, but the meter's
    // own deadline is the release, after which the marker rests on the level.
    while rig.now < FRAME + hold {
        rig.frame();
    }
    assert_eq!(rig.property("meter", "peak"), InspectValue::Number(0.25));
    let updates_before = rig.frame();
    assert_eq!(
        updates_before, 0,
        "released: the meter asks for nothing more"
    );
}

#[test]
fn a_peak_at_the_scale_start_keeps_its_whole_marker_in_both_axes() {
    for axis in [Orientation::Horizontal, Orientation::Vertical] {
        let mut rig = Rig::new(8, |_, source| {
            let meter = LevelMeter::new(source, unit("Level")).peak_hold(Duration::from_secs(1));
            Element::new("meter", meter.orientation(axis))
        });
        rig.publish(&[0.0]);
        rig.frame();
        let meter = rig.ui.children(&rig.root).unwrap()[0].clone();
        let bounds = rig.ui.bounds(&meter).unwrap().unwrap();
        let [x, y, width, height] = rig.rects(ColorRole::OnSurface)[0];
        assert!(width > 0.0 && height > 0.0, "{axis:?}");
        assert!(x >= bounds.x() && x + width <= bounds.x() + bounds.width());
        assert!(y >= bounds.y() && y + height <= bounds.y() + bounds.height());
    }
}

#[test]
fn a_dropped_endpoint_mutes_the_meter_and_ends_scheduling() {
    let mut rig = Rig::new(8, |_, source| {
        Element::new("meter", LevelMeter::new(source, unit("Level")))
    });
    rig.publish(&[0.5]);
    rig.frame();
    let Rig {
        mut ui,
        endpoint,
        now,
        ..
    } = rig;
    drop(endpoint);
    ui.flush(now + FRAME).unwrap();
    assert_eq!(ui.next_deadline(), None);
    let snapshot = ui.inspect();
    let meter = snapshot
        .components
        .iter()
        .find(|c| c.key == "meter")
        .unwrap();
    assert_eq!(
        meter.details.properties["available"],
        InspectValue::Bool(false)
    );
}

#[test]
fn a_paused_or_hidden_widget_is_not_subscribed_so_nothing_is_drained() -> TestResult {
    let mut running = None;
    let mut rig = Rig::new(64, |ui, source| {
        let signal = ui.signal(true);
        let element = Element::new(
            "trace",
            Trace::new(source, unit("Signal")).running_signal(signal.read_only()),
        );
        running = Some(signal);
        element
    });
    let running = running.ok_or("signal")?;
    assert!(
        rig.ui.next_deadline().is_some(),
        "a running trace is polled"
    );
    running.set(false)?;
    rig.frame();
    rig.frame();
    assert_eq!(
        rig.ui.next_deadline(),
        None,
        "paused: no subscriber remains"
    );
    running.set(true)?;
    rig.frame();
    assert!(rig.ui.next_deadline().is_some());
    Ok(())
}

#[test]
fn the_trace_draws_one_span_per_column_and_breaks_at_gaps() {
    let mut rig = Rig::new(1024, |_, source| {
        let scale = ParameterSpec::new("Signal", -1.0, 1.0, 0.0).unwrap();
        Element::new("trace", Trace::new(source, scale))
    });
    assert!(rig.rects(ColorRole::Primary).is_empty(), "no data, no line");
    let width = 3.0 * ThemeMetrics::default().metric(MetricRole::ControlWidth);
    let height = 8.0 * ThemeMetrics::default().metric(MetricRole::MeterThickness);

    // Four points across the full width: a rising ramp, joined column to column.
    rig.publish(&[-1.0, 0.0, 0.0, 1.0]);
    rig.frame();
    let spans = rig.rects(ColorRole::Primary);
    assert_eq!(spans.len(), 4);
    assert_eq!(spans[0], [0.0, height - 1.0, width / 4.0, 1.0], "the floor");
    // The second column joins up from the first point to its own.
    assert_eq!(
        spans[1],
        [width / 4.0, height / 2.0, width / 4.0, height / 2.0]
    );
    assert_eq!(spans[3][1], 0.0, "the ceiling");
    assert_eq!(rig.property("trace", "points"), InspectValue::Number(4.0));

    // A value that is not a number is not drawn and is not joined across.
    rig.publish(&[f32::NAN, -1.0]);
    rig.frame();
    let spans = rig.rects(ColorRole::Primary);
    assert_eq!(spans.len(), 5, "six points, one of them undrawn");
    let last = spans[4];
    assert_eq!(last[3], 1.0, "not joined to the ceiling before the gap");

    // Denser than the screen: never more columns than physical pixels.
    let many: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.05).sin()).collect();
    rig.publish(&many);
    rig.frame();
    assert_eq!(rig.rects(ColorRole::Primary).len(), width as usize);
}

#[test]
fn widgets_of_another_runtime_are_rejected_not_silently_empty() {
    let other = crate::support::noto_runtime();
    let config = SeriesConfig::new(Capacity::new(8).unwrap());
    let (_endpoint, consumer) = series_bridge::<f32>(config);
    let foreign = other.series_source(consumer, Delivery::Polled);
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(Element::new("trace", Trace::new(foreign, unit("Signal"))))
        .unwrap();
    assert!(matches!(
        ui.flush(Duration::ZERO),
        Err(RuntimeError::ForeignRuntime)
    ));
}

/// Re-describes the column's only child and checks that it kept its identity.
fn redescribe(rig: &mut Rig, next: Element) {
    let before = rig.ui.children(&rig.root).unwrap()[0].clone();
    rig.ui.reconcile_children(&rig.root, vec![next]).unwrap();
    assert_eq!(
        rig.ui.children(&rig.root).unwrap()[0],
        before,
        "reconciled, not remounted"
    );
}

#[test]
fn a_redescribed_meter_reads_its_new_source_and_scale() {
    let mut rig = Rig::new(64, |_, source| {
        Element::new("meter", LevelMeter::new(source, unit("Level")))
    });
    rig.publish(&[0.75]);
    rig.frame();
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.75));

    let config = SeriesConfig::new(Capacity::new(64).unwrap());
    let (mut other, consumer) = series_bridge::<f32>(config);
    let source = rig.ui.series_source(consumer, Delivery::Polled);
    let scale = ParameterSpec::new("Other", 0.0, 2.0, 0.5).unwrap();
    redescribe(
        &mut rig,
        Element::new("meter", LevelMeter::new(source, scale)),
    );
    rig.frame();
    // The old source's level is gone: the new scale's rest value until the new
    // source delivers, and the old endpoint no longer drives the meter.
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.5));
    assert_eq!(
        rig.property("meter", "available"),
        InspectValue::Bool(false)
    );
    // The first drain of a newly subscribed source discards its backlog, so
    // publish once the runtime has activated it.
    while rig.ui.next_deadline() == Some(rig.now) {
        rig.ui.flush(rig.now).unwrap();
    }
    let _ = other.publish(1.5, Timestamp::new(1));
    rig.publish(&[0.25]);
    rig.frame();
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(1.5));
    let name = rig
        .ui
        .inspect()
        .components
        .iter()
        .find(|c| c.key == "meter")
        .unwrap()
        .details
        .semantics
        .clone()
        .unwrap()
        .name;
    assert_eq!(name.as_deref(), Some("Other"));
}

#[test]
fn a_redescribed_trace_draws_its_points_on_the_new_scale_in_the_new_color() {
    let kept = std::cell::RefCell::new(None);
    let mut rig = Rig::new(64, |_, source| {
        kept.replace(Some(source.clone()));
        Element::new("trace", Trace::new(source, unit("Signal")))
    });
    rig.publish(&[0.5, 0.5]);
    rig.frame();
    let before = rig.rects(ColorRole::Primary);
    assert!(!before.is_empty());

    // Same source, a paused run, a new scale and color: the retained points
    // are redrawn at once without a new read.
    let source = kept.take().unwrap();
    let paused = rig.ui.signal(false);
    let scale = ParameterSpec::new("Signal", 0.0, 2.0, 0.0).unwrap();
    redescribe(
        &mut rig,
        Element::new(
            "trace",
            Trace::new(source, scale)
                .color_role(ColorRole::Secondary)
                .running_signal(paused.read_only()),
        ),
    );
    rig.frame();
    assert!(rig.rects(ColorRole::Primary).is_empty());
    let after = rig.rects(ColorRole::Secondary);
    assert_eq!(after.len(), before.len());
    assert!(
        after[0][1] > before[0][1],
        "0.5 of 2 sits lower than 0.5 of 1"
    );
}

/// Reads a series, unless it fails before that.
struct Reader(SeriesSource<f32>, Signal<bool>, Rc<Cell<usize>>);
impl Component for Reader {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if cx.read(&self.1.read_only())? {
            return Err(RuntimeError::Exhausted);
        }
        self.2
            .set(cx.read_series(&self.0, |_, window| window.len())?);
        Ok(())
    }
}

#[test]
fn a_failed_update_keeps_its_series_until_the_retry() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    let config = SeriesConfig::new(Capacity::new(8)?);
    let (mut endpoint, consumer) = series_bridge::<f32>(config);
    let source = ui.series_source(consumer, Delivery::Polled);
    let failing = ui.signal(false);
    let seen = Rc::new(Cell::new(0));
    ui.mount_tree(Element::new(
        "reader",
        Reader(source, failing.clone(), seen.clone()),
    ))?;
    let mut now = Duration::ZERO;
    let mut flush = |ui: &mut Runtime| {
        now += Duration::from_secs(1);
        ui.flush(now).map(|_| ())
    };
    flush(&mut ui)?;
    flush(&mut ui)?;
    failing.set(true)?;
    // Twice, so the series also outlives a failed retry.
    assert!(flush(&mut ui).is_err());
    assert!(flush(&mut ui).is_err());
    let _ = endpoint.publish(1.0, Timestamp::new(1));
    failing.set(false)?;
    flush(&mut ui)?;
    flush(&mut ui)?;
    assert_eq!(seen.get(), 1, "the value published meanwhile arrived");
    Ok(())
}

#[cfg(feature = "cpu")]
/// The colors down or along the middle of the component `key`.
fn strip(rig: &mut Rig, key: &str, vertical: bool) -> Vec<[u8; 4]> {
    let id = rig.ui.find_descendant(&rig.root, key).unwrap().unwrap();
    let bounds = rig.ui.bounds(&id).unwrap().unwrap();
    let scene = rig.ui.paint().unwrap();
    let image = cpu::CpuRenderer::new().render(&scene).unwrap();
    let pixel = |x: f32, y: f32| {
        let at = (y as usize * image.width() as usize + x as usize) * 4;
        <[u8; 4]>::try_from(&image.pixels()[at..at + 4]).unwrap()
    };
    let [x, y, w, h] = bounds.values();
    if vertical {
        (0..h as usize)
            .map(|i| pixel(x + w / 2., y + i as f32))
            .collect()
    } else {
        (0..w as usize)
            .map(|i| pixel(x + i as f32, y + h / 2.))
            .collect()
    }
}
#[cfg(feature = "cpu")]
/// Runs of equal colors that are not background, and their lengths.
fn blocks(strip: &[[u8; 4]], color: Color) -> usize {
    let color = color.to_srgb8();
    let mut last = false;
    let mut count = 0;
    for pixel in strip {
        let same = pixel[..3] == color[..3];
        count += usize::from(same && !last);
        last = same;
    }
    count
}

#[test]
fn a_banded_meter_colors_each_zone_its_level_passes() {
    let scale = unit("Level");
    let zones = [
        (scale.normalize(&0.5).unwrap(), ColorRole::Warning),
        (scale.normalize(&0.75).unwrap(), ColorRole::Primary),
        (scale.normalize(&0.75).unwrap(), ColorRole::Error),
    ];
    let mut rig = Rig::new(8, |_, source| {
        let meter = LevelMeter::new(source, scale).color_role(ColorRole::Success);
        Container::new(meter.bands(zones).thickness(Length::from(20)).key("meter"))
            .preferred_size(Size::from([200, 20]))
            .key("frame")
    });
    rig.publish(&[0.6]);
    rig.frame();
    let [low] = rig.rects(ColorRole::Success)[..] else {
        panic!("one low zone")
    };
    let [warm] = rig.rects(ColorRole::Warning)[..] else {
        panic!("one warm zone")
    };
    assert_eq!([low[2], low[3]], [100., 20.]);
    assert!((warm[0] - low[0] - 100.).abs() < 1e-3 && (warm[2] - 20.).abs() < 1e-3);
    assert!(rig.rects(ColorRole::Error).is_empty());
    rig.publish(&[1.]);
    rig.frame();
    assert_eq!(
        rig.rects(ColorRole::Error).len(),
        1,
        "the last duplicate wins"
    );
    assert!(rig.rects(ColorRole::Primary).is_empty());
}

#[cfg(feature = "cpu")]
#[test]
fn a_segmented_meter_lights_whole_segments_and_the_held_one() {
    for axis in [Orientation::Horizontal, Orientation::Vertical] {
        let vertical = axis == Orientation::Vertical;
        let scale = unit("Level");
        let hot = scale.normalize(&0.8).unwrap();
        let mut rig = Rig::new(8, |_, source| {
            let meter = LevelMeter::new(source, scale)
                .orientation(axis)
                .color_role(ColorRole::Success)
                .bands([(hot, ColorRole::Error)])
                .segments(std::num::NonZeroU16::new(10))
                .thickness(Length::from(20))
                .peak_hold(Duration::from_secs(1));
            let size = if vertical { [20, 200] } else { [200, 20] };
            Container::new(meter.key("meter"))
                .preferred_size(Size::from(size))
                .key("frame")
        });
        rig.publish(&[0.95]);
        rig.frame();
        let (green, red) = (rig.role(ColorRole::Success), rig.role(ColorRole::Error));
        let line = strip(&mut rig, "meter", vertical);
        assert_eq!(
            (blocks(&line, green), blocks(&line, red)),
            (8, 2),
            "{axis:?}"
        );
        rig.publish(&[0.31]);
        rig.frame();
        let line = strip(&mut rig, "meter", vertical);
        // Three passed, the fourth begun, and the segment that held 0.95.
        assert_eq!(
            (blocks(&line, green), blocks(&line, red)),
            (4, 1),
            "{axis:?}"
        );
        let end = if vertical { 5 } else { 194 };
        assert_eq!(
            line[end][..3],
            red.to_srgb8()[..3],
            "the peak is at the far end"
        );
    }
}

#[test]
fn a_meter_too_short_for_its_segments_draws_fewer() {
    let mut rig = Rig::new(8, |_, source| {
        let meter = LevelMeter::new(source, unit("Level")).segments(std::num::NonZeroU16::MAX);
        Container::new(meter.key("meter"))
            .preferred_size(Size::from([30, 12]))
            .key("frame")
    });
    rig.publish(&[1.]);
    rig.frame();
    let shapes = rig.ui.paint().unwrap();
    assert!((1..=10).contains(&shapes.commands().len()));
}

#[test]
fn a_smooth_trace_keeps_peaks_breaks_and_lone_readings() -> TestResult {
    let scale = ParameterSpec::new("Signal", -1.0, 1.0, 0.0)?;
    let zero = scale.normalize(&0.)?;
    let look = |source| {
        let trace = Trace::new(source, scale.clone()).line_width(Length::from(4));
        Container::new(trace.fill(zero).key("trace"))
            .preferred_size(Size::from([200, 100]))
            .key("frame")
    };
    // Far denser than the screen: one sample in 4096 reaches the top.
    let mut rig = Rig::new(4096, |_, source| look(source));
    let mut values = vec![0.; 4096];
    values[2048] = 1.;
    rig.publish(&values);
    rig.frame();
    let scene = rig.ui.paint()?;
    let [area, line] = scene.vectors() else {
        return Err("an area and a line".into());
    };
    let points: Vec<Point> = line
        .path()
        .elements()
        .iter()
        .filter_map(|element| match element {
            PathElement::Move(point) | PathElement::Line(point) => Some(*point),
            _ => None,
        })
        .collect();
    assert!(points.len() <= 400, "two for each column: {}", points.len());
    assert!(points.is_sorted_by(|a, b| a.x() <= b.x()));
    let top = points.iter().map(|point| point.y()).fold(100., f32::min);
    assert_eq!(top, 2., "the peak stays, half a line inside");
    assert!(area.path().elements().len() > points.len());

    // Values that are no numbers part the line, and one alone is a dot.
    let mut rig = Rig::new(8, |_, source| look(source));
    rig.publish(&[0.5, 0.5, f32::NAN, 0., f32::NAN, 0.5, 0.5]);
    rig.frame();
    let shapes = rig.ui.paint()?.vectors().len();
    assert_eq!(shapes, 5, "two areas, two lines and a dot");
    #[cfg(feature = "cpu")]
    {
        let color = rig.role(ColorRole::Primary);
        let line = strip(&mut rig, "trace", false);
        assert_eq!(blocks(&line, color), 1, "only the dot lies at zero");
    }

    // A break between two readings that share a column of a dense window.
    let mut rig = Rig::new(4096, |_, source| look(source));
    let mut values = vec![0.; 4096];
    values[2048..].fill(1.);
    values[2050] = f32::NAN;
    values[2048..2050].fill(0.);
    rig.publish(&values);
    rig.frame();
    let scene = rig.ui.paint()?;
    let lines = scene.vectors().iter().skip(2).map(|vector| {
        let points = vector.path().elements().iter().filter_map(|e| match e {
            PathElement::Move(point) | PathElement::Line(point) => Some(point.y()),
            _ => None,
        });
        points.fold((100_f32, 0_f32), |(low, high), y| (low.min(y), high.max(y)))
    });
    // The areas come first, then the line before the break and the one after.
    let lines: Vec<_> = lines.collect();
    assert_eq!(
        lines,
        [(50., 50.), (2., 2.)],
        "nothing joins the two levels"
    );
    Ok(())
}

#[cfg(feature = "cpu")]
fn heat() -> ScaleGradient {
    ScaleGradient::new([
        (NormalizedValue::MIN, ColorRole::Success),
        (NormalizedValue::MAX, ColorRole::Error),
    ])
    .unwrap()
}
#[cfg(feature = "cpu")]
fn near(pixel: [u8; 4], color: Color) -> bool {
    let color = color.to_srgb8();
    (0..3).all(|i| pixel[i].abs_diff(color[i]) < 14)
}

#[cfg(feature = "cpu")]
#[test]
fn a_gradient_keeps_its_colors_at_their_places_on_the_scale() {
    for segments in [None, std::num::NonZeroU16::new(40)] {
        for axis in [Orientation::Horizontal, Orientation::Vertical] {
            let vertical = axis == Orientation::Vertical;
            let mut rig = Rig::new(8, |_, source| {
                let meter = LevelMeter::new(source, unit("Level"))
                    .orientation(axis)
                    .gradient(heat())
                    .segments(segments)
                    .thickness(Length::from(20));
                let size = if vertical { [20, 200] } else { [200, 20] };
                Container::new(meter.key("meter"))
                    .preferred_size(Size::from(size))
                    .key("frame")
            });
            let (low, high) = (rig.role(ColorRole::Success), rig.role(ColorRole::Error));
            let mut read = |level: f32| {
                rig.publish(&[level]);
                rig.frame();
                let mut line = strip(&mut rig, "meter", vertical);
                if vertical {
                    line.reverse();
                }
                line
            };
            let full = read(1.);
            assert!(near(full[2], low) && near(full[197], high), "{axis:?}");
            assert!(!near(full[102], low) && !near(full[102], high));
            let half = read(0.6);
            assert_eq!(
                half[..100],
                full[..100],
                "a lower level hides, not squeezes"
            );
            assert_ne!(half[182], full[182]);
        }
    }
}

#[cfg(feature = "cpu")]
#[test]
fn a_trace_takes_its_color_from_the_value() -> TestResult {
    for smooth in [false, true] {
        let mut rig = Rig::new(8, |_, source| {
            let trace = Trace::new(source, unit("Signal")).gradient(heat());
            let trace = if smooth {
                trace.line_width(Length::from(6)).fill(NormalizedValue::MIN)
            } else {
                trace
            };
            Container::new(trace.key("trace"))
                .preferred_size(Size::from([200, 100]))
                .key("frame")
        });
        for (value, role) in [(0., ColorRole::Success), (1., ColorRole::Error)] {
            rig.publish(&[value; 8]);
            rig.frame();
            let color = rig.role(role);
            let line = strip(&mut rig, "trace", true);
            let edge = if value > 0.5 { 0 } else { 99 };
            assert!(
                near(line[edge], color),
                "{value} {smooth}: {:?}",
                line[edge]
            );
        }
    }
    Ok(())
}

fn bar(rig: &mut Rig) -> f32 {
    rig.rects(ColorRole::Primary)
        .iter()
        .map(|rect| rect[2])
        .sum()
}

#[test]
fn a_falling_bar_sinks_steadily_and_then_stops() {
    let falling = |_: &Runtime, source| {
        let meter = LevelMeter::new(source, unit("Level")).fall(Duration::from_secs(1));
        Container::new(meter.key("meter"))
            .preferred_size(Size::from([200, 12]))
            .key("frame")
    };
    let mut rig = Rig::new(8, falling);
    rig.publish(&[1.]);
    rig.frame();
    assert_eq!(bar(&mut rig), 200., "a higher level shows at once");
    rig.publish(&[0.5]);
    rig.frame();
    assert_eq!(rig.property("meter", "level"), InspectValue::Number(0.5));
    let first = bar(&mut rig);
    assert_eq!(first, 200., "it starts now, however long the meter rested");
    for _ in 0..12 {
        rig.frame();
    }
    let later = bar(&mut rig);
    assert!(
        (first - later - 40.).abs() < 1.,
        "a fifth of a second: {later}"
    );
    for _ in 0..30 {
        rig.frame();
    }
    assert_eq!(bar(&mut rig), 100.);
    assert_eq!(rig.frame(), 0, "nothing moves any more");

    // A fall far too slow for one frame to show still arrives.
    let mut rig = Rig::new(8, |_, source| {
        let meter = LevelMeter::new(source, unit("Level")).fall(Duration::from_secs(1_000_000));
        Container::new(meter.key("meter"))
            .preferred_size(Size::from([200, 12]))
            .key("frame")
    });
    rig.publish(&[1.]);
    rig.frame();
    rig.publish(&[0.]);
    rig.frame();
    rig.frame();
    let later = rig.now + Duration::from_secs(500_000);
    rig.ui.flush(later).unwrap();
    assert!((bar(&mut rig) - 100.).abs() < 0.1);

    // Reduced motion shows the level without a way there.
    let mut rig = Rig::new(8, falling);
    rig.ui
        .ui_settings()
        .set_motion(MotionPreference::Reduced)
        .unwrap();
    rig.publish(&[1.]);
    rig.frame();
    rig.publish(&[0.5]);
    rig.frame();
    assert_eq!(bar(&mut rig), 100.);
}

#[test]
fn a_paused_meter_finishes_its_fall_and_then_sleeps() -> TestResult {
    let mut running = None;
    let mut rig = Rig::new(8, |ui, source| {
        let flag = ui.signal(true);
        running = Some(flag.clone());
        let meter = LevelMeter::new(source, unit("Level"))
            .fall(Duration::from_secs(1))
            .running_signal(&flag);
        Container::new(meter.key("meter"))
            .preferred_size(Size::from([200, 12]))
            .key("frame")
    });
    rig.publish(&[1.]);
    rig.frame();
    rig.publish(&[0.5]);
    rig.frame();
    running.ok_or("flag")?.set(false)?;
    for _ in 0..40 {
        rig.frame();
    }
    assert_eq!(bar(&mut rig), 100.);
    assert_eq!(rig.ui.next_deadline(), None);
    Ok(())
}

#[test]
fn a_falling_meter_shows_its_first_level_at_once() {
    let mut rig = Rig::new(8, |_, source| {
        let scale = ParameterSpec::new("Level", 0.0, 1.0, 0.8).unwrap();
        let meter = LevelMeter::new(source, scale).fall(Duration::from_secs(1));
        Container::new(meter.key("meter"))
            .preferred_size(Size::from([200, 12]))
            .key("frame")
    });
    rig.publish(&[0.5]);
    rig.frame();
    assert_eq!(bar(&mut rig), 100., "not a fall from the scale's default");
}

#[test]
fn live_widgets_without_length_or_thickness_draw_nothing() -> TestResult {
    let scale = unit("Level");
    let colors = ScaleGradient::new([
        (NormalizedValue::MIN, ColorRole::Success),
        (NormalizedValue::MAX, ColorRole::Error),
    ])?;
    for size in [[0, 20], [20, 0], [0, 0]] {
        for axis in [Orientation::Horizontal, Orientation::Vertical] {
            for segments in [None, std::num::NonZeroU16::new(4)] {
                let mut rig = Rig::new(8, |_, source| {
                    let meter = LevelMeter::new(source.clone(), scale.clone())
                        .orientation(axis)
                        .segments(segments)
                        .gradient(colors.clone());
                    let trace = Trace::new(source, scale.clone())
                        .line_width(Length::from(3))
                        .fill(NormalizedValue::MIN)
                        .gradient(colors.clone());
                    let boxed = |key: &str, element: Element| {
                        Container::new(element)
                            .preferred_size(Size::from(size))
                            .key(key.to_owned())
                    };
                    let parts = [
                        boxed("a", meter.key("meter")),
                        boxed("b", trace.key("trace")),
                    ];
                    Column::new(parts).align(Align::Start).key("both")
                });
                rig.publish(&[0.5, 0.9]);
                rig.frame();
                rig.ui.paint()?;
            }
        }
    }
    Ok(())
}
