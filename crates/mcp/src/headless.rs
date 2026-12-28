//! An event loop for an application without windows.

use crate::{ToolError, ToolHost, call::Slot, session::SessionShared};
use pert_ui::{
    PresentationAction, PresentationStatus, Runtime, RuntimeError, Viewport, WindowError,
    cpu::CpuRenderer, host::HostIntegration,
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// How long a failed flush waits before it is tried again without a wake.
const RETRY: Duration = Duration::from_millis(100);

/// Set by a wake from any thread, and waited for between flushes.
#[derive(Default)]
pub(crate) struct Wake {
    due: Mutex<bool>,
    changed: Condvar,
}

impl Wake {
    fn set(&self) {
        *self.due.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_one();
    }

    /// Sleeps until a wake, or for at most `limit`, and clears the wake.
    fn wait(&self, limit: Option<Duration>) {
        let due = self.due.lock().unwrap_or_else(PoisonError::into_inner);
        let idle = |due: &mut bool| !*due;
        let mut due = match limit {
            None => self
                .changed
                .wait_while(due, idle)
                .unwrap_or_else(PoisonError::into_inner),
            Some(limit) => {
                self.changed
                    .wait_timeout_while(due, limit, idle)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
        };
        *due = false;
    }
}

/// The time of an interface without windows: the system's, until a tool stops
/// it or moves it on.
struct Clock {
    /// The time when it was last set.
    set: Duration,
    /// When that was, while the clock runs.
    running: Option<Instant>,
}

impl Clock {
    fn now(&self) -> Duration {
        let since = self.running.map(|running| running.elapsed());
        self.set.saturating_add(since.unwrap_or_default())
    }

    fn set(&mut self, time: Duration, running: bool) {
        self.set = time;
        self.running = running.then(Instant::now);
    }

    /// How long to sleep before `due`; `None` when it does not come by itself.
    fn until(&self, due: Duration) -> Option<Duration> {
        let left = due.saturating_sub(self.now());
        (left.is_zero() || self.running.is_some()).then_some(left)
    }
}

/// What a tool wants of the loop.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Order {
    Clock {
        /// `None` leaves the clock as it is.
        paused: Option<bool>,
        advance: Duration,
        /// The most time to spend on it.
        effort: Duration,
    },
    /// Sizes are those of the window, before the user's zoom.
    Resize {
        width: Option<f32>,
        height: Option<f32>,
        scale: Option<f64>,
    },
}

/// What an order led to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Obeyed {
    pub(crate) now: Duration,
    pub(crate) advanced: Duration,
    pub(crate) paused: bool,
    pub(crate) viewport: Viewport,
}

struct Request {
    order: Order,
    /// Settled when nobody waits for the answer.
    call: Arc<Slot>,
    reply: Sender<Result<Obeyed, RuntimeError>>,
}

#[derive(Default)]
struct Loop {
    /// Wakes the loop, while one runs.
    wake: Option<Arc<Wake>>,
    requests: VecDeque<Request>,
    /// The session that has stopped the clock, by its address.
    paused_by: Option<usize>,
}

/// How tools reach the loop that [`run_headless`] runs.
#[derive(Default)]
pub(crate) struct Control(Mutex<Loop>);

impl Control {
    fn state(&self) -> MutexGuard<'_, Loop> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands an order to the loop. The answer arrives at the receiver.
    pub(crate) fn order(
        &self,
        order: Order,
        call: Arc<Slot>,
        session: &Arc<SessionShared>,
    ) -> Result<Receiver<Result<Obeyed, RuntimeError>>, ToolError> {
        let (reply, answer) = channel();
        let mut state = self.state();
        let wake = state.wake.clone().ok_or(ToolError::Unsupported)?;
        if let Order::Clock {
            paused: Some(paused),
            ..
        } = order
        {
            state.paused_by = paused.then_some(Arc::as_ptr(session) as usize);
        }
        state.requests.push_back(Request { order, call, reply });
        drop(state);
        if session.is_closed() {
            // It closed before the order and did not let go of the clock.
            self.release(Arc::as_ptr(session));
        }
        wake.set();
        Ok(answer)
    }

