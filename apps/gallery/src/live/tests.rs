use super::*;

const INTERVAL: Duration = Duration::from_nanos(16_666_667);

#[test]
fn measurement_card_lays_out_interactive_plots() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(920., 1400., 1.25)?)?;
    let root = ui.mount_tree(linked_plots(&ui)?)?;
    ui.flush(ui.now())?;
    for key in ["north", "south", "comparison", "frequency"] {
        let plot = ui.find_descendant(&root, key)?.ok_or("missing plot")?;
        let bounds = ui.bounds(&plot)?.ok_or("missing bounds")?;
        assert!(bounds.height() > 150., "{key} {bounds:?}");
    }
    let small = ui.find_descendant(&root, "small")?.ok_or("missing plot")?;
    let bounds = ui.bounds(&small)?.ok_or("missing bounds")?;
    assert!(
        bounds.width() > 200. && bounds.height() > 80.,
        "small {bounds:?}"
    );
    ui.paint()?;
    Ok(())
}

fn mounted() -> (Runtime, Workload, Producer, WidgetId) {
    let mut ui = crate::noto_runtime();
    let (workload, producer) = Workload::new(&ui, false).unwrap();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).unwrap())
        .unwrap();
    let root = ui.mount_tree(workload.element().unwrap()).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    (ui, workload, producer, root)
}
fn measure(ui: &Runtime) {
    ui.set_profiling(true).unwrap();
    ui.clear_profile().unwrap();
}
fn calls(ui: &Runtime, operation: ProfileOperation) -> u64 {
    ui.profile()
        .stats
        .iter()
        .filter(|row| row.operation == operation)
        .map(|row| row.calls)
        .sum()
}
fn property(ui: &Runtime, key: &str, name: &str) -> InspectValue {
    ui.inspect()
        .components
        .iter()
        .find(|item| item.key == key)
        .unwrap()
        .details
        .properties[name]
        .clone()
}
fn check_static(ui: &Runtime) {
    let profile = ui.profile();
    assert_eq!(profile.dropped_scopes, 0);
    for row in &profile.stats {
        assert!(
            !row.key.starts_with("static-"),
            "unexpected static work: {row:?}"
        );
        assert!(
            !matches!(
                row.operation,
                ProfileOperation::Reconcile
                    | ProfileOperation::Layout
                    | ProfileOperation::Measure
                    | ProfileOperation::Arrange
                    | ProfileOperation::Text
            ),
            "unexpected layout/text work: {row:?}"
        );
        if matches!(
            row.operation,
            ProfileOperation::Update | ProfileOperation::Paint
        ) {
            assert!(
                matches!(row.key.as_str(), "live-trace" | "live-meter"),
                "unexpected callback: {row:?}"
            );
        }
    }
}
#[test]
fn trace_keeps_isolated_readings_without_joining_across_gaps()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    let (workload, _producer) = Workload::new(&ui, false)?;
    ui.set_viewport(Viewport::new(120., 60., 1.)?)?;
    let mut trace = LiveVisual::new(
        workload.running.read_only(),
        VisualKind::Trace(workload.trace),
    );
    trace.samples = vec![(0.5, false), (-0.5, true)];
    ui.mount_tree(trace.key("trace"))?;
    ui.flush(Duration::ZERO)?;
    let scene = ui.paint()?;
    assert_eq!(scene.vectors().len(), 1);
    let frame = pert_ui::cpu::CpuRenderer::new().render(&scene)?;
    let pixel = |x, y| {
        let at = (y * 120 + x) * 4;
        &frame.pixels()[at..at + 4]
    };
    assert_ne!(pixel(0usize, 15usize), pixel(0, 0));
    assert_ne!(pixel(119, 45), pixel(0, 0));
    assert_eq!(pixel(60, 30), pixel(0, 0));
    Ok(())
}

