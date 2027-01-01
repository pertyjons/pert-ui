//! Synthetic static/live workload over the public live-data sources, using
//! only public consumer APIs. A producer thread publishes a repeating
//! synthetic signal on two bridges, a waveform and a level; the visuals
//! subscribe and the runtime drains. Peak-hold is the meter widget's own
//! policy over the items it has not folded yet, not something the bridge
//! does for it. No device, capture library or platform service is involved.
//!
//! The thread publishes only while a Run toggle of one of the two pages is on
//! and is parked otherwise, so a gallery whose pages are stopped wakes nothing.
#[cfg(feature = "native")]
mod benchmark;
mod looks;
mod producer;
mod visual;
use crate::card::frame;
#[cfg(feature = "native")]
pub(crate) use benchmark::benchmark;
use pert_ui::component::*;
use pert_ui::live::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui::{Gradient, ProfileOperation, ProfileSnapshot};
use pert_ui_extras::{Gauge, GaugeStyle};
pub(crate) use producer::ProducerHandle;
use producer::{Control, Page, Producer, ProducerGate};
use std::{num::NonZeroU16, sync::Arc, time::Duration};
use visual::{LiveVisual, VisualKind};

const TWO: NonZeroU16 = NonZeroU16::new(2).unwrap();
const CONTROL_COUNT: usize = 1_000;
/// Items the trace shows, and the items one published level covers.
const SAMPLE_COUNT: usize = 512;
/// Levels the meter retains; its widget folds the ones it has not seen.
const LEVEL_COUNT: usize = 8;

/// One decimal with a sign of its own width, so the text keeps still.
fn signed(value: f32) -> String {
    // Adding zero turns a negative zero into a positive one.
    let tenths = (value * 10.).round() / 10. + 0.;
    format!("{tenths:+.1}").replace('-', "−")
}

pub(super) struct Workload {
    running: Signal<bool>,
    shown: Signal<bool>,
    paints: Signal<String>,
    controls: Vec<Signal<bool>>,
    trace: SeriesSource<f32>,
    level: SeriesSource<f32>,
    /// Run flag of the library-widget page, separate so each page idles alone.
    widgets_running: Signal<bool>,
    /// Shared with the producer, which runs while either Run flag is on.
    control: Arc<Control>,
    /// Where [`Self::spawn`] keeps the producer thread.
    thread: ProducerHandle,
}
pub(crate) const LIVE_HELP: &str =
    "Run, reset the profile and read counts. Toggle a checkbox and read again.";
const NO_PAINT_SAMPLE: &str = "Paint calls   ·   Trace —   ·   Meter —   ·   Checkboxes —";