    /// `None` when no loop of [`run_headless`] runs.
    pub(crate) fn is_paused(&self) -> Option<bool> {
        let state = self.state();
        state.wake.as_ref().map(|_| state.paused_by.is_some())
    }

    /// Lets the clock run again if `session`, which has closed, had stopped it.
    pub(crate) fn release(&self, session: *const SessionShared) {
        let mut state = self.state();
        if state.paused_by == Some(session as usize) {
            state.paused_by = None;
            if let Some(wake) = &state.wake {
                wake.set();
            }
        }
    }
}

/// Takes orders until the loop ends, however it ends.
struct Obeying<'a>(&'a Control);

impl Drop for Obeying<'_> {
    fn drop(&mut self) {
        // The requests that are left are dropped, which tells their callers.
        *self.0.state() = Loop::default();
    }
}

/// An interface without windows, and what keeps it going.
struct Headless<'a> {
    ui: &'a mut Runtime,
    renderer: CpuRenderer,
    clock: Clock,
    first_error: Option<RuntimeError>,
}

/// The step of the clock while something wants every frame.
const FRAME: Duration = Duration::from_millis(16);
/// The most flushes at one time before the clock goes on.
const FOLLOW_UPS: usize = 8;

impl Headless<'_> {
    /// Flushes at the present time. Returns whether the main window closed.
    fn turn(&mut self) -> Result<(bool, Result<(), RuntimeError>), RuntimeError> {
        let flushed = self.ui.flush_windows(self.clock.now()).map(drop);
        self.renderer.serve_captures(self.ui);
        let closed = answer_window_requests(self.ui)?;
        if let Err(error) = &flushed {
            self.first_error.get_or_insert_with(|| error.clone());
        }
        Ok((closed, flushed))
    }

    /// Whether something waits for another flush at the present time.
    fn is_due(&self) -> bool {
        let due = self.ui.application_deadline();
        self.ui.has_presentation_requests()
            || self.ui.has_command_requests()
            || due.is_some_and(|due| due <= self.ui.now())
    }

    /// Moves the clock on, flushing whenever something is due on the way, as if
    /// the time had passed. Stops early after `effort`, an error or a close.
    fn advance(&mut self, by: Duration, effort: Duration) -> Result<bool, RuntimeError> {
        let started = Instant::now();
        let end = self.clock.now().saturating_add(by);
        let mut now = self.clock.now();
        loop {
            self.clock.set(now, false);
            for _ in 0..FOLLOW_UPS {
                let (closed, flushed) = self.turn()?;
                flushed?;
                if closed {
                    return Ok(true);
                }
                if !self.is_due() {
                    break;
                }
            }
            if now >= end || started.elapsed() >= effort {
                return Ok(false);
            }
            now = match self.ui.application_deadline() {
                Some(due) if due > now => due.min(end),
                Some(_) => now.saturating_add(FRAME).min(end),
                None => end,
            };
        }
    }

    fn resize(
        &mut self,
        width: Option<f32>,
        height: Option<f32>,
        scale: Option<f64>,
    ) -> Result<bool, RuntimeError> {
        let (main, selected) = (self.ui.primary_window(), self.ui.current_window());
        self.ui.select_window(&main)?;
        let zoom = self.ui.ui_settings().zoom()?.get();
        let shown = self.ui.viewport();
        let viewport = Viewport::new(
            width.unwrap_or(shown.width() * zoom as f32),
            height.unwrap_or(shown.height() * zoom as f32),
            scale.unwrap_or(shown.scale() / zoom),
        )?;
        self.ui.set_viewport(viewport)?;
        if self.ui.contains_window(&selected) {
            self.ui.select_window(&selected)?;
        }
        let (closed, flushed) = self.turn()?;
        flushed.map(|()| closed)
    }

    /// Carries out what tools have asked for. Returns whether the main window
    /// closed meanwhile.
    fn obey(&mut self, control: &Control) -> Result<bool, RuntimeError> {
        loop {
            // A cancelled order to pause counts, and so does a session that has
            // closed, so this follows what is said last and not the orders.
            let paused = control.state().paused_by.is_some();
            self.clock.set(self.clock.now(), !paused);
            let Some(request) = control.state().requests.pop_front() else {
                return Ok(false);
            };
            if request.call.is_settled() {
                continue;
            }
            let before = self.clock.now();
            let done = match request.order {
                Order::Clock { advance, .. } if advance.is_zero() => Ok(false),
                Order::Clock {
                    advance, effort, ..
                } => {
                    let done = self.advance(advance, effort);
                    self.clock.set(self.clock.now(), !paused);
                    done
                }
                Order::Resize {
                    width,
                    height,
                    scale,
                } => self.resize(width, height, scale),
            };
            let closed = matches!(done, Ok(true)) || self.ui.is_closed();
            let now = self.clock.now();
            // Without a receiver, the caller has given up.
            let _ = request.reply.send(done.map(|_| Obeyed {
                now,
                advanced: now.saturating_sub(before),
                paused: self.clock.running.is_none(),
                viewport: self.ui.viewport(),
            }));
            if closed {
                return Ok(true);
            }
        }
    }
}