#[test]
fn three_hundred_live_frames_reuse_static_controls_axes_layout_and_text() {
    let (mut ui, workload, mut producer, _) = mounted();
    let controls = ui
        .inspect()
        .components
        .into_iter()
        .filter(|item| item.key.starts_with("static-") && item.key.len() == 11)
        .count();
    assert_eq!(controls, CONTROL_COUNT);
    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    measure(&ui);
    for frame in 1..=300u32 {
        let deadline = ui.next_deadline().unwrap();
        assert_eq!(deadline, INTERVAL * frame);
        producer.advance(deadline);
        let report = ui.flush(deadline).unwrap();
        assert_eq!(report.components_updated, 2, "frame {frame}");
        ui.paint().unwrap();
    }
    check_static(&ui);
    assert_eq!(calls(&ui, ProfileOperation::Update), 600);
    assert_eq!(calls(&ui, ProfileOperation::Paint), 600);
    assert_eq!(calls(&ui, ProfileOperation::Compose), 300);
    assert_eq!(
        paint_counts(&ui.profile()),
        "Paint calls   ·   Trace 300   ·   Meter 300   ·   Checkboxes 0"
    );
    let sources = ui.inspect().sources;
    assert_eq!(sources.len(), 2);
    assert!(sources.iter().all(|source| source.dropped_total == 0));
    assert_eq!(
        property(&ui, "live-trace", "freshness"),
        InspectValue::Text("Some(Fresh)".into())
    );
}
#[test]
fn a_frame_without_new_items_updates_and_paints_nothing() {
    let (mut ui, workload, mut producer, _) = mounted();
    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    producer.advance(INTERVAL);
    settle(&mut ui, INTERVAL).unwrap();
    measure(&ui);
    let deadline = ui.next_deadline().unwrap();
    assert_eq!(ui.flush(deadline).unwrap().components_updated, 0);
    assert!(!ui.needs_paint());
    assert_eq!(calls(&ui, ProfileOperation::Update), 0);
    assert_eq!(ui.next_deadline(), Some(deadline + INTERVAL));
}
#[test]
fn changing_one_checkbox_during_live_updates_only_its_binding() {
    let (mut ui, workload, _producer, _) = mounted();
    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    measure(&ui);
    workload.controls[0].set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    let updated: Vec<_> = ui
        .profile()
        .stats
        .into_iter()
        .filter(|row| row.operation == ProfileOperation::Update)
        .map(|row| row.key)
        .collect();
    assert_eq!(updated, ["static-0000"]);
    assert_eq!(
        paint_counts(&ui.profile()),
        "Paint calls   ·   Trace 0   ·   Meter 0   ·   Checkboxes 1"
    );
    assert_eq!(calls(&ui, ProfileOperation::Layout), 0);
    assert_eq!(calls(&ui, ProfileOperation::Text), 0);
    assert_eq!(calls(&ui, ProfileOperation::Paint), 1);
    assert_eq!(
        property(&ui, "static-0000", "checked"),
        InspectValue::Bool(true)
    );
    assert!(ui.next_deadline().is_some());
}
#[test]
fn hiding_discards_the_unseen_backlog_and_unmount_releases_subscriptions() {
    let (mut ui, workload, mut producer, root) = mounted();
    workload.running.set(true).unwrap();
    producer.advance(INTERVAL);
    settle(&mut ui, INTERVAL).unwrap();
    let before = property(&ui, "live-trace", "updates");
    workload.shown.set(false).unwrap();
    settle(&mut ui, INTERVAL).unwrap();
    assert_eq!(ui.next_deadline(), None);
    measure(&ui);
    // Hidden: the producer runs on, the ring fills, nothing is drained.
    producer.advance(Duration::from_secs(30));
    assert_eq!(
        ui.flush(Duration::from_secs(30))
            .unwrap()
            .components_updated,
        0
    );
    assert!(!ui.needs_paint());
    assert_eq!(property(&ui, "live-trace", "updates"), before);
    assert_eq!(calls(&ui, ProfileOperation::Update), 0);
    // Shown: the backlog is discarded, then current items arrive.
    workload.shown.set(true).unwrap();
    settle(&mut ui, Duration::from_secs(30)).unwrap();
    producer.advance(Duration::from_secs(30) + INTERVAL);
    settle(&mut ui, Duration::from_secs(30) + INTERVAL).unwrap();
    let InspectValue::Number(seconds) = property(&ui, "live-trace", "latest_seconds") else {
        panic!("latest_seconds");
    };
    assert!((seconds - 30.0).abs() < 0.05, "{seconds}");
    // Both rings overflowed while nothing watched them, which is what a
    // suspended source is: the producer kept publishing into a full ring.
    assert!(
        ui.inspect()
            .sources
            .iter()
            .all(|source| source.dropped_total > 0)
    );
    assert!(ui.next_deadline().unwrap() > Duration::from_secs(30));
    ui.unmount(&root).unwrap();
    workload.running.set(false).unwrap();
    workload.controls[0].set(true).unwrap();
    assert_eq!(
        ui.flush(Duration::from_secs(60))
            .unwrap()
            .components_updated,
        0
    );
    assert_eq!(ui.next_deadline(), None);
    assert!(ui.inspect().components.is_empty());
}
/// Peak-hold moved out of the library when the scalar bridge was removed, so
/// the meter's own fold needs its own coverage. Each assertion here was
/// checked against a mutation of the fold: folding the whole retained window
/// again on every read, keeping the newest level instead of the largest
/// unfolded one, and assigning a value when a drain delivered nothing.
#[test]
fn the_meter_folds_every_unfolded_level_and_holds_when_nothing_arrives() {
    let (mut ui, workload, mut producer, _root) = mounted();
    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();

    let level_of = |level: u64| f64::from(synthetic(level * SAMPLE_COUNT as u64).0);
    let newest = |producer: &Producer| (producer.published - 1) / SAMPLE_COUNT as u64;
    let read = |ui: &Runtime| match property(ui, "live-meter", "level") {
        InspectValue::Number(level) => level,
        other => panic!("level: {other:?}"),
    };

    // Step past the signal's maximum one frame at a time, so the ring never
    // overflows and the window ends up holding consecutive falling levels
    // that the meter has already folded. A ring that overflowed would keep
    // its oldest items instead, which is a different and useless fixture.
    let mut now = Duration::ZERO;
    while now < Duration::from_millis(2_500) {
        now += INTERVAL;
        producer.advance(now);
        settle(&mut ui, now).unwrap();
    }
    let filled = newest(&producer);
    assert!(
        level_of(filled + 1 - LEVEL_COUNT as u64) > level_of(filled),
        "the retained window must be falling for this fixture to mean anything"
    );

    // One new level, smaller than every level already in the window: the
    // meter takes exactly it. Folding the window again would read higher.
    now += INTERVAL;
    producer.advance(now);
    let after = newest(&producer);
    assert_eq!(after, filled + 1, "one level per frame");
    settle(&mut ui, now).unwrap();
    let level = read(&ui);
    assert!((level - level_of(after)).abs() < 1e-6, "{level}");
    assert!(
        level_of(after + 1 - LEVEL_COUNT as u64) > level + 1e-6,
        "the window still holds larger levels this fold must not take again"
    );

    // A drain that finds nothing evaluates nobody and changes nothing.
    now += INTERVAL;
    assert_eq!(ui.flush(now).unwrap().components_updated, 0);
    assert!((read(&ui) - level).abs() < f64::EPSILON);

    // Several levels in one drain: every one of them is folded, so while the
    // signal falls the oldest of the batch wins. Keeping only the newest,
    // which is all a latest-value source would give, would read lower.
    let before = newest(&producer);
    for _ in 0..3 {
        now += INTERVAL;
    }
    producer.advance(now);
    let after = newest(&producer);
    assert!(after - before >= 2, "a batch of levels: {before}..={after}");
    settle(&mut ui, now).unwrap();
    let folded = read(&ui);
    let expected = (before + 1..=after).map(level_of).fold(f64::MIN, f64::max);
    assert!((folded - expected).abs() < 1e-6, "{folded} vs {expected}");
    assert!(
        folded > level_of(after) + 1e-6,
        "the newest level alone would be lower than the fold"
    );

    // Stopping and starting again evaluates the meter with nothing to fold,
    // because the subscription lapsed and resuming cleared the window. It
    // must hold its last value rather than fall back to an invented one.
    workload.running.set(false).unwrap();
    for _ in 0..4 {
        now += INTERVAL;
        ui.flush(now).unwrap();
    }
    workload.running.set(true).unwrap();
    for _ in 0..4 {
        now += INTERVAL;
        ui.flush(now).unwrap();
    }
    assert!(
        (read(&ui) - folded).abs() < f64::EPSILON,
        "the meter holds across a stop and start that delivered nothing"
    );
}