/// Whether `key` is that of one of the page's checkboxes, `static-0000` on.
fn is_static_control(key: &str) -> bool {
    key.strip_prefix("static-")
        .is_some_and(|suffix| suffix.len() == 4 && suffix.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Read the same scopes as the profiler, only on request. Updating the
/// readout on every frame would add work to the workload it measures.
fn paint_counts(profile: &ProfileSnapshot) -> String {
    if profile.dropped_scopes != 0 {
        return "Incomplete profile. Reset profile and try again.".to_owned();
    }
    let (mut trace, mut meter, mut controls) = (0_u64, 0_u64, 0_u64);
    for row in &profile.stats {
        if row.operation != ProfileOperation::Paint {
            continue;
        }
        let count = match row.key.as_str() {
            "live-trace" => &mut trace,
            "live-meter" => &mut meter,
            key if is_static_control(key) => &mut controls,
            _ => continue,
        };
        *count = count.saturating_add(row.calls);
    }
    let state = if profile.enabled {
        "Paint calls"
    } else {
        "Paused"
    };
    format!("{state}   ·   Trace {trace}   ·   Meter {meter}   ·   Checkboxes {controls}")
}

impl Workload {
    /// Builds the UI side and returns the producer for the caller to drive.
    #[cfg(any(test, feature = "native"))]
    pub(super) fn new(ui: &Runtime, running: bool) -> Result<(Self, Producer), LiveError> {
        Self::with_thread(ui, running, ProducerHandle::default())
    }

    /// As [`Self::new`], keeping a spawned producer thread in `thread`, which
    /// the host holds to join it.
    pub(super) fn with_thread(
        ui: &Runtime,
        running: bool,
        thread: ProducerHandle,
    ) -> Result<(Self, Producer), LiveError> {
        let (trace_endpoint, trace_consumer) =
            series_bridge::<f32>(SeriesConfig::new(Capacity::new(SAMPLE_COUNT)?));
        // One level per waveform block, so a handful of items covers every
        // frame the UI can present; the meter folds them when it reads.
        let (level_endpoint, level_consumer) =
            series_bridge::<f32>(SeriesConfig::new(Capacity::new(LEVEL_COUNT)?));
        let workload = Self {
            running: ui.signal(running),
            shown: ui.signal(true),
            paints: ui.signal(format!("Try it: {LIVE_HELP}")),
            controls: (0..CONTROL_COUNT).map(|_| ui.signal(false)).collect(),
            trace: ui.series_source(trace_consumer, Delivery::Polled),
            level: ui.series_source(level_consumer, Delivery::Polled),
            widgets_running: ui.signal(false),
            control: Arc::default(),
            thread,
        };
        let producer = Producer::new(trace_endpoint, level_endpoint, workload.control.clone());
        Ok((workload, producer))
    }

    /// Runs `producer` on its own thread on native targets, or stores it for
    /// single-threaded ticking on `wasm32`.
    pub(super) fn spawn(
        &self,
        producer: Producer,
        run_for: Option<Duration>,
    ) -> Result<(), std::io::Error> {
        self.thread.start(producer, run_for)
    }

    /// Wraps a page's Run toggle in the gate that lets the producer run.
    fn gate(&self, page: Page, toggle: Element) -> Element {
        let (key, running) = match page {
            Page::Visuals => ("run-live-gate", self.running.read_only()),
            Page::Widgets => ("widgets-run-gate", self.widgets_running.read_only()),
        };
        Element::new(
            key,
            ProducerGate {
                running,
                page,
                control: self.control.clone(),
                _thread: self.thread.clone(),
            },
        )
        .children([toggle])
    }

    /// The same two sources presented by the library's own `Trace` and
    /// `LevelMeter`, which need no consumer component at all.
    pub(super) fn widgets_element(&self, ui: &Runtime) -> Result<Element, RuntimeError> {
        let running = self.widgets_running.read_only();
        let signal = ParameterSpec::new("Synthetic waveform", -1.0, 1.0, 0.0)?;
        let level = ParameterSpec::new("Synthetic level", 0.0, 1.0, 0.0)?;
        let zones = [
            (level.normalize(&0.6)?, ColorRole::Warning),
            (level.normalize(&0.8)?, ColorRole::Error),
        ];
        let failure = |error| RuntimeError::from(pert_ui::ApplicationError::new(error));
        let heat = ScaleGradient::new([
            (NormalizedValue::MIN, ColorRole::Success),
            (level.normalize(&0.45)?, ColorRole::Success),
            (level.normalize(&0.7)?, ColorRole::Warning),
            (level.normalize(&0.9)?, ColorRole::Error),
        ])
        .map_err(failure)?;
        let tide = ScaleGradient::new([
            (NormalizedValue::MIN, ColorRole::Secondary),
            (signal.normalize(&0.)?, ColorRole::Primary),
            (NormalizedValue::MAX, ColorRole::Success),
        ])
        .map_err(failure)?;
        let dial = |key: &str, title: &str, gauge: Gauge| {
            Column::new([
                Label::new(title).style(TextStyle::Caption).key("title"),
                Container::new(gauge.style(GaugeStyle::Dial).key("gauge"))
                    .preferred_size(Size::from([280, 170]))
                    .key("face"),
            ])
            .align(Align::Stretch)
            .key(key)
        };
        let run = [
            Element::new(
                "looks-help",
                Label::new(
                    "A producer thread writes a waveform. One component of the application's \
                     own reads it and draws the same readings in three ways, with a fixed \
                     palette or the theme's.",
                ),
            ),
            Element::new(
                "widgets-state",
                Label::new(running.map(|&running| {
                    if running {
                        "Running: every view follows the same readings."
                    } else {
                        "Stopped: the producer waits and nothing is read. Turn on Run to start."
                    }
                    .to_owned()
                })?)
                .color_role(ColorRole::Muted),
            ),
            self.gate(
                Page::Widgets,
                Element::new(
                    "widgets-run",
                    Toggle::new(self.widgets_running.clone(), "Run"),
                ),
            ),
        ];
        let looks = looks::looks(run, &self.trace, &running)?;
        let example = frame(
            "widgets-example",
            "Latest readings and peaks",
            [
                Element::new(
                    "widgets-help",
                    Label::new(
                        "The library's own Trace, LevelMeter and Gauge show the \
                         same waveform and its level. Each takes its scale from a \
                         ParameterSpec, so no unit is assumed, and each keeps its \
                         last reading when stopped.",
                    ),
                ),
                Element::new(
                    "widgets-row-title",
                    Label::new("A Trace and a LevelMeter with gradients that follow the value")
                        .style(TextStyle::Caption),
                ),
                Element::new(
                    "widgets-row",
                    Row::new([
                        Element::new("widgets-scope", PlotBackground::Themed)
                            .children([Element::new(
                                "widgets-trace",
                                Trace::new(self.trace.clone(), signal.clone())
                                    .gradient(tide)
                                    .line_width(Length::from(3))
                                    .fill(signal.normalize(&0.)?)
                                    .running_signal(running.clone()),
                            )])
                            .with_grow(1),
                        Element::new(
                            "widgets-meter-vertical",
                            LevelMeter::new(self.level.clone(), level.clone())
                                .orientation(Orientation::Vertical)
                                .gradient(heat.clone())
                                .thickness(Length::from(28))
                                .running_signal(running.clone()),
                        ),
                    ])
                    .gap(MetricRole::SectionGap),
                ),
                Element::new(
                    "widgets-meter-title",
                    Label::new(
                        "A LevelMeter in segments and zones. It falls slowly \
                         and holds its peak for one second.",
                    )
                    .style(TextStyle::Caption),
                ),
                Element::new(
                    "widgets-meter",
                    LevelMeter::new(self.level.clone(), level.clone())
                        .color_role(ColorRole::Success)
                        .bands(zones)
                        .segments(NonZeroU16::new(48))
                        .thickness(Length::from(20))
                        .fall(Duration::from_secs(6))
                        .peak_hold(Duration::from_secs(1))
                        .running_signal(running.clone()),
                ),
                Element::new(
                    "widgets-dials",
                    Grid::equal(
                        TWO,
                        Length::from(140),
                        [
                            dial(
                                "level-dial",
                                "Level on a Gauge with a gliding needle",
                                Gauge::new(self.level.clone(), level.clone())
                                    .gradient(heat)
                                    .glide(Duration::from_millis(250))
                                    .readout(|value| format!("{:.0} %", value * 100.))
                                    .running_signal(running.clone()),
                            ),
                            dial(
                                "wave-dial",
                                "Latest sample in bands, with zero at the top",
                                Gauge::new(self.trace.clone(), signal.clone())
                                    .bands([
                                        (NormalizedValue::MIN, ColorRole::Secondary),
                                        (signal.normalize(&0.)?, ColorRole::Primary),
                                    ])
                                    .markers([
                                        signal.normalize(&-0.5)?,
                                        signal.normalize(&0.)?,
                                        signal.normalize(&0.5)?,
                                    ])
                                    .readout(signed)
                                    .running_signal(running.clone()),
                            ),
                        ],
                    )?
                    .align(Align::Start),
                ),
                Element::new(
                    "widgets-gauge-title",
                    Label::new(
                        "The same Gauge on a line. Waveform above (−1 to 1). Level below \
                         (0 to 1) uses the right half. The center tick marks zero.",
                    )
                    .style(TextStyle::Caption),
                ),
                Element::new(
                    "widgets-gauge",
                    Gauge::new(self.trace.clone(), signal.clone())
                        .bands([
                            (signal.normalize(&-1.)?, ColorRole::Error),
                            (signal.normalize(&-0.8)?, ColorRole::Outline),
                            (signal.normalize(&0.8)?, ColorRole::Error),
                        ])
                        .markers([signal.normalize(&0.)?])
                        .secondary(self.level.clone())
                        .quiet_after(Duration::from_secs(1))
                        .running_signal(running),
                ),
            ],
        );
        let content = Column::new([looks, example, linked_plots(ui)?]).key("live-widgets");
        let margin = Container::new(content).padding(MetricRole::ContentMargin);
        Ok(ScrollArea::new(margin.key("widgets-margin").structural()).key("live-widgets-page"))
    }

    pub(super) fn element(&self) -> Result<Element, RuntimeError> {
        let reset = self.paints.clone();
        let read = self.paints.clone();
        let plots = Element::new(
            "live-visuals",
            Column::new([
                Element::new("scope-title", Label::new("Synthetic waveform and level")),
                Element::new("scope-background", PlotBackground::Instrument)
                    .children([Element::new(
                        "live-trace",
                        LiveVisual::new(
                            self.running.read_only(),
                            VisualKind::Trace(self.trace.clone()),
                        ),
                    )])
                    .with_grow(1),
                Element::new(
                    "live-meter",
                    LiveVisual::new(
                        self.running.read_only(),
                        VisualKind::Meter(self.level.clone()),
                    ),
                ),
            ])
            .align(Align::Stretch),
        );
        let controls = self.controls.iter().enumerate().map(|(index, value)| {
            Element::new(
                format!("static-{index:04}"),
                Checkbox::new(value.clone(), format!("Control {:04}", index + 1)),
            )
        });
        Ok(Element::new(
            "static-live-page",
            RegionLayout::new()
                .fixed()
                .top(Element::new(
                    "live-header",
                    Group::new(Element::new(
                        "live-intro",
                        Column::new([
                            Element::new("paint-counts", Label::new(self.paints.read_only())),
                            Element::new(
                                "live-actions",
                                Wrap::new([
                                    self.gate(
                                        Page::Visuals,
                                        Element::new(
                                            "run-live",
                                            Toggle::new(self.running.clone(), "Run"),
                                        ),
                                    ),
                                    Element::new(
                                        "show-live",
                                        Checkbox::new(self.shown.clone(), "Show visuals"),
                                    ),
                                    Element::new(
                                        "clear-live-profile",
                                        Button::new("Reset profile", move |cx| {
                                            cx.set_profiling(true)?;
                                            cx.clear_profile()?;
                                            reset.set(NO_PAINT_SAMPLE.to_owned())
                                        }),
                                    ),
                                    Element::new(
                                        "read-paints",
                                        Button::new("Read counts", move |cx| {
                                            read.set(paint_counts(&cx.profile()))
                                        }),
                                    ),
                                ]),
                            ),
                        ]),
                    )),
                ))
                .center(Element::new(
                    "live-split",
                    SplitPane::new(
                        SplitAxis::TopBottom,
                        Element::new(
                            "live-view",
                            View::new(plots).visible_signal(self.shown.read_only()),
                        ),
                        Element::new(
                            "static-scroll",
                            ScrollArea::new(Element::new("static-controls", Wrap::new(controls))),
                        ),
                    ),
                )),
        ))
    }
}

// A dark instrument face keeps the signal colors consistent across themes.
fn scope_colors() -> (Color, Color, Color, Color) {
    (
        Color::from_srgb8(12, 21, 43, 255),
        Color::from_srgb8(184, 142, 255, 255),
        Color::from_srgb8(66, 207, 255, 255),
        Color::from_srgb8(79, 248, 182, 255),
    )
}

// The default child arrangement overlays the trace on a separately retained
// background. Trace drains cannot invalidate these axes or their text siblings.
enum PlotBackground {
    Themed,
    Instrument,
}
impl Component for PlotBackground {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from(match self {
            Self::Themed => [480, 192],
            Self::Instrument => [480, 120],
        }))
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let (face, violet, cyan, mint) = scope_colors();
        let size = painter.size();
        let (w, h) = (size.width(), size.height());
        if w < 1. || h < 1. {
            return Ok(());
        }
        let (grid, center) = match self {
            Self::Themed => {
                painter.fill_rect(Rect::from_size(size), painter.color(ColorRole::Background));
                let outline = painter.color(ColorRole::Outline);
                (outline.with_alpha(0.22)?, outline.with_alpha(0.6)?)
            }
            Self::Instrument => {
                // A small fixed ramp avoids shading the entire plot pixel by pixel
                // in software. All of these strips belong to the retained background.
                let left = face.mix(violet, 0.075)?;
                let right = face.mix(mint, 0.055)?;
                let strips = 96;
                for i in 0..strips {
                    let t = (i as f32 + 0.5) / strips as f32;
                    let color = if t < 0.5 {
                        left.mix(face, 2. * t)?
                    } else {
                        face.mix(right, 2. * t - 1.)?
                    };
                    painter.fill_rect(
                        Rect::new(w * i as f32 / strips as f32, 0., w / strips as f32, h)?,
                        color,
                    );
                }
                (cyan.with_alpha(0.10)?, cyan.with_alpha(0.32)?)
            }
        };
        for line in 1..8 {
            painter.fill_line(Rect::new(w * line as f32 / 8., 0., 1., h)?, grid);
        }
        for line in 1..4 {
            let ink = if line == 2 { center } else { grid };
            painter.fill_line(Rect::new(0., h * line as f32 / 4., w, 1.)?, ink);
        }
        if matches!(self, Self::Themed) {
            // The signal at rest, which also shows before the first reading.
            let rest = Rect::new(0., h / 2. - 1., w, 2.)?;
            painter.fill_rect(rest, painter.color(ColorRole::Primary).with_alpha(0.5)?);
            return Ok(());
        }
        // A soft inset shadow only covers the edges.
        for (i, alpha) in [106, 72, 46, 26, 12].into_iter().enumerate() {
            let y = i as f32;
            if 2. * (y + 1.) > h {
                break;
            }
            let shade = Color::from_srgb8(0, 0, 18, alpha);
            painter.fill_rect(Rect::new(0., y, w, 1.)?, shade);
            painter.fill_rect(Rect::new(0., h - y - 1., w, 1.)?, shade);
        }
        Ok(())
    }
}

