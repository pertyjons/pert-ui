//! The headless cost of continuous zooming and panning in a `ZoomView`.
use super::card;
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::{ProfileOperation, ProfileSnapshot};
use std::{
    io::Write,
    time::{Duration, Instant},
};

/// Measures what continuous zooming and panning cost on a canvas of cards.
///
/// Sixty-four cards of four controls each sit in a 960×640 window at scale 1.
/// A continuous zoom is modeled as one wheel step of ten logical pixels per
/// 60 Hz frame at the window's center with the primary modifier held, each one
/// flush and paint: from 100% up to 800%, back, and down to 12.5%. After each
/// gesture the runtime's clock passes the rest interval and the one flush that
/// prepares the content again at its final scale is timed separately. Pans of
/// ten pixels are measured the same way for comparison. Times are headless CPU
/// observations of update, layout, text preparation, painting and composition,
/// not GPU or OS event-loop measurements.
pub(crate) fn zoom_benchmark() -> Result<(), Box<dyn std::error::Error>> {
    const COLUMNS: usize = 8;
    const ROWS: usize = 8;
    const STEP: f32 = 10.0;
    const FRAME: Duration = Duration::from_micros(16_667);
    const REST: Duration = Duration::from_millis(500);
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(960.0, 640.0, 1.0)?)?;
    let status = ui.signal(String::new());
    let mut cards = Vec::new();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let index = row * COLUMNS + column;
            let origin = Point::new(40.0 + 280.0 * column as f32, 40.0 + 200.0 * row as f32)?;
            let title = format!("Module {index}");
            cards.push((origin, card(&ui, &format!("card-{index}"), &title, &status)));
        }
    }
    let root = ui.mount_tree(Element::new("canvas", ZoomView::new(cards)))?;
    let mut now = Duration::ZERO;
    ui.flush(now)?;
    ui.paint()?;
    let primary = KeyCode::primary();
    let center = Point::new(480.0, 320.0)?;
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "Headless zoom workload: {} cards, {} components, 960×640 at scale 1, one step per 60 Hz frame.",
        COLUMNS * ROWS,
        ui.inspect().components.len()
    )?;
    let summary = |times: &[f64]| {
        let mut sorted = times.to_vec();
        sorted.sort_by(f64::total_cmp);
        let at = |fraction: f64| sorted[((sorted.len() - 1) as f64 * fraction).round() as usize];
        format!(
            "mean {:.2} ms, median {:.2}, p95 {:.2}, max {:.2}",
            times.iter().sum::<f64>() / times.len() as f64,
            at(0.5),
            at(0.95),
            at(1.0)
        )
    };
    let calls = |profile: &ProfileSnapshot, operation: ProfileOperation| -> u64 {
        profile
            .stats
            .iter()
            .filter(|row| row.operation == operation)
            .map(|row| row.calls)
            .sum()
    };
    let mut phase = |ui: &mut Runtime,
                     now: &mut Duration,
                     name: &str,
                     steps: usize,
                     zoom: bool,
                     delta: Point|
     -> Result<(), Box<dyn std::error::Error>> {
        if zoom {
            ui.key_input(primary, KeyAction::Press)?;
        }
        ui.set_profiling(true)?;
        ui.clear_profile()?;
        let mut times = Vec::with_capacity(steps);
        for _ in 0..steps {
            *now += FRAME;
            let started = Instant::now();
            ui.flush(*now)?;
            ui.pointer_input(PointerEvent::new(center, PointerKind::Scroll(delta)))?;
            ui.flush(*now)?;
            ui.paint()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let profile = ui.profile();
        if zoom {
            ui.key_input(primary, KeyAction::Release)?;
        }
        // The gesture rests; the next flush after the rest interval prepares
        // whatever it stretched.
        ui.clear_profile()?;
        *now += REST;
        let started = Instant::now();
        ui.flush(*now)?;
        ui.paint()?;
        let settled = started.elapsed().as_secs_f64() * 1000.0;
        let rest = ui.profile();
        ui.set_profiling(false)?;
        if ui.next_deadline().is_some() {
            return Err(format!("{name}: work remained scheduled after the rest").into());
        }
        let scale = ui
            .inspect()
            .components
            .iter()
            .find(|item| item.key == "canvas")
            .and_then(|item| match item.details.properties.get("view_scale") {
                Some(InspectValue::Number(value)) => Some(*value),
                _ => None,
            })
            .unwrap_or(f64::NAN);
        writeln!(
            out,
            "{name}: {steps} steps to {:.1}%. Per step: {}; on average {:.0} updates and {:.0} text-service calls. Rest: {settled:.2} ms, {} updates, {} text-service calls.",
            scale * 100.0,
            summary(&times),
            calls(&profile, ProfileOperation::Update) as f64 / steps as f64,
            calls(&profile, ProfileOperation::Text) as f64 / steps as f64,
            calls(&rest, ProfileOperation::Update),
            calls(&rest, ProfileOperation::Text),
        )?;
        Ok(())
    };
    phase(&mut ui, &mut now, "Pan", 60, false, Point::new(STEP, STEP)?)?;
    phase(
        &mut ui,
        &mut now,
        "Pan back",
        60,
        false,
        Point::new(-STEP, -STEP)?,
    )?;
    phase(
        &mut ui,
        &mut now,
        "Zoom in",
        60,
        true,
        Point::new(0.0, -STEP)?,
    )?;
    phase(
        &mut ui,
        &mut now,
        "Zoom out",
        60,
        true,
        Point::new(0.0, STEP)?,
    )?;
    phase(
        &mut ui,
        &mut now,
        "Zoom out further",
        60,
        true,
        Point::new(0.0, STEP)?,
    )?;
    ui.unmount(&root)?;
    Ok(())
}
