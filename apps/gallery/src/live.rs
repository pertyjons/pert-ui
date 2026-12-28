//! Synthetic static/live workload over the public live-data sources, using
//! only public consumer APIs. A producer thread publishes a repeating
//! synthetic signal on two bridges, a waveform and a level; the visuals
//! subscribe and the runtime drains. Peak-hold is the meter widget's own
//! policy over the items it has not folded yet, not something the bridge
//! does for it. No device, capture library or platform service is involved.
//!
//! The thread publishes only while a Run toggle of one of the two pages is on
//! and is parked otherwise, so a gallery whose pages are stopped wakes nothing.
mod looks;
use crate::card::frame;
use pert_ui::component::*;
#[cfg(any(test, feature = "native"))]
use pert_ui::host::HostIntegration;
use pert_ui::live::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui::{Gradient, ProfileOperation, ProfileSnapshot};
use pert_ui_extras::{Gauge, GaugeStyle};
#[cfg(feature = "native")]
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{JoinHandle, Thread};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
use std::{
    cell::RefCell,
    num::NonZeroU16,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const TWO: NonZeroU16 = NonZeroU16::new(2).unwrap();
const CONTROL_COUNT: usize = 1_000;
/// Items the trace shows, and the items one published level covers.
const SAMPLE_COUNT: usize = 512;
/// Levels the meter retains; its widget folds the ones it has not seen.
const LEVEL_COUNT: usize = 8;
/// Items per second of the synthetic clock: one window per 60 Hz frame.
const RATE: f64 = SAMPLE_COUNT as f64 * 60.0;
/// The synthetic signal repeats every eight seconds.
const PERIOD_SECONDS: f64 = 8.0;

/// The page whose Run toggle a [`ProducerGate`] follows.
#[derive(Clone, Copy)]
enum Page {
    /// The Static & live page and its hand-written visuals.
    Visuals,
    /// The Level & trace page and the library's widgets.
    Widgets,
}

/// What the UI thread tells the producer thread. The UI thread writes the
/// flags and then unparks the thread, so a thread about to park sees the
/// write on its next check.
#[derive(Default)]
struct Control {
    visuals: AtomicBool,
    widgets: AtomicBool,
    #[cfg(not(target_arch = "wasm32"))]
    stop: AtomicBool,
    /// The producer thread, once spawned; a gate before that only sets its flag.
    #[cfg(not(target_arch = "wasm32"))]
    thread: OnceLock<Thread>,
}
impl Control {
    fn flag(&self, page: Page) -> &AtomicBool {
        match page {
            Page::Visuals => &self.visuals,
            Page::Widgets => &self.widgets,
        }
    }
    fn running(&self) -> bool {
        self.visuals.load(Ordering::Acquire) || self.widgets.load(Ordering::Acquire)
    }
    fn wake(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(thread) = self.thread.get() {
            thread.unpark();
        }
    }
}

/// Follows one page's Run toggle and lets the producer thread run while it is
/// on. It wraps the toggle, so it lays out exactly as the toggle alone, and
/// dropping it with its page withdraws its claim.
///
/// Reading the flag in `update` subscribes to it. Storing it in an atomic and
/// unparking a thread writes no UI state and is idempotent, so a retried
/// evaluation repeats it harmlessly.
struct ProducerGate {
    running: ReadSignal<bool>,
    page: Page,
    control: Arc<Control>,
    /// Keeps the thread alive while the page is mounted, also for a host that
    /// does not hold the handle itself.
    _thread: ProducerHandle,
}
impl Component for ProducerGate {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let running = cx.read(&self.running)?;
        self.control
            .flag(self.page)
            .store(running, Ordering::Release);
        self.control.wake();
        Ok(())
    }
}
impl Drop for ProducerGate {
    fn drop(&mut self) {
        self.control.flag(self.page).store(false, Ordering::Release);
    }
}

/// Why the producer thread ended.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ProducerEnd {
    /// [`ProducerThread::join`] asked it to.
    Stopped,
    /// The `run_for` limit of [`Producer::spawn`] passed.
    Elapsed,
    /// An endpoint reported this terminal outcome, `Closed` once the UI side
    /// has dropped its source.
    Endpoint(PublishOutcome),
}

