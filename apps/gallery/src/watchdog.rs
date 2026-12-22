//! A stall watchdog for the gallery's native probes.
//!
//! A probe's window can stop presenting without the platform saying so: a
//! window minimized on Wayland may report neither occlusion nor a hidden
//! surface, and a compositor that withholds frames can leave the probe's
//! own timers unserved. The probe then cannot notice from inside the event
//! loop. This watchdog runs beside it: the probe reports each frame it
//! paints with [`Beat::frame`], and once a first frame has been painted, a
//! longer silence than the bound ends the run with an interruption line that
//! `pert-ui-native-checks` recognizes, instead of leaving the cause to a
//! timeout or to an unrelated step failure.
//!
//! The watchdog starts counting at the first frame, so the time a window
//! takes to appear is not its concern; a window that never paints is the
//! probe's own "never reached painting" failure or the runner's timeout.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// How often the watchdog thread looks at the last frame's time.
const POLL: Duration = Duration::from_millis(100);
/// [`State::last_frame`] before the first frame.
const NEVER: u64 = u64::MAX;

#[derive(Debug)]
struct State {
    started: Instant,
    /// Milliseconds from `started` to the last painted frame, or [`NEVER`].
    last_frame: AtomicU64,
    stopped: AtomicBool,
}
impl State {
    fn elapsed(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(NEVER - 1)
    }
}

/// Whether a run whose last frame was painted at `last_frame` milliseconds
/// has stalled at `now` milliseconds under `bound`. Never before a first
/// frame.
fn stalled(last_frame: u64, now: u64, bound: Duration) -> bool {
    last_frame != NEVER && u128::from(now.saturating_sub(last_frame)) > bound.as_millis()
}

/// The probe's handle: report every painted frame. Cheap, and callable from
/// the UI thread's paint.
#[derive(Clone, Debug)]
pub(crate) struct Beat(Arc<State>);
impl Beat {
    /// Records that a frame was painted now. Ignored once [`Self::finish`]
    /// was called.
    pub(crate) fn frame(&self) {
        if !self.0.stopped.load(Ordering::Acquire) {
            self.0.last_frame.store(self.0.elapsed(), Ordering::Release);
        }
    }
    /// Ends the watch from the probe: it has what it came for and is about
    /// to close its window, so frames no longer follow. The watchdog reports
    /// no stall afterwards.
    pub(crate) fn finish(&self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}

/// The running watchdog. [`Self::stop`] ends it; so does dropping it.
#[derive(Debug)]
pub(crate) struct Watchdog {
    state: Arc<State>,
    thread: Option<JoinHandle<()>>,
}
impl Watchdog {
    /// Starts a watchdog that calls `on_stall` once, from its own thread,
    /// when no frame has been painted for longer than `bound` after the
    /// first one, and then ends.
    ///
    /// # Errors
    /// Returns the operating system's error when the thread cannot start.
    pub(crate) fn start(
        bound: Duration,
        on_stall: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<(Self, Beat)> {
        let state = Arc::new(State {
            started: Instant::now(),
            last_frame: AtomicU64::new(NEVER),
            stopped: AtomicBool::new(false),
        });
        let watched = state.clone();
        let thread = std::thread::Builder::new()
            .name("probe-watchdog".into())
            .spawn(move || {
                loop {
                    let last = watched.last_frame.load(Ordering::Acquire);
                    if stalled(last, watched.elapsed(), bound) {
                        // Whoever sets the flag first decides: a watch that
                        // was stopped or finished is not reported.
                        if !watched.stopped.swap(true, Ordering::AcqRel) {
                            on_stall();
                        }
                        return;
                    }
                    if watched.stopped.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::park_timeout(POLL);
                }
            })?;
        Ok((
            Self {
                state: state.clone(),
                thread: Some(thread),
            },
            Beat(state),
        ))
    }

    /// Ends the watchdog and waits for its thread; it reports no stall
    /// afterwards.
    pub(crate) fn stop(mut self) {
        self.end();
    }

    fn end(&mut self) {
        self.state.stopped.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            // A watchdog that panicked has nothing left to report.
            let _joined = thread.join();
        }
    }
}
impl Drop for Watchdog {
    fn drop(&mut self) {
        self.end();
    }
}

/// The watchdog a native probe runs: a stall prints `marker` followed by the
/// cause, which `pert-ui-native-checks` reports as an interruption, and ends
/// the process with a failure status, since the event loop that would report
/// it is the thing that stalled.
///
/// # Errors
/// As [`Watchdog::start`].
pub(crate) fn for_probe(
    marker: &'static str,
    bound: Duration,
) -> std::io::Result<(Watchdog, Beat)> {
    Watchdog::start(bound, move || {
        eprintln!("{marker} {}", cause(bound));
        std::process::exit(1);
    })
}

/// The cause a stalled probe reports.
pub(crate) fn cause(bound: Duration) -> String {
    format!(
        "no frame was painted for {} s; the window may be minimized, covered or on another workspace",
        bound.as_secs_f32()
    )
}

#[cfg(test)]
mod tests;
