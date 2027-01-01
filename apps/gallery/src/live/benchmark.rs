//! The headless measurement of the static/live workload behind `--live-benchmark`.
use super::{CONTROL_COUNT, Workload, is_static_control, settle};
use pert_ui::component::*;
use pert_ui::host::HostIntegration;
use pert_ui::{ProfileOperation, ProfileSnapshot, ProfileStats};
use std::{io::Write, time::Duration};

/// The profile's calls and times by operation, as a table.
fn profile_report(profile: &ProfileSnapshot) -> String {
    let mut report = String::from("Operation            Calls    Total ms     Self ms\n");
    for operation in [
        ProfileOperation::Update,
        ProfileOperation::Reconcile,
        ProfileOperation::Layout,
        ProfileOperation::Measure,
        ProfileOperation::Arrange,
        ProfileOperation::Text,
        ProfileOperation::Paint,
        ProfileOperation::Compose,
        ProfileOperation::Flush,
    ] {
        let mut calls = 0;
        let mut total = Duration::ZERO;
        let mut own = Duration::ZERO;
        for row in profile
            .stats
            .iter()
            .filter(|row| row.operation == operation)
        {
            calls += row.calls;
            total += row.total;
            own += row.self_time;
        }
        report.push_str(&format!(
            "{:<20} {calls:>5} {:>11.3} {:>11.3}\n",
            format!("{operation:?}"),
            total.as_secs_f64() * 1000.0,
            own.as_secs_f64() * 1000.0
        ));
    }
    report.push_str(&format!(
        "Omitted scopes: {}; evicted recent samples: {}\n",
        profile.dropped_scopes, profile.dropped_samples
    ));
    report
}

/// Whether `command` covers no pixels.
fn draws_nothing(command: &DrawCommand) -> bool {
    match command {
        DrawCommand::FillRect { rect, .. } | DrawCommand::DrawMask { rect, .. } => rect.is_empty(),
        DrawCommand::DrawShape {
            geometry: pert_ui::ShapeGeometry::Rect { rect, .. },
            clip,
            ..
        } => rect.is_empty() || clip.is_some_and(|clip| rect.intersection(clip).is_empty()),
        _ => false,
    }
}

/// Whether `row` records work that new readings must not cause: any layout or
/// text, and an update or paint of another component than the live visuals.
fn touches_static_part(row: &ProfileStats) -> bool {
    match row.operation {
        ProfileOperation::Reconcile
        | ProfileOperation::Layout
        | ProfileOperation::Measure
        | ProfileOperation::Arrange
        | ProfileOperation::Text => true,
        ProfileOperation::Update | ProfileOperation::Paint => {
            !matches!(row.key.as_str(), "live-trace" | "live-meter")
        }
        _ => false,
    }
}

/// Measures 300 frames of the workload, checks that they leave the static part
/// alone, and then checks that the stopped workload stays idle.
pub(crate) fn benchmark() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    let (workload, mut producer) = Workload::new(&ui, false)?;
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0)?)?;
    let root = ui.mount_tree(workload.element()?)?;
    settle(&mut ui, Duration::ZERO)?;
    workload.running.set(true)?;
    settle(&mut ui, Duration::ZERO)?;
    ui.set_profiling(true)?;
    ui.clear_profile()?;
    let mut scene = None;
    for _ in 0..300 {
        let deadline = ui.next_deadline().ok_or("live workload stopped early")?;
        // The producer is driven from here, one frame of items per deadline,
        // so the counts below are assertions rather than timing observations.
        producer.advance(deadline);
        ui.flush(deadline)?;
        scene = Some(ui.paint()?);
    }
    let snapshot = ui.profile();
    let scene = scene.ok_or("no frame was composed")?;
    // Composition drops what a clip removes, so a scrolled-out control costs no
    // command and no coverage entry. A command with no pixels would mean that
    // the scene had grown with the mounted count again.
    if scene.commands().iter().any(draws_nothing) {
        return Err("composition recorded a command that draws nothing".into());
    }
    let on_screen = ui
        .inspect()
        .components
        .iter()
        .filter(|item| {
            is_static_control(&item.key)
                && item.visible
                && item
                    .details
                    .validation
                    .clip
                    .is_some_and(|[_, _, w, h]| w > 0.0 && h > 0.0)
        })
        .count();
    if snapshot.dropped_scopes != 0 || snapshot.stats.iter().any(touches_static_part) {
        return Err("static/live isolation check failed".into());
    }
    let sources = ui.inspect().sources;
    writeln!(
        std::io::stdout().lock(),
        "Headless synthetic workload: {CONTROL_COUNT} mounted checkboxes, {on_screen} intersect the viewport; 300 scheduled frames.\nComposed scene: {} commands and {} coverage masks.\nSources: {} items dropped, {} rejected across {} bridges.\n{}Inclusive durations overlap; Paint measures CPU drawing/geometry recording, not GPU execution.",
        scene.len(),
        scene.masks().len(),
        sources
            .iter()
            .map(|source| source.dropped_total)
            .sum::<u64>(),
        sources
            .iter()
            .map(|source| source.rejected_total)
            .sum::<u64>(),
        sources.len(),
        profile_report(&snapshot)
    )?;
    workload.running.set(false)?;
    let stopped_at = ui.now();
    settle(&mut ui, stopped_at)?;
    if ui.next_deadline().is_some() || ui.needs_paint() {
        return Err("stopped workload did not settle".into());
    }
    ui.clear_profile()?;
    let started = std::time::Instant::now();
    std::thread::sleep(Duration::from_secs(30));
    if !ui.profile().stats.is_empty() || ui.next_deadline().is_some() || ui.needs_paint() {
        return Err("idle workload changed".into());
    }
    writeln!(
        std::io::stdout().lock(),
        "Headless idle: {:.3} real seconds; no runtime calls, deadlines or damage. Native event-loop/GPU evidence is separate.",
        started.elapsed().as_secs_f64()
    )?;
    ui.unmount(&root)?;
    drop(producer);
    Ok(())
}