/// Runs `ui` without windows until its main window is asked to close, and
/// serves captures with the CPU renderer.
///
/// Give the runtime a viewport and fonts, mount the interface and attach `host`
/// first. The loop follows the system's clock, sleeps while nothing is due and
/// is woken by calls from other threads. It ends when the application or
/// [`ToolClient::request_close`] closes the main window, or when the runtime is
/// shut down. There are no other windows: a request to detach a view fails.
///
/// A session of `host` that may send input can also stop the clock and move it
/// on with `ui_clock`, and change the size and scale of the main window with
/// `ui_resize`. The clock runs again when that session closes.
///
/// The caller still shuts the runtime down. A custom host reads
/// [`HostIntegration::take_shutdown_errors`] afterwards.
///
/// [`ToolClient::request_close`]: crate::ToolClient::request_close
///
/// # Errors
/// A flush that fails does not end the loop, since a tool gets its error in the
/// answer and can look at what is left. The first such error is returned when
/// the loop ends.
pub fn run_headless(ui: &mut Runtime, host: &ToolHost) -> Result<(), RuntimeError> {
    let wake = Arc::new(Wake::default());
    let deliver = wake.clone();
    ui.set_wake_delivery(move || {
        deliver.set();
        true
    });
    ui.set_capture_support(true);
    let control = host.control();
    control.state().wake = Some(wake.clone());
    let _obeying = Obeying(control);
    let clock = Clock {
        set: ui.now(),
        running: Some(Instant::now()),
    };
    let mut headless = Headless {
        ui,
        renderer: CpuRenderer::new(),
        clock,
        first_error: None,
    };
    while !headless.ui.is_closed() {
        let (closed, flushed) = headless.turn()?;
        if closed || headless.obey(control)? {
            break;
        }
        let ui = &headless.ui;
        let limit = if flushed.is_err() {
            Some(RETRY)
        } else if ui.has_presentation_requests() || ui.has_command_requests() {
            Some(Duration::ZERO)
        } else {
            ui.application_deadline()
                .and_then(|due| headless.clock.until(due))
        };
        wake.wait(limit);
    }
    headless.first_error.map_or(Ok(()), Err)
}

/// Answers what only a host with windows could do. Returns whether the main
/// window closed.
fn answer_window_requests(ui: &mut Runtime) -> Result<bool, RuntimeError> {
    if ui.is_closed() {
        return Ok(true);
    }
    let main = ui.primary_window();
    let mut closed = false;
    for request in ui.take_presentation_requests()? {
        let status = match request.action() {
            PresentationAction::Close(window) if *window == main => {
                closed = true;
                PresentationStatus::Closed
            }
            PresentationAction::Close(_) => PresentationStatus::CloseRejected,
            PresentationAction::Retitle { window, .. } => {
                PresentationStatus::Presented(window.clone())
            }
            PresentationAction::Activate(window) => {
                PresentationStatus::ActivationUnsupported(window.clone())
            }
            PresentationAction::Detach { .. } => PresentationStatus::Failed(WindowError::Creation(
                "a headless application has no other windows".into(),
            )),
            _ => PresentationStatus::Failed(WindowError::Cancelled),
        };
        request.complete(status)?;
    }
    Ok(closed)
}