/// The running producer thread. Dropping it without joining also stops and
/// joins it, discarding the result.
#[cfg(not(target_arch = "wasm32"))]
struct ProducerThread {
    control: Arc<Control>,
    handle: Option<JoinHandle<ProducerEnd>>,
}
#[cfg(not(target_arch = "wasm32"))]
impl ProducerThread {
    /// Stops the thread and waits for it.
    ///
    /// # Errors
    /// Reports a panic of the thread and an endpoint that could not advance
    /// ([`PublishOutcome::Exhausted`]). A closed endpoint is a normal end.
    #[cfg(any(test, feature = "native", feature = "mcp"))]
    fn join(mut self) -> Result<ProducerEnd, Box<dyn std::error::Error>> {
        let handle = self
            .handle
            .take()
            .ok_or("the producer thread was already joined")?;
        self.control.stop.store(true, Ordering::Release);
        self.control.wake();
        match handle.join() {
            Ok(ProducerEnd::Endpoint(PublishOutcome::Exhausted)) => {
                Err("a live endpoint could not advance and closed".into())
            }
            Ok(end) => Ok(end),
            Err(_) => Err("the live producer thread panicked".into()),
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
impl Drop for ProducerThread {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.control.stop.store(true, Ordering::Release);
            self.control.wake();
            // Nobody asked for the result; `join` is the path that reports it.
            let _ = handle.join();
        }
    }
}

/// Single-threaded producer state for `wasm32` hosts, driven via [`ProducerHandle::tick`].
#[cfg(target_arch = "wasm32")]
struct LocalProducer {
    producer: Producer,
    clock: Duration,
}

/// Shared, UI-thread ownership of the producer: on native targets it holds the
/// background producer thread, and on `wasm32` it holds the producer directly
/// for the host to advance through [`Self::tick`].
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
pub(super) struct ProducerHandle(Rc<RefCell<Option<ProducerThread>>>);
#[cfg(not(target_arch = "wasm32"))]
impl ProducerHandle {
    /// Stops and joins the thread, if one was spawned and not joined yet.
    ///
    /// # Errors
    /// As [`ProducerThread::join`].
    #[cfg(any(test, feature = "native", feature = "mcp"))]
    pub(super) fn join(&self) -> Result<Option<ProducerEnd>, Box<dyn std::error::Error>> {
        let thread = self.0.borrow_mut().take();
        thread.map(ProducerThread::join).transpose()
    }

    /// Whether a live-data page currently has its `Run` toggle enabled.
    pub(super) fn is_running(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|thread| thread.control.running())
    }

    /// No-op on native targets where the background thread advances the clock.
    pub(super) fn tick(&self, _delta: Duration) {}
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Default)]
pub(super) struct ProducerHandle(Rc<RefCell<Option<LocalProducer>>>);
#[cfg(target_arch = "wasm32")]
impl ProducerHandle {
    /// Whether a live-data page currently has its `Run` toggle enabled.
    pub(super) fn is_running(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|local| local.producer.control.running())
    }

    /// Advances the synthetic live producer by `delta` while a live page is running.
    pub(super) fn tick(&self, delta: Duration) {
        let mut slot = self.0.borrow_mut();
        let Some(local) = slot.as_mut() else {
            return;
        };
        if !local.producer.control.running() {
            return;
        }
        local.clock = local.clock.saturating_add(delta);
        if local.producer.advance(local.clock).is_some() {
            *slot = None;
        }
    }
}

