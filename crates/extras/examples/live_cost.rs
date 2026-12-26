//! Measures what live widgets and plot inspection cost.
//!
//! Run in release: `cargo run --release -p pert-ui-extras --features plot
//! --example live_cost`. The first part publishes a new window of 512 samples
//! for every frame and reports the median time to record and to render it on
//! the CPU, less that of the same frame without the widget. The second part
//! compares a plot of eight dense series with one of eight short ones.
use pert_ui::{cpu::CpuRenderer, live::*, parameter::*, prelude::*, *};
use pert_ui_extras::{Gauge, GaugeStyle, plot::*};
use std::{
    hint::black_box,
    time::{Duration, Instant},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const SAMPLES: usize = 512;
const FRAMES: u64 = 61;
const SIZE: [f32; 2] = [888.0, 192.0];

fn median(mut times: Vec<Duration>) -> f64 {
    times.sort();
    times[times.len() / 2].as_secs_f64() * 1000.0
}

/// Median milliseconds to record and to render one frame.
fn frames(
    scale: f64,
    widget: impl FnOnce(SeriesSource<f32>, ParameterSpec<f32>) -> Option<Element>,
) -> Result<[f64; 2]> {
    let mut ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::new(SIZE[0], SIZE[1], scale)?)?;
    let config = SeriesConfig::new(Capacity::new(SAMPLES)?);
    let (mut output, input) = series_bridge::<f32>(config);
    let source = ui.series_source(input, Delivery::Polled);
    let signal = ParameterSpec::new("Signal", -1.0, 1.0, 0.0)?;
    // Held here, since a frame without a widget drops its source.
    let content = widget(source.clone(), signal);
    let drained = content.is_some();
    ui.mount_tree(content.unwrap_or_else(|| Element::spacer("nothing")))?;
    // The first update subscribes, and the runtime then starts the source.
    while ui.next_deadline() == Some(Duration::ZERO) {
        ui.flush(Duration::ZERO)?;
    }
    let mut renderer = CpuRenderer::new();
    let (mut recorded, mut rendered) = (Vec::new(), Vec::new());
    for frame in 1..=FRAMES {
        for index in 0..SAMPLES as u64 {
            let phase = (frame * 7 + index) as f32 / 40.0;
            let time = Timestamp::new(frame * SAMPLES as u64 + index);
            let outcome = output.publish(phase.sin() * 0.8, time);
            // The ring holds one window, so it takes a new one only after the
            // frame before has read the last.
            if drained && outcome != PublishOutcome::Accepted {
                return Err(format!("frame {frame} got no new window: {outcome:?}").into());
            }
        }
        let start = Instant::now();
        // Past the next drain, which follows the last by a 60 Hz frame.
        ui.flush(Duration::from_millis(17 * frame))?;
        let scene = ui.paint()?;
        recorded.push(start.elapsed());
        let start = Instant::now();
        black_box(renderer.render_opaque(&scene)?);
        rendered.push(start.elapsed());
    }
    Ok([median(recorded), median(rendered)])
}

fn live(scale: f64) -> Result {
    let colors = ScaleGradient::new([
        (NormalizedValue::MIN, ColorRole::Secondary),
        (NormalizedValue::MAX, ColorRole::Success),
    ])?;
    let zero = NormalizedValue::try_from(0.5)?;
    let wide = Length::from(3);
    let colors = &colors;
    let without = frames(scale, |_, _| None)?;
    let report = |name: &str, times: [f64; 2]| {
        let [record, render] = [times[0] - without[0], times[1] - without[1]];
        println!("scale {scale}: {name}: record {record:.2} ms, render {render:.2} ms");
    };
    let trace = |name, look: &dyn Fn(Trace) -> Trace| -> Result {
        let widget = |source, signal| Some(look(Trace::new(source, signal)).key("trace"));
        report(name, frames(scale, widget)?);
        Ok(())
    };
    trace("trace", &|trace| trace)?;
    trace("trace, gradient", &|trace| trace.gradient(colors.clone()))?;
    trace("trace, line", &|trace| trace.line_width(wide))?;
    trace("trace, line and fill", &|trace| {
        trace.line_width(wide).fill(zero)
    })?;
    trace("trace, line, fill and gradient", &|trace| {
        trace.line_width(wide).fill(zero).gradient(colors.clone())
    })?;
    for gradient in [false, true] {
        let colors = gradient.then(|| colors.clone());
        let name = if gradient { "dial, gradient" } else { "dial" };
        let widget = |source, signal| {
            let gauge = Gauge::new(source, signal).style(GaugeStyle::Dial);
            Some(gauge.gradient(colors).key("dial"))
        };
        report(name, frames(scale, widget)?);
    }
    Ok(())
}

/// Plots measure their labels, so these need a font.
fn fonts() -> Result<FontSource> {
    Ok(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?)
}

/// Median milliseconds of the first inspection of new data, a repeated one, a
/// flush after a cursor change and a content search.
fn plot(samples: u32) -> Result<[f64; 4]> {
    let axis = PlotAxis::linear(0.0, f64::from(samples))?;
    let data = || {
        PlotData::new((0..8).map(|series| {
            let line = (0..samples).map(|i| (f64::from(i), f64::from(i * series % 97)));
            PlotSeries::line(PlotSeriesId::new(), line).unwrap()
        }))
    };
    let mut ui = Runtime::with_fonts(fonts()?);
    ui.set_viewport(Viewport::new(800.0, 400.0, 1.0)?)?;
    let link = PlotLink::new(&ui, axis);
    let source = ui.signal(data()?);
    ui.mount_tree(
        Plot::bound(&link, PlotAxis::linear(0.0, 100.0)?, source.read_only()).key("plot"),
    )?;
    let mut times: [Vec<Duration>; 4] = std::array::from_fn(|_| Vec::new());
    for round in 0..21 {
        source.set(data()?)?;
        ui.flush(Duration::from_millis(round))?;
        let mut timed = |index: usize, start: Instant| times[index].push(start.elapsed());
        let start = Instant::now();
        black_box(ui.inspect());
        timed(0, start);
        let start = Instant::now();
        black_box(ui.inspect());
        timed(1, start);
        link.set_cursor(Some(f64::from(samples) * (round as f64 + 1.0) / 40.0))?;
        let start = Instant::now();
        ui.flush(Duration::from_millis(round))?;
        timed(2, start);
        let start = Instant::now();
        black_box(ui.content_search(ContentQuery::new("absent")?).step(&ui)?);
        timed(3, start);
    }
    Ok(times.map(median))
}

fn main() -> Result {
    for scale in [1.0, 2.0] {
        live(scale)?;
    }
    for samples in [2, 100_000] {
        let [first, again, cursor, search] = plot(samples)?;
        println!(
            "plot, 8 series of {samples}: first inspection {first:.3} ms, repeated {again:.3} ms, \
             cursor update {cursor:.3} ms, content search {search:.3} ms"
        );
    }
    Ok(())
}