#[test]
fn late_deadlines_skip_frames_and_stopping_has_no_thirty_second_work() {
    let (mut ui, workload, mut producer, _) = mounted();
    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    measure(&ui);
    producer.advance(Duration::from_secs(30));
    assert_eq!(
        ui.flush(Duration::from_secs(30))
            .unwrap()
            .components_updated,
        2
    );
    ui.paint().unwrap();
    // One late drain delivers the ring's tail, not thirty seconds of frames.
    assert_eq!(calls(&ui, ProfileOperation::Update), 2);
    assert_eq!(ui.next_deadline(), Some(Duration::from_secs(30) + INTERVAL));
    check_static(&ui);
    workload.running.set(false).unwrap();
    settle(&mut ui, Duration::from_secs(30)).unwrap();
    measure(&ui);
    assert_eq!(ui.next_deadline(), None);
    producer.advance(Duration::from_secs(60));
    assert_eq!(
        ui.flush(Duration::from_secs(60))
            .unwrap()
            .components_updated,
        0
    );
    assert!(!ui.needs_paint());
    assert_eq!(calls(&ui, ProfileOperation::Update), 0);
    assert_eq!(calls(&ui, ProfileOperation::Compose), 0);
}
#[test]
fn scrolling_dense_controls_preserves_live_geometry() {
    let (mut ui, workload, _producer, root) = mounted();
    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    let scroll = ui.find_descendant(&root, "static-scroll").unwrap().unwrap();
    let trace = ui.find_descendant(&root, "live-trace").unwrap().unwrap();
    let before = ui.bounds(&trace).unwrap();
    ui.focus(&scroll).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    measure(&ui);
    for _ in 0..3 {
        ui.key_input(KeyCode::PageDown, KeyAction::Press).unwrap();
        ui.key_input(KeyCode::PageDown, KeyAction::Release).unwrap();
        settle(&mut ui, Duration::ZERO).unwrap();
    }
    assert_eq!(calls(&ui, ProfileOperation::Text), 0);
    assert!(
        ui.profile()
            .stats
            .iter()
            .filter(|row| row.operation == ProfileOperation::Arrange)
            .all(|row| !row.key.starts_with("static-0"))
    );
    assert_eq!(ui.bounds(&trace).unwrap(), before);
    assert_ne!(
        property(&ui, "static-scroll", "scroll_y"),
        InspectValue::Number(0.0)
    );
    assert!(ui.next_deadline().is_some());
}
#[test]
fn a_producer_that_stops_leaves_no_deadline_behind() {
    let mut ui = crate::noto_runtime();
    let (workload, mut producer) = Workload::new(&ui, true).unwrap();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(workload.element().unwrap()).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    producer.advance(Duration::from_secs(4));
    settle(&mut ui, Duration::from_secs(4)).unwrap();
    assert!(ui.next_deadline().is_some());
    // The smoke's producer thread drops its endpoints after five seconds;
    // the sources observe the disconnection once and stop scheduling.
    drop(producer);
    settle(&mut ui, Duration::from_secs(5)).unwrap();
    assert_eq!(
        property(&ui, "live-meter", "freshness"),
        InspectValue::Text("Some(Unavailable)".into())
    );
    assert_eq!(ui.next_deadline(), None);
    assert!(!ui.needs_paint());
}