/// The producer half: owns both endpoints and the synthetic clock.
///
/// `advance` publishes every item up to a synthetic time, so a test or the
/// benchmark drives it deterministically; `spawn` runs it on a thread for the
/// native gallery and smoke, advancing the clock only while a Run toggle is on.
pub(super) struct Producer {
    trace: SeriesEndpoint<f32>,
    level: SeriesEndpoint<f32>,
    published: u64,
    control: Arc<Control>,
    /// The first terminal outcome of either endpoint; nothing is published after it.
    ended: Option<PublishOutcome>,
}
impl Producer {
    /// Publishes the items between the previous call and `now`. Returns the
    /// terminal outcome once either endpoint reports one, `Closed` when the UI
    /// side has dropped a source, so a thread can stop; later calls publish
    /// nothing and return it again.
    pub(super) fn advance(&mut self, now: Duration) -> Option<PublishOutcome> {
        // Truncation is intended: the item index is the floor of elapsed items.
        let target = (now.as_secs_f64() * RATE) as u64;
        while self.ended.is_none() && self.published < target {
            let index = self.published;
            let (level, sample) = synthetic(index);
            self.ended = terminal(self.trace.publish(sample, Timestamp::new(index)));
            if self.ended.is_none() && index.is_multiple_of(SAMPLE_COUNT as u64) {
                self.ended = terminal(self.level.publish(level, Timestamp::new(index)));
            }
            self.published += 1;
        }
        self.ended
    }
    /// Runs the producer on its own thread. The synthetic clock advances only
    /// while a page's Run toggle is on; otherwise the thread is parked. It ends
    /// when [`ProducerThread::join`] stops it, when an endpoint reports a
    /// terminal outcome, or once `run_for` of wall-clock time has passed, and
    /// then drops the endpoints, which the sources observe.
    #[cfg(not(target_arch = "wasm32"))]
    fn spawn(mut self, run_for: Option<Duration>) -> Result<ProducerThread, std::io::Error> {
        let control = self.control.clone();
        let handle = std::thread::Builder::new()
            .name("gallery-live-producer".into())
            .spawn(move || {
                let start = Instant::now();
                // Synthetic time published during earlier running intervals.
                let mut clock = Duration::ZERO;
                let mut resumed: Option<Instant> = None;
                loop {
                    if self.control.stop.load(Ordering::Acquire) {
                        return ProducerEnd::Stopped;
                    }
                    let left = run_for.map(|limit| limit.saturating_sub(start.elapsed()));
                    if left == Some(Duration::ZERO) {
                        return ProducerEnd::Elapsed;
                    }
                    if !self.control.running() {
                        if let Some(since) = resumed.take() {
                            clock += since.elapsed();
                        }
                        match left {
                            Some(left) => std::thread::park_timeout(left),
                            None => std::thread::park(),
                        }
                        continue;
                    }
                    let since = *resumed.get_or_insert_with(Instant::now);
                    if let Some(outcome) = self.advance(clock + since.elapsed()) {
                        return ProducerEnd::Endpoint(outcome);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            })?;
        // Only this call sets the thread, once. A gate that ran earlier only
        // set its flag, which the thread reads before it first parks.
        let _ = control.thread.set(handle.thread().clone());
        Ok(ProducerThread {
            control,
            handle: Some(handle),
        })
    }
}

/// One decimal with a sign of its own width, so the text keeps still.
fn signed(value: f32) -> String {
    // Adding zero turns a negative zero into a positive one.
    let tenths = (value * 10.).round() / 10. + 0.;
    format!("{tenths:+.1}").replace('-', "−")
}

/// The outcomes after which an endpoint accepts nothing more.
fn terminal(outcome: PublishOutcome) -> Option<PublishOutcome> {
    matches!(outcome, PublishOutcome::Closed | PublishOutcome::Exhausted).then_some(outcome)
}

/// The level and the sample at item `index` of the repeating signal.
fn synthetic(index: u64) -> (f32, f32) {
    let seconds = (index as f64 / RATE) % PERIOD_SECONDS;
    let phase = (seconds * std::f64::consts::TAU / PERIOD_SECONDS) as f32;
    let level = 0.5 + 0.4 * phase.sin();
    let x = (index % SAMPLE_COUNT as u64) as f32 / (SAMPLE_COUNT - 1) as f32;
    (
        level,
        level * (x * 4.0 * std::f32::consts::TAU + phase).sin(),
    )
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
            key if key.strip_prefix("static-").is_some_and(|suffix| {
                suffix.len() == 4 && suffix.bytes().all(|byte| byte.is_ascii_digit())
            }) =>
            {
                &mut controls
            }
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
        let producer = Producer {
            trace: trace_endpoint,
            level: level_endpoint,
            published: 0,
            control: workload.control.clone(),
            ended: None,
        };
        Ok((workload, producer))
    }

    /// Runs `producer` on its own thread on native targets, or stores it for
    /// single-threaded ticking on `wasm32`.
    pub(super) fn spawn(
        &self,
        producer: Producer,
        run_for: Option<Duration>,
    ) -> Result<(), std::io::Error> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let thread = producer.spawn(run_for)?;
            // A thread spawned earlier is stopped and joined when replaced.
            *self.thread.0.borrow_mut() = Some(thread);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = run_for;
            *self.thread.0.borrow_mut() = Some(LocalProducer {
                producer,
                clock: Duration::ZERO,
            });
        }
        Ok(())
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
                    "A producer thread writes a waveform. One component of the application's own reads it and draws the same readings in three ways, with a fixed palette or the theme's.",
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
        Ok(Element::new(
            "live-widgets-page",
            ScrollArea::new(Container::new(Element::new(
                "live-widgets",
                Column::new([looks::looks(run, &self.trace, &running)?, frame("widgets-example", "Latest readings and peaks", [Element::new(
                        "widgets-help",
                        Label::new(
                            "The library's own Trace, LevelMeter and Gauge show the same waveform and its level. Each takes its scale from a ParameterSpec, so no unit is assumed, and each keeps its last reading when stopped.",
                        ),
                    ), Element::new(
                        "widgets-row-title",
                        Label::new("A Trace and a LevelMeter with gradients that follow the value")
                            .style(TextStyle::Caption),
                    ), Element::new(
                        "widgets-row",
                        Row::new([
                            Element::new("widgets-scope", PlotBackground::Themed).children([Element::new(
                                "widgets-trace",
                                Trace::new(self.trace.clone(), signal.clone())
                                    .gradient(tide)
                                    .line_width(Length::from(3))
                                    .fill(signal.normalize(&0.)?)
                                    .running_signal(running.clone()),
                            )]).with_grow(1),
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
                    ), Element::new(
                        "widgets-meter-title",
                        Label::new("A LevelMeter in segments and zones. It falls slowly and holds its peak for one second.")
                            .style(TextStyle::Caption),
                    ), Element::new(
                        "widgets-meter",
                        LevelMeter::new(self.level.clone(), level.clone())
                            .color_role(ColorRole::Success)
                            .bands(zones)
                            .segments(NonZeroU16::new(48))
                            .thickness(Length::from(20))
                            .fall(Duration::from_secs(6))
                            .peak_hold(Duration::from_secs(1))
                            .running_signal(running.clone()),
                    ), Element::new(
                        "widgets-dials",
                        Grid::equal(TWO, Length::from(140), [
                            dial("level-dial", "Level on a Gauge with a gliding needle", Gauge::new(self.level.clone(), level.clone())
                                .gradient(heat)
                                .glide(Duration::from_millis(250))
                                .readout(|value| format!("{:.0} %", value * 100.))
                                .running_signal(running.clone())),
                            dial("wave-dial", "Latest sample in bands, with zero at the top", Gauge::new(self.trace.clone(), signal.clone())
                                .bands([(NormalizedValue::MIN, ColorRole::Secondary), (signal.normalize(&0.)?, ColorRole::Primary)])
                                .markers([signal.normalize(&-0.5)?, signal.normalize(&0.)?, signal.normalize(&0.5)?])
                                .readout(signed)
                                .running_signal(running.clone())),
                        ])?.align(Align::Start),
                    ), Element::new("widgets-gauge-title",
                        Label::new("The same Gauge on a line. Waveform above (−1 to 1). Level below (0 to 1) uses the right half. The center tick marks zero.").style(TextStyle::Caption),
                    ), Element::new("widgets-gauge",
                        Gauge::new(self.trace.clone(), signal.clone())
                            .bands([(signal.normalize(&-1.)?,ColorRole::Error),(signal.normalize(&-0.8)?,ColorRole::Outline),(signal.normalize(&0.8)?,ColorRole::Error)])
                            .markers([signal.normalize(&0.)?]).secondary(self.level.clone())
                            .quiet_after(Duration::from_secs(1)).running_signal(running),
                    )]), linked_plots(ui)?]),
            )).padding(MetricRole::ContentMargin).key("widgets-margin").structural()),
        ))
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

enum VisualKind {
    Trace(SeriesSource<f32>),
    Meter(SeriesSource<f32>),
}
struct LiveVisual {
    running: ReadSignal<bool>,
    kind: VisualKind,
    updates: u64,
    latest_seconds: f64,
    freshness: Option<Freshness>,
    /// Retained copy of the window: the value and whether a break precedes it.
    samples: Vec<(f32, bool)>,
    level: f32,
    /// The newest level sequence this meter has already folded.
    folded_through: Option<u64>,
}
impl LiveVisual {
    fn new(running: ReadSignal<bool>, kind: VisualKind) -> Self {
        Self {
            running,
            kind,
            updates: 0,
            latest_seconds: 0.0,
            freshness: None,
            samples: Vec::with_capacity(SAMPLE_COUNT),
            level: 0.0,
            folded_through: None,
        }
    }
}
impl Component for LiveVisual {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // Not running: no read, so no subscription, so the source is not drained.
        if !cx.read_paint(&self.running)? {
            return Ok(());
        }
        // An inspection count only: the maximum keeps the maximum, as in `counter_of`.
        self.updates = self.updates.saturating_add(1);
        match &self.kind {
            VisualKind::Trace(source) => {
                let samples = &mut self.samples;
                let (seconds, freshness) = cx.read_series(source, |telemetry, window| {
                    samples.clear();
                    samples.extend(
                        window
                            .iter()
                            .map(|entry| (entry.sample.value, entry.discontinuity_before)),
                    );
                    (
                        telemetry
                            .latest
                            .map_or(0.0, |sample| sample.timestamp.get() as f64 / RATE),
                        telemetry.freshness,
                    )
                })?;
                self.latest_seconds = seconds;
                self.freshness = Some(freshness);
            }
            VisualKind::Meter(source) => {
                // Peak-hold is this widget's policy, not the bridge's: fold the
                // items that arrived since the previous read, and hold the
                // previous level when nothing did.
                let folded_through = self.folded_through;
                let (peak, seconds, freshness) = cx.read_series(source, |telemetry, window| {
                    let mut peak: Option<f32> = None;
                    let mut newest = None;
                    for entry in window.iter() {
                        let sequence = entry.sample.sequence.get();
                        if folded_through.is_some_and(|folded| sequence <= folded) {
                            continue;
                        }
                        let value = entry.sample.value;
                        peak = Some(peak.map_or(value, |high: f32| high.max(value)));
                        newest = Some(sequence);
                    }
                    (
                        peak.zip(newest),
                        telemetry
                            .latest
                            .map_or(0.0, |sample| sample.timestamp.get() as f64 / RATE),
                        telemetry.freshness,
                    )
                })?;
                if let Some((level, newest)) = peak {
                    self.level = level;
                    self.folded_through = Some(newest);
                }
                self.latest_seconds = seconds;
                self.freshness = Some(freshness);
            }
        }
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(match self.kind {
            VisualKind::Trace(_) => Size::from([480, 120]),
            VisualKind::Meter(_) => Size::from([480, 24]),
        })
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let (face, violet, cyan, mint) = scope_colors();
        let size = painter.size();
        if size.width() == 0.0 || size.height() == 0.0 {
            return Ok(());
        }
        match self.kind {
            VisualKind::Meter(_) => {
                let (w, h) = (size.width(), size.height());
                let end = w * self.level;
                painter.fill_rect(Rect::from_size(size), face);
                // Fix colors to the scale. Only the last lit segment can be partial.
                let marks = (w / 18.).clamp(1., 48.) as usize;
                let step = w / marks as f32;
                let rail = face.mix(cyan, 0.04)?;
                for i in 0..marks {
                    let x = i as f32 * step;
                    let width = (step - 2.).max(step * 0.5);
                    let bar = Rect::new(x, 0., width, h)?;
                    if x + width > end {
                        painter.fill_rect(bar, rail);
                    }
                    if x < end {
                        let t = i as f32 / marks as f32;
                        let ink = if t < 0.4 {
                            violet.mix(cyan, t / 0.4)?
                        } else if t < 0.7 {
                            cyan.mix(mint, (t - 0.4) / 0.3)?
                        } else {
                            mint.mix(Color::from_srgb8(255, 157, 60, 255), (t - 0.7) / 0.3)?
                        };
                        painter.fill_rect(Rect::new(x, 0., width.min(end - x), h)?, ink);
                    }
                }
                painter.fill_rect(Rect::new(0., 0., w, h.min(3.))?, face.with_alpha(0.35)?);
            }
            VisualKind::Trace(_) => {
                // One stroke for at most SAMPLE_COUNT samples. Keep every peak
                // and start a fresh subpath at each gap in the stream.
                if self.samples.is_empty() {
                    return Ok(());
                }
                let width = size.width();
                let step = width / self.samples.len().saturating_sub(1).max(1) as f32;
                let mut path = PathBuilder::new();
                for (i, &(value, gap)) in self.samples.iter().enumerate() {
                    let point = Point::new(i as f32 * step, (1. - value) * size.height() * 0.5)?;
                    path = if i != 0 && !gap {
                        path.line_to(point)
                    } else if self.samples.get(i + 1).is_none_or(|next| next.1) {
                        // A lone reading still needs a segment to paint its round cap.
                        let x = point.x();
                        path.move_to(Point::new((x - 0.5).max(0.), point.y())?)
                            .line_to(Point::new((x + 0.5).min(width), point.y())?)
                    } else {
                        path.move_to(point)
                    };
                }
                let ink = Gradient::linear(
                    Point::default(),
                    Point::new(width, 0.)?,
                    [(0., violet), (0.5, cyan), (1., mint)],
                )?;
                painter.stroke_path(
                    &path.build()?,
                    StrokeStyle::new(Length::new(2.5)?).with_cap(LineCap::Round),
                    ink,
                )?;
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("updates".into(), InspectValue::Number(self.updates as f64));
        details.properties.insert(
            "latest_seconds".into(),
            InspectValue::Number(self.latest_seconds),
        );
        details
            .properties
            .insert("level".into(), InspectValue::Number(f64::from(self.level)));
        details.properties.insert(
            "freshness".into(),
            InspectValue::Text(format!("{:?}", self.freshness)),
        );
        details
    }
}

#[cfg(feature = "native")]
pub(super) fn profile_report(profile: &ProfileSnapshot) -> String {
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

#[cfg(feature = "native")]
pub(super) fn benchmark() -> Result<(), Box<dyn std::error::Error>> {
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
    if scene.commands().iter().any(|command| match command {
        DrawCommand::FillRect { rect, .. } | DrawCommand::DrawMask { rect, .. } => rect.is_empty(),
        DrawCommand::DrawShape {
            geometry: pert_ui::ShapeGeometry::Rect { rect, .. },
            clip,
            ..
        } => rect.is_empty() || clip.is_some_and(|clip| rect.intersection(clip).is_empty()),
        _ => false,
    }) {
        return Err("composition recorded a command that draws nothing".into());
    }
    let on_screen = ui
        .inspect()
        .components
        .iter()
        .filter(|item| {
            item.key.starts_with("static-")
                && item.key.len() == 11
                && item.visible
                && item
                    .details
                    .validation
                    .clip
                    .is_some_and(|[_, _, w, h]| w > 0.0 && h > 0.0)
        })
        .count();
    if snapshot.dropped_scopes != 0
        || snapshot.stats.iter().any(|row| {
            matches!(
                row.operation,
                ProfileOperation::Reconcile
                    | ProfileOperation::Layout
                    | ProfileOperation::Measure
                    | ProfileOperation::Arrange
                    | ProfileOperation::Text
            ) || (matches!(
                row.operation,
                ProfileOperation::Update | ProfileOperation::Paint
            ) && !matches!(row.key.as_str(), "live-trace" | "live-meter"))
        })
    {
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
            Label::new("Click a point to compare readings. Drag to pan, pinch or use Ctrl/Cmd and the wheel to zoom. Home resets the view.").key("instructions"),
            Plot::new(&time,level,[a.clone()]).map_err(failure)?.legend(true).x_style(lines(false)).key("north").with_label("North temperature"),
            Plot::new(&time,PlotAxis::linear(-2.,12.)?,[filled]).map_err(failure)?.legend(true).x_style(lines(false)).y_style(lines(false)).key("south").with_label("South temperature"),
            Plot::new(&time,level,[a,b]).map_err(failure)?.key("comparison").with_label("Temperature comparison"),
            Label::new("Frequency in Hz on a logarithmic axis").key("frequency-label"),
            Plot::new(frequency,level,[band,response,PlotSeries::horizontal(id(),3.).map_err(failure)?.label("Target").style(PlotStyle::default().role(ColorRole::Muted).width(Length::from(1)))]).map_err(failure)?.key("frequency").with_label("Frequency response"),
            Label::new("The same curve in a small space, with room only for its time labels").key("small-label"),
            Container::new(small.key("small").with_label("Temperature over time")).preferred_size(Size::from([280, 90])).key("small-frame"),
        ]
    }))
}

#[cfg(test)]
mod tests;