/// Flushes every deadline due at `now`, then paints; the headless equivalent of
/// one host turn.
#[cfg(any(test, feature = "native"))]
fn settle(ui: &mut Runtime, now: Duration) -> Result<usize, Box<dyn std::error::Error>> {
    let mut updated = 0;
    loop {
        updated += ui.flush(now)?.components_updated;
        if !ui.next_deadline().is_some_and(|deadline| deadline <= now) {
            break;
        }
    }
    ui.paint()?;
    Ok(updated)
}

fn linked_plots(ui: &Runtime) -> Result<Element, RuntimeError> {
    use pert_ui_extras::plot::*;
    fn failure(error: impl std::error::Error + Send + Sync + 'static) -> RuntimeError {
        pert_ui::ApplicationError::new(error).into()
    }
    Ok(frame("plots", "Linked measurements", {
        let id = PlotSeriesId::new;
        let time = PlotLink::new(ui, PlotAxis::linear(0., 8.)?);
        let color = Color::from_srgb8;
        // The color follows the value: cold at the bottom, warm at the top.
        let warmth = Gradient::linear(
            Point::default(),
            Point::new(0., 1.)?,
            [
                (0.2, color(255, 112, 82, 255)),
                (0.5, color(255, 200, 87, 255)),
                (0.85, color(76, 154, 255, 255)),
            ],
        )
        .map_err(failure)?;
        let north = [
            2., 2.6, 3.7, 5., 6., 6.3, 5.8, 4.8, 4., 3.9, 4.6, 5.9, 7., 6.9, 5.8, 4.3, 3.,
        ];
        let half_hours = |i: usize| i as f64 / 2.;
        let a = PlotSeries::line(
            id(),
            north.iter().enumerate().map(|(i, &y)| (half_hours(i), y)),
        )
        .map_err(failure)?
        .label("North")
        .style(
            PlotStyle::default()
                .gradient(warmth)
                .map_err(failure)?
                .width(Length::from(4)),
        )
        .annotate(
            PlotAnnotation::at(6., 7.)
                .map_err(failure)?
                .label("High")
                .value("7 °C")
                .background(color(255, 112, 82, 255))
                .foreground(color(43, 14, 9, 255)),
        )
        .map_err(failure)?;
        let teal = color(32, 178, 150, 255);
        let mist = Gradient::linear(
            Point::default(),
            Point::new(0., 1.)?,
            [
                (0.3, teal.with_alpha(0.95).map_err(failure)?),
                (0.86, teal.with_alpha(0.12).map_err(failure)?),
            ],
        )
        .map_err(failure)?;
        // A gap in the readings stays a gap, in an area as in a line.
        let south = [
            vec![
                (0., 5.),
                (0.5, 4.3),
                (1., 4.),
                (1.5, 4.4),
                (2., 5.4),
                (2.5, 6.5),
                (3., 7.),
            ],
            vec![
                (5., 2.),
                (5.5, 2.3),
                (6., 3.),
                (6.5, 3.7),
                (7., 4.),
                (7.5, 4.4),
                (8., 5.),
            ],
        ];
        let filled = PlotSeries::area(id(), 0., south.clone())
            .map_err(failure)?
            .label("South")
            .style(PlotStyle::default().gradient(mist).map_err(failure)?);
        let b = PlotSeries::line_runs(id(), south)
            .map_err(failure)?
            .label("South")
            .style(PlotStyle::default().paint(teal));
        let level = PlotAxis::linear(0., 10.)?;
        let frequency = PlotAxis::log(10., 10000.)?;
        let violet = color(156, 108, 255, 255);
        let rose = color(255, 105, 160, 255);
        let plum = Gradient::linear(
            Point::default(),
            Point::new(1., 0.)?,
            [
                (0., violet.with_alpha(0.4).map_err(failure)?),
                (1., rose.with_alpha(0.4).map_err(failure)?),
            ],
        )
        .map_err(failure)?;
        let band = PlotSeries::band(
            id(),
            [[
                (10., 1., 3.),
                (100., 5., 8.),
                (1000., 4., 7.),
                (10000., 1., 4.),
            ]],
        )
        .map_err(failure)?
        .label("Range")
        .style(PlotStyle::default().gradient(plum).map_err(failure)?);
        let response = PlotSeries::line(id(), [(10., 2.), (100., 6.), (1000., 5.), (10000., 2.)])
            .map_err(failure)?
            .label("Response")
            .style(PlotStyle::default().paint(rose).width(Length::from(3)))
            .annotate(
                PlotAnnotation::at(1000., 5.)
                    .map_err(failure)?
                    .label("1 kHz")
                    .value("5 dB"),
            )
            .map_err(failure)?;
        let lines = |visible| PlotAxisStyle::default().grid(visible);
        let small = Plot::new(PlotAxis::linear(0., 8.)?, level, [a.clone()])
            .map_err(failure)?
            .x_style(PlotAxisStyle::default().format(|hour| format!("{hour} h")))
            .y_style(PlotAxisStyle::default().ticks(false).grid(false))
            .readout(false)
            .fit_gutters(true);
        [
            Label::new(
                "Click a point to compare readings. Drag to pan, pinch or use Ctrl/Cmd and \
                 the wheel to zoom. Home resets the view.",
            )
            .key("instructions"),
            Plot::new(&time, level, [a.clone()])
                .map_err(failure)?
                .legend(true)
                .x_style(lines(false))
                .key("north")
                .with_label("North temperature"),
            Plot::new(&time, PlotAxis::linear(-2., 12.)?, [filled])
                .map_err(failure)?
                .legend(true)
                .x_style(lines(false))
                .y_style(lines(false))
                .key("south")
                .with_label("South temperature"),
            Plot::new(&time, level, [a, b])
                .map_err(failure)?
                .key("comparison")
                .with_label("Temperature comparison"),
            Label::new("Frequency in Hz on a logarithmic axis").key("frequency-label"),
            Plot::new(
                frequency,
                level,
                [
                    band,
                    response,
                    PlotSeries::horizontal(id(), 3.)
                        .map_err(failure)?
                        .label("Target")
                        .style(
                            PlotStyle::default()
                                .role(ColorRole::Muted)
                                .width(Length::from(1)),
                        ),
                ],
            )
            .map_err(failure)?
            .key("frequency")
            .with_label("Frequency response"),
            Label::new("The same curve in a small space, with room only for its time labels")
                .key("small-label"),
            Container::new(small.key("small").with_label("Temperature over time"))
                .preferred_size(Size::from([280, 90]))
                .key("small-frame"),
        ]
    }))
}

#[cfg(test)]
mod tests;