fn queued(ui: &Runtime) -> u64 {
    ui.inspect()
        .sources
        .iter()
        .map(|source| source.fill + source.dropped_total)
        .sum()
}

#[test]
fn the_producer_thread_publishes_only_while_a_run_toggle_is_on() {
    let mut ui = crate::noto_runtime();
    let thread = ProducerHandle::default();
    let (workload, producer) = Workload::with_thread(&ui, false, thread.clone()).unwrap();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0).unwrap())
        .unwrap();
    ui.mount_tree(workload.element().unwrap()).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    workload.spawn(producer, None).unwrap();
    // Parked: a stopped page publishes nothing, however long it waits.
    std::thread::sleep(Duration::from_millis(100));
    assert!(!workload.control.running());
    assert_eq!(queued(&ui), 0, "a stopped page published");

    workload.running.set(true).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    assert!(workload.control.running());
    let start = Instant::now();
    while queued(&ui) == 0 {
        assert!(start.elapsed() < Duration::from_secs(10), "never published");
        std::thread::sleep(Duration::from_millis(5));
    }

    workload.running.set(false).unwrap();
    settle(&mut ui, Duration::ZERO).unwrap();
    assert!(!workload.control.running());
    assert_eq!(thread.join().unwrap(), Some(ProducerEnd::Stopped));
    assert_eq!(thread.join().unwrap(), None, "joined once");
}

