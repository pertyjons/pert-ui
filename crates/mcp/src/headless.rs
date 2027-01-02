//! An event loop for an application without windows.

use crate::{ToolError, ToolHost, session::SessionShared, ticket::Ticket};
use pert_ui::{
    PresentationAction, PresentationStatus, Runtime, RuntimeError, Viewport, WindowError,
    cpu::CpuRenderer, host::HostIntegration,
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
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
    /// Nobody waits any more.
    ended: AtomicBool,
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
    /// Whether the clock was moved on as far as asked.
    pub(crate) complete: bool,
    pub(crate) paused: bool,
    pub(crate) viewport: Viewport,
}

struct Request {
    order: Order,
    ticket: Ticket,
    reply: Sender<Result<Obeyed, RuntimeError>>,
}

#[derive(Default)]
struct Loop {
    /// Wakes the loop, while one runs.
    wake: Option<Arc<Wake>>,
    requests: VecDeque<Request>,
    /// The open sessions that have stopped the clock, by their addresses.
    paused_by: Vec<usize>,
}

/// What tells an open session from the others.
fn address(session: &SessionShared) -> usize {
    std::ptr::from_ref(session) as usize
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
        ticket: Ticket,
    ) -> Result<Receiver<Result<Obeyed, RuntimeError>>, ToolError> {
        let (reply, answer) = channel();
        let mut state = self.state();
        let wake = state.wake.clone().ok_or(ToolError::Unsupported)?;
        // Callers give up while the loop is busy, and more come after them.
        state.requests.retain(|request| request.ticket.is_wanted());
        state.requests.push_back(Request {
            order,
            ticket,
            reply,
        });
        drop(state);
        wake.set();
        Ok(answer)
    }

    /// `None` when no loop of [`run_headless`] runs.
    pub(crate) fn is_paused(&self) -> Option<bool> {
        let state = self.state();
        state.wake.as_ref().map(|_| !state.paused_by.is_empty())
    }

    /// Stops the clock for `session`, or lets it run for everyone.
    fn pause(&self, paused: bool, session: &SessionShared) {
        let by = address(session);
        {
            let mut state = self.state();
            if !paused {
                state.paused_by.clear();
            } else if !state.paused_by.contains(&by) {
                state.paused_by.push(by);
            }
        }
        // One that closed before that did not find anything to release.
        if session.is_closed() {
            self.release(session);
        }
    }

    /// Lets the clock run again if only `session`, which has closed, had
    /// stopped it.
    pub(crate) fn release(&self, session: &SessionShared) {
        let ended = address(session);
        let mut state = self.state();
        let stopped = state.paused_by.len();
        state.paused_by.retain(|by| *by != ended);
        if state.paused_by.len() < stopped
            && let Some(wake) = &state.wake
        {
            wake.set();
        }
    }
}

/// Takes orders until the loop ends, however it ends.
struct Obeying<'a>(&'a Control);

impl Drop for Obeying<'_> {
    fn drop(&mut self) {
        // The requests that are left are dropped, which tells their callers.
        let ended = std::mem::take(&mut *self.0.state());
        if let Some(wake) = &ended.wake {
            wake.ended.store(true, Ordering::Release);
        }
    }
}

/// An interface without windows, and what keeps it going.
struct Headless<'a> {
    ui: &'a mut Runtime,
    renderer: CpuRenderer,
    clock: Clock,
    /// Whether the main window has been told that it is closed.
    closed: bool,
    first_error: Option<RuntimeError>,
}

/// The step of the clock while something wants every frame.
const FRAME: Duration = Duration::from_millis(16);
/// The most flushes at one time before the clock goes on.
const FOLLOW_UPS: usize = 8;

