//! Matched headless line recording. See README for the measurement boundary.
use pert_ui::{DisplayList, Viewport, component::*, prelude::*};
use pert_ui_extras::plot::*;
use std::hint::black_box;

#[path = "../../../examples/plot-records/src/dense/vertices.rs"]
mod reference;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const SCALE: f64 = 1.25;
const REACH: f64 = 6. + 1. / SCALE;
const N: usize = 60;

struct Hand {
    link: PlotLink,
    window: PlotAxis,
    cursor: Option<f64>,
    line: PlotSeries,
}

impl Component for Hand {
    fn update(&mut self, cx: &mut UpdateContext) -> std::result::Result<(), RuntimeError> {
        self.window = cx.read_paint(&self.link.window())?;
        self.cursor = cx.read_paint(&self.link.cursor())?;
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> std::result::Result<(), DrawError> {
        let r = Rect::from_size(p.size()).inset(Length::from(52));
        let x = self.window.map(r.width().into())?;
        let y = PlotAxis::linear(-1., 1.)?.map(r.height().into())?;
        p.fill_rect(r, p.color(ColorRole::SurfaceContainer));
        let rule = p.color(ColorRole::Outline);
        for t in y.ticks(42.)? {
            p.fill_line(
                Rect::new(
                    r.x(),
                    r.y() + r.height() - y.pixel(t)? as f32,
                    r.width(),
                    1.,
                )?,
                rule,
            );
        }
        for t in x.ticks(82.)? {
            p.fill_line(
                Rect::new(r.x() + x.pixel(t)? as f32, r.y(), 1., r.height())?,
                rule,
            );
        }
        let ink = p.color(ColorRole::Primary);
        p.with_clip(r, |p| -> std::result::Result<(), DrawError> {
            for run in self.line.reduced_lines(x, p.pixel_scale(), REACH)? {
                let points = reference::vertices(&run, x, y, r, REACH)?;
                if let [at] = points.as_slice() {
                    p.fill_shape(
                        Rect::new(at.x() - 3., at.y() - 3., 6., 6.)?,
                        Shape::rounded(Length::from(3)),
                        ink,
                    )?;
                } else {
                    p.stroke_polyline(&points, StrokeStyle::new(Length::from(2)), ink)?;
                }
            }
            Ok(())
        })?;
        // The probe only visits original samples inside the visible window.
        if let Some(t) = self.cursor {
            let runs = self.line.runs();
            let run = &runs[runs.partition_point(|r| r[r.len() - 1].0 < t)];
            let (time, value) = run[run.partition_point(|v| v.0 < t)];
            assert_eq!(time, t);
            let ink = p.color(ColorRole::OnSurface);
            p.fill_line(
                Rect::new(r.x() + x.pixel(t)? as f32, r.y(), 1., r.height())?,
                ink,
            );
            let rect = Rect::new(r.x(), r.y() + r.height() + 27., r.width(), 25.)?;
            p.with_clip(rect, |p| {
                p.text(&format!("x {t:.3}   Level {value}"), None, TextStyle::Body)?
                    .paint(p, Point::new(rect.x(), rect.y())?, ink)
            })?;
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct SizeReport {
    commands: usize,
    paths: usize,
    elements: usize,
}
fn size(list: &DisplayList) -> SizeReport {
    SizeReport {
        commands: list.commands().len(),
        paths: list.vectors().len(),
        elements: list
            .vectors()
            .iter()
            .map(|v| v.path().elements().len())
            .sum(),
    }
}

#[derive(Default, Clone, Copy)]
struct Sample {
    ns: u128,
    allocations: u64,
    delta: i64,
    peak: u64,
}
fn sample(f: impl FnOnce() -> Result) -> Result<Sample> {
    #[cfg(feature = "allocation-counter")]
    {
        let mut result = Ok(());
        let info = allocation_counter::measure(|| result = f());
        result?;
        Ok(Sample {
            allocations: info.count_total,
            delta: info.bytes_current,
            peak: info.bytes_max,
            ..Sample::default()
        })
    }
    #[cfg(not(feature = "allocation-counter"))]
    {
        let start = std::time::Instant::now();
        f()?;
        Ok(Sample {
            ns: start.elapsed().as_nanos(),
            ..Sample::default()
        })
    }
}

fn report(data: &str, mode: &str, phase: &str, mut rows: [Sample; N], s: SizeReport) {
    rows.sort_unstable_by_key(|r| r.ns);
    let median = rows[N / 2 - 1].ns;
    let tail = rows[N * 95 / 100 - 1].ns;
    rows.sort_unstable_by_key(|r| r.allocations);
    let alloc = rows[N / 2 - 1].allocations;
    let peak = rows.iter().map(|r| r.peak).max().unwrap_or_default();
    let delta = rows.iter().map(|r| r.delta).sum::<i64>() / N as i64;
    println!(
        "{data},{mode},{phase},{median},{tail},{alloc},{delta},{peak},{},{},{}",
        s.commands, s.paths, s.elements
    );
}

fn mount(ui: &mut Runtime, link: &PlotLink, line: &PlotSeries, shared: bool) -> Result {
    let limits = link.limits();
    let panel = if shared {
        Plot::new(link, PlotAxis::linear(-1., 1.)?, [line.clone()])?
            .x_style(PlotAxisStyle::default().ticks(false))
            .y_style(PlotAxisStyle::default().ticks(false))
            .key("line")
    } else {
        Hand {
            link: link.clone(),
            window: limits,
            cursor: None,
            line: line.clone(),
        }
        .key("line")
    };
    let _root = ui.mount_tree(panel)?;
    Ok(())
}

fn scenes(line: &PlotSeries, cursors: [f64; 2], shared: bool) -> Result<Vec<DisplayList>> {
    let mut ui = Runtime::new();
    let link = PlotLink::new(&ui, PlotAxis::log(10., 10000.)?);
    ui.set_viewport(Viewport::new(920., 460., SCALE)?)?;
    mount(&mut ui, &link, line, shared)?;
    let mut scenes = Vec::new();
    for step in 0..7 {
        match step {
            1 => {
                link.set_window(PlotAxis::log(20., 4000.)?)?;
            }
            2 => {
                link.set_window(PlotAxis::log(30., 6000.)?)?;
            }
            3 | 4 => {
                link.set_cursor(Some(cursors[step - 3]))?;
            }
            5 | 6 => {
                link.set_cursor(None)?;
                ui.set_viewport(Viewport::new(
                    if step == 5 { 760. } else { 920. },
                    460.,
                    SCALE,
                )?)?;
            }
            _ => {}
        }
        ui.flush(ui.now())?;
        scenes.push(ui.paint()?);
    }
    Ok(scenes)
}

fn compare(
    data: &str,
    line: &PlotSeries,
    cursors: [f64; 2],
    shared: bool,
) -> Result<Vec<SizeReport>> {
    let limits = PlotAxis::log(10., 10000.)?;
    let windows = [PlotAxis::log(20., 4000.)?, PlotAxis::log(30., 6000.)?];
    let mode = if shared { "plot" } else { "hand" };
    let mut sizes = Vec::new();
    let mut rows = [Sample::default(); N];
    let mut ui = Runtime::new();
    let mut link = PlotLink::new(&ui, limits);
    for row in &mut rows {
        ui = Runtime::new();
        ui.set_viewport(Viewport::new(920., 460., SCALE)?)?;
        link = PlotLink::new(&ui, limits);
        *row = sample(|| {
            mount(&mut ui, &link, line, shared)?;
            ui.flush(ui.now())?;
            drop(black_box(ui.paint()?));
            Ok(())
        })?;
    }
    let full = size(&ui.paint()?);
    sizes.push(full);
    report(data, mode, "cold", rows, full);
    for phase in ["pan", "cursor", "resize", "idle"] {
        if phase == "cursor" {
            assert_eq!(link.window().get()?, windows[1]);
        }
        if phase == "resize" {
            link.set_cursor(None)?;
            ui.flush(ui.now())?;
            ui.paint()?;
        }
        for i in 0..N + 6 {
            let row = sample(|| {
                match phase {
                    "pan" => assert!(link.set_window(windows[i % 2])?),
                    "cursor" => assert!(link.set_cursor(Some(cursors[i % 2]))?),
                    "resize" => {
                        ui.set_viewport(Viewport::new([760., 920.][i % 2], 460., SCALE)?)?
                    }
                    _ => {}
                }
                let flush = ui.flush(ui.now())?;
                if phase == "idle" {
                    assert_eq!(flush.components_updated, 0);
                    assert!(flush.next_deadline.is_none());
                } else {
                    drop(black_box(ui.paint()?));
                }
                Ok(())
            })?;
            if i >= 6 {
                rows[i - 6] = row;
            }
        }
        let shape = if phase == "idle" {
            SizeReport::default()
        } else {
            size(&ui.paint()?)
        };
        sizes.push(shape);
        report(data, mode, phase, rows, shape);
    }
    Ok(sizes)
}

fn main() -> Result {
    println!(
        "data,mode,phase,p50_ns,p95_ns,allocations,net_bytes,peak_bytes,commands,paths,elements"
    );
    for (name, n) in [("sparse", 128), ("dense", 100000), ("broken", 4096)] {
        let point = |i: usize| {
            let u = i as f64 / n as f64;
            (
                10f64.powf(1. + 3. * u * u),
                0.44 * (u * 90.).sin() + 0.12 * (u * 3000.).cos(),
            )
        };
        let id = PlotSeriesId::new();
        let line = if name == "broken" {
            PlotSeries::line_runs(id, (0..n).map(|i| [point(i)]))?
        } else {
            PlotSeries::line(id, (0..n).map(point))?
        }
        .label("Level");
        let cursors = [point(n / 2).0, point(n * 3 / 4).0];
        let x = PlotAxis::log(10., 10000.)?.map(816.)?;
        let mut rows = [Sample::default(); N];
        for row in &mut rows {
            *row = sample(|| {
                drop(black_box(line.reduced_lines(x, SCALE, REACH)?));
                Ok(())
            })?;
        }
        report(name, "both", "reduce", rows, SizeReport::default());
        for (i, (a, b)) in scenes(&line, cursors, false)?
            .into_iter()
            .zip(scenes(&line, cursors, true)?)
            .enumerate()
        {
            assert!(
                a == b,
                "different display lists at {name} step {i}, command mismatch {:?}",
                a.commands()
                    .iter()
                    .zip(b.commands())
                    .position(|(a, b)| a != b)
            );
        }
        let hand = compare(name, &line, cursors, false)?;
        let plot = compare(name, &line, cursors, true)?;
        assert_eq!(hand, plot, "mismatched recording sizes for {name}");
    }
    Ok(())
}