#[test]
fn the_producer_stops_at_a_closed_endpoint_on_its_thread_and_when_driven() {
    let ui = crate::noto_runtime();
    let thread = ProducerHandle::default();
    let (workload, producer) = Workload::with_thread(&ui, true, thread.clone()).unwrap();
    let (driven_workload, mut driven) = Workload::new(&ui, false).unwrap();
    // Dropping the runtime and the workloads drops the consumers. Nothing
    // is mounted, so no gate ran and the thread is told to run by hand.
    workload.control.visuals.store(true, Ordering::Release);
    workload.spawn(producer, None).unwrap();
    drop(ui);
    drop(workload);
    drop(driven_workload);
    assert_eq!(
        driven.advance(Duration::from_secs(1)),
        Some(PublishOutcome::Closed)
    );
    assert_eq!(
        driven.advance(Duration::from_secs(2)),
        Some(PublishOutcome::Closed),
        "later calls publish nothing"
    );
    let start = Instant::now();
    while thread.0.borrow().as_ref().is_some_and(|thread| {
        thread
            .handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished())
    }) {
        assert!(start.elapsed() < Duration::from_secs(10), "never ended");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        thread.join().unwrap(),
        Some(ProducerEnd::Endpoint(PublishOutcome::Closed))
    );
}

#[test]
fn every_look_rests_until_run_and_then_draws_the_same_readings()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    let (workload, mut producer) = Workload::new(&ui, false)?;
    ui.set_viewport(Viewport::new(480., 2500., 1.)?)?;
    let root = ui.mount_tree(workload.widgets_element(&ui)?)?;
    settle(&mut ui, Duration::ZERO)?;
    assert_eq!(ui.next_deadline(), None, "stopped looks schedule nothing");
    let looks = ui.find_descendant(&root, "wave-looks")?.ok_or("looks")?;
    let view = ui.bounds(&looks)?.ok_or("bounds")?;
    assert!(view.x() + view.width() <= 480., "{view:?} fits the window");
    let colors =
        |ui: &Runtime, scene: &DisplayList| -> Result<Vec<Vec<u8>>, Box<dyn std::error::Error>> {
            let image = pert_ui::cpu::CpuRenderer::new().render(scene)?;
            ["ember", "bars", "ring"]
                .into_iter()
                .map(|key| {
                    let look = ui.find_descendant(&looks, key)?.ok_or(key)?;
                    let wave = ui.find_descendant(&look, "wave")?.ok_or(key)?;
                    let [x, y, w, h] = ui.bounds(&wave)?.ok_or(key)?.values().map(|v| v as usize);
                    Ok((y..y + h)
                        .flat_map(|row| {
                            let at = (row * image.width() as usize + x) * 4;
                            image.pixels()[at..at + w * 4].to_vec()
                        })
                        .collect())
                })
                .collect()
        };
    let scene = ui.paint()?;
    let rest = colors(&ui, &scene)?;
    workload.widgets_running.set(true)?;
    settle(&mut ui, Duration::ZERO)?;
    producer.advance(INTERVAL);
    settle(&mut ui, INTERVAL)?;
    let scene = ui.paint()?;
    let running = colors(&ui, &scene)?;
    for (rest, running) in rest.iter().zip(&running) {
        assert_ne!(rest, running);
    }
    assert!(ui.validation_report().issues.is_empty());
    Ok(())
}