impl Headless<'_> {
    fn is_closed(&self) -> bool {
        self.closed || self.ui.is_closed()
    }

    /// The present time. The application can have flushed at a later one, which
    /// the clock then follows, since a runtime's time never goes back.
    fn now(&mut self) -> Duration {
        let now = self.clock.now();
        let flushed = self.ui.now();
        if flushed <= now {
            return now;
        }
        self.clock.set(flushed, self.clock.running.is_some());
        flushed
    }

    /// Flushes at the present time and does what a host with windows would.
    fn turn(&mut self) -> Result<(), RuntimeError> {
        let now = self.now();
        let flushed = self.ui.flush_windows(now).map(drop);
        self.renderer.serve_captures(self.ui);
        let answered = self.answer_window_requests();
        let done = flushed.and(answered);
        if let Err(error) = &done {
            self.first_error.get_or_insert_with(|| error.clone());
        }
        done
    }

    /// Answers what only a host with windows could do.
    fn answer_window_requests(&mut self) -> Result<(), RuntimeError> {
        if self.is_closed() {
            return Ok(());
        }
        let main = self.ui.primary_window();
        let mut done = Ok(());
        for request in self.ui.take_presentation_requests()? {
            let status = match request.action() {
                PresentationAction::Close(window) if *window == main => {
                    self.closed = true;
                    let left = self.leave();
                    done = done.and(left.clone());
                    match left {
                        Ok(()) => PresentationStatus::Closed,
                        // It ends all the same, and says what was not saved.
                        Err(error) => PresentationStatus::Failed(error.into()),
                    }
                }
                PresentationAction::Close(_) => PresentationStatus::CloseRejected,
                PresentationAction::Retitle { window, .. } => {
                    PresentationStatus::Presented(window.clone())
                }
                PresentationAction::Activate(window) => {
                    PresentationStatus::ActivationUnsupported(window.clone())
                }
                PresentationAction::Detach { .. } => PresentationStatus::Failed(
                    WindowError::Creation("a headless application has no other windows".into()),
                ),
                _ => PresentationStatus::Failed(WindowError::Cancelled),
            };
            done = done.and(request.complete(status));
        }
        done
    }

    /// Takes the focus from every editor, which saves its draft then.
    fn leave(&mut self) -> Result<(), RuntimeError> {
        let selected = self.ui.current_window();
        for window in self.ui.native_windows() {
            self.ui.select_window(&window)?;
            self.ui.clear_focus();
            self.ui.forget_suspended_focus();
        }
        self.ui.select_window(&selected)?;
        let now = self.now();
        self.ui.flush_windows(now).map(drop)
    }

    /// Whether something waits for another flush at the present time.
    fn is_due(&self) -> bool {
        let due = self.ui.application_deadline();
        self.ui.has_presentation_requests()
            || self.ui.has_command_requests()
            || due.is_some_and(|due| due <= self.ui.now())
    }

    /// Moves the clock on, flushing whenever something is due on the way, as if
    /// the time had passed. Stops early after `effort`, an error or a close, or
    /// when nobody waits any more, and then returns `false`.
    fn advance(
        &mut self,
        by: Duration,
        effort: Duration,
        ticket: &Ticket,
    ) -> Result<bool, RuntimeError> {
        let started = Instant::now();
        let mut now = self.now();
        let end = now.saturating_add(by);
        loop {
            self.clock.set(now, false);
            for _ in 0..FOLLOW_UPS {
                self.turn()?;
                if self.is_closed() || started.elapsed() >= effort || !ticket.is_wanted() {
                    return Ok(self.now() >= end);
                }
                if !self.is_due() {
                    break;
                }
            }
            now = self.now();
            if now >= end {
                return Ok(true);
            }
            now = match self.ui.application_deadline() {
                Some(due) if due > now => due.min(end),
                Some(_) => now.saturating_add(FRAME).min(end),
                None => end,
            };
        }
    }

    /// Runs `act` with the main window selected.
    fn in_main<T>(
        &mut self,
        act: impl FnOnce(&mut Runtime) -> Result<T, RuntimeError>,
    ) -> Result<T, RuntimeError> {
        let (main, selected) = (self.ui.primary_window(), self.ui.current_window());
        self.ui.select_window(&main)?;
        let done = act(self.ui);
        if self.ui.contains_window(&selected) {
            self.ui.select_window(&selected)?;
        }
        done
    }

    fn main_viewport(&mut self) -> Result<Viewport, RuntimeError> {
        self.in_main(|ui| Ok(ui.viewport()))
    }

    /// Sizes are before the user's zoom, as those of a window are.
    fn resize(
        &mut self,
        width: Option<f32>,
        height: Option<f32>,
        scale: Option<f64>,
    ) -> Result<(), RuntimeError> {
        self.in_main(|ui| {
            let zoom = ui.ui_settings().zoom()?.get();
            let shown = ui.viewport();
            let viewport = Viewport::new(
                width.unwrap_or(shown.width() * zoom as f32),
                height.unwrap_or(shown.height() * zoom as f32),
                scale.unwrap_or(shown.scale() / zoom),
            )?;
            ui.set_viewport(viewport)
        })?;
        self.turn()
    }

    /// Carries out what tools have asked for.
    fn obey(&mut self, control: &Control) {
        while !self.is_closed() {
            let (request, clock_runs) = {
                let mut state = control.state();
                (state.requests.pop_front(), state.paused_by.is_empty())
            };
            // The sessions that had stopped the clock may have closed.
            self.run_clock(clock_runs);
            let Some(request) = request else {
                return;
            };
            if !request.ticket.start() {
                continue;
            }
            let before = self.now();
            let done = self.carry_out(request.order, &request.ticket, control);
            let now = self.now();
            let viewport = self.main_viewport();
            let obeyed = done.and_then(|complete| {
                Ok(Obeyed {
                    now,
                    advanced: now.saturating_sub(before),
                    complete,
                    paused: self.clock.running.is_none(),
                    viewport: viewport?,
                })
            });
            request.ticket.finish();
            // Without a receiver, the caller has given up.
            let _ = request.reply.send(obeyed);
        }
    }

    /// Returns whether all of `order` was done.
    fn carry_out(
        &mut self,
        order: Order,
        ticket: &Ticket,
        control: &Control,
    ) -> Result<bool, RuntimeError> {
        match order {
            Order::Clock {
                paused,
                advance,
                effort,
            } => {
                if let Some(paused) = paused {
                    control.pause(paused, &ticket.session);
                }
                let done = if advance.is_zero() {
                    Ok(true)
                } else {
                    self.advance(advance, effort, ticket)
                };
                self.run_clock(control.is_paused() != Some(true));
                done
            }
            Order::Resize {
                width,
                height,
                scale,
            } => self.resize(width, height, scale).map(|()| true),
        }
    }

    fn run_clock(&mut self, run: bool) {
        if run != self.clock.running.is_some() {
            self.clock.set(self.clock.now(), run);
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
/// shut down. Closing takes the focus from an editor first, which saves its
/// draft as it does when a window closes. Nothing is left open for a draft that
/// cannot be saved, since nobody sees it: the loop ends and returns the error,
/// and the receipt of the request to close has failed. There are no other
/// windows, so a request to detach a view fails.
///
/// A session of `host` that may send input can also stop the clock and move it
/// on with `ui_clock`, and change the size and scale of the main window with
/// `ui_resize`. Any such session can let the clock run again, and it does so by
/// itself when every session that stopped it has closed.
///
/// The caller still shuts the runtime down. A custom host reads
/// [`HostIntegration::take_shutdown_errors`] afterwards.
///
/// [`ToolClient::request_close`]: crate::ToolClient::request_close
///
/// # Errors
/// [`RuntimeError::ForeignRuntime`], at once, when `host` is attached to another
/// runtime. A flush that fails does not end the loop, since a tool gets its
/// error in the answer and can look at what is left. The first such error is
/// returned when the loop ends.
pub fn run_headless(ui: &mut Runtime, host: &ToolHost) -> Result<(), RuntimeError> {
    host.check(ui)?;
    let wake = Arc::new(Wake::default());
    let deliver = wake.clone();
    ui.set_wake_delivery(move || {
        deliver.set();
        !deliver.ended.load(Ordering::Acquire)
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
        closed: false,
        first_error: None,
    };
    while !headless.is_closed() {
        let flushed = headless.turn();
        headless.obey(control);
        if headless.is_closed() {
            break;
        }
        // The application can have flushed at a later time.
        headless.now();
        let limit = if flushed.is_err() {
            Some(RETRY)
        } else if headless.is_due() {
            Some(Duration::ZERO)
        } else {
            let due = headless.ui.application_deadline();
            due.and_then(|due| headless.clock.until(due))
        };
        wake.wait(limit);
    }
    headless.first_error.map_or(Ok(()), Err)
}
