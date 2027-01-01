//! The synthetic signal and the thread that publishes it while a page runs.
use super::SAMPLE_COUNT;
use pert_ui::component::*;
use pert_ui::live::*;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    sync::OnceLock,
    thread::{JoinHandle, Thread},
    time::Instant,
};

/// Items per second of the synthetic clock: one window per 60 Hz frame.
pub(super) const RATE: f64 = SAMPLE_COUNT as f64 * 60.0;
/// The synthetic signal repeats every eight seconds.
const PERIOD_SECONDS: f64 = 8.0;

/// The page whose Run toggle a [`ProducerGate`] follows.
#[derive(Clone, Copy)]
pub(super) enum Page {
    /// The Static & live page and its hand-written visuals.
    Visuals,
    /// The Level & trace page and the library's widgets.
    Widgets,
}

/// What the UI thread tells the producer thread. The UI thread writes the
/// flags and then unparks the thread, so a thread about to park sees the
/// write on its next check.
#[derive(Default)]
pub(super) struct Control {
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
pub(super) struct ProducerGate {
    pub(super) running: ReadSignal<bool>,
    pub(super) page: Page,
    pub(super) control: Arc<Control>,
    /// Keeps the thread alive while the page is mounted, also for a host that
    /// does not hold the handle itself.
    pub(super) _thread: ProducerHandle,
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
pub(crate) enum ProducerEnd {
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
    /// Stops the thread and waits for its result, once.
    fn stop(&mut self) -> Option<std::thread::Result<ProducerEnd>> {
        let handle = self.handle.take()?;
        self.control.stop.store(true, Ordering::Release);
        self.control.wake();
        Some(handle.join())
    }
    /// Stops the thread and waits for it.
    ///
    /// # Errors
    /// Reports a panic of the thread and an endpoint that could not advance
    /// ([`PublishOutcome::Exhausted`]). A closed endpoint is a normal end.
    #[cfg(any(test, feature = "native", feature = "mcp"))]
    fn join(mut self) -> Result<ProducerEnd, Box<dyn std::error::Error>> {
        let end = self.stop();
        match end.ok_or("the producer thread was already joined")? {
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
        // Nobody asked for the result; `join` is the path that reports it.
        let _ = self.stop();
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
pub(crate) struct ProducerHandle(Rc<RefCell<Option<ProducerThread>>>);
#[cfg(not(target_arch = "wasm32"))]
impl ProducerHandle {
    /// Runs `producer` on its own thread, for at most `run_for`. A thread
    /// spawned earlier is stopped and joined when replaced.
    pub(super) fn start(
        &self,
        producer: Producer,
        run_for: Option<Duration>,
    ) -> Result<(), std::io::Error> {
        let thread = producer.spawn(run_for)?;
        *self.0.borrow_mut() = Some(thread);
        Ok(())
    }

    /// Stops and joins the thread, if one was spawned and not joined yet.
    ///
    /// # Errors
    /// As [`ProducerThread::join`].
    #[cfg(any(test, feature = "native", feature = "mcp"))]
    pub(crate) fn join(&self) -> Result<Option<ProducerEnd>, Box<dyn std::error::Error>> {
        let thread = self.0.borrow_mut().take();
        thread.map(ProducerThread::join).transpose()
    }

    /// Whether a live-data page currently has its `Run` toggle enabled.
    pub(crate) fn is_running(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|thread| thread.control.running())
    }

    /// No-op on native targets where the background thread advances the clock.
    pub(crate) fn tick(&self, _delta: Duration) {}
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Default)]
pub(crate) struct ProducerHandle(Rc<RefCell<Option<LocalProducer>>>);
#[cfg(target_arch = "wasm32")]
impl ProducerHandle {
    /// Keeps `producer` for the host to advance through [`Self::tick`], which
    /// has no time limit.
    pub(super) fn start(
        &self,
        producer: Producer,
        _run_for: Option<Duration>,
    ) -> Result<(), std::io::Error> {
        *self.0.borrow_mut() = Some(LocalProducer {
            producer,
            clock: Duration::ZERO,
        });
        Ok(())
    }

    /// Whether a live-data page currently has its `Run` toggle enabled.
    pub(crate) fn is_running(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|local| local.producer.control.running())
    }

    /// Advances the synthetic live producer by `delta` while a live page is running.
    pub(crate) fn tick(&self, delta: Duration) {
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
pub(crate) struct Producer {
    trace: SeriesEndpoint<f32>,
    level: SeriesEndpoint<f32>,
    pub(super) published: u64,
    control: Arc<Control>,
    /// The first terminal outcome of either endpoint; nothing is published after it.
    ended: Option<PublishOutcome>,
}
impl Producer {
    pub(super) fn new(
        trace: SeriesEndpoint<f32>,
        level: SeriesEndpoint<f32>,
        control: Arc<Control>,
    ) -> Self {
        Self {
            trace,
            level,
            published: 0,
            control,
            ended: None,
        }
    }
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

/// The outcomes after which an endpoint accepts nothing more.
fn terminal(outcome: PublishOutcome) -> Option<PublishOutcome> {
    matches!(outcome, PublishOutcome::Closed | PublishOutcome::Exhausted).then_some(outcome)
}

/// The level and the sample at item `index` of the repeating signal.
pub(super) fn synthetic(index: u64) -> (f32, f32) {
    let seconds = (index as f64 / RATE) % PERIOD_SECONDS;
    let phase = (seconds * std::f64::consts::TAU / PERIOD_SECONDS) as f32;
    let level = 0.5 + 0.4 * phase.sin();
    let x = (index % SAMPLE_COUNT as u64) as f32 / (SAMPLE_COUNT - 1) as f32;
    (
        level,
        level * (x * 4.0 * std::f32::consts::TAU + phase).sin(),
    )
}

#[cfg(test)]
mod tests;
