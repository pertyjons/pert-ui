//! An event loop for an application without windows.

use pert_ui::{
    PresentationAction, PresentationStatus, Runtime, RuntimeError, WindowError, cpu::CpuRenderer,
    host::HostIntegration,
};
use std::{
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// How long a failed flush waits before it is tried again without a wake.
const RETRY: Duration = Duration::from_millis(100);

/// Set by a wake from any thread, and waited for between flushes.
#[derive(Default)]
struct Wake {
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

/// Runs `ui` without windows until its main window is asked to close, and
/// serves captures with the CPU renderer.
///
/// Give the runtime a viewport and fonts, mount the interface and attach a
/// [`ToolHost`](crate::ToolHost) first. The loop follows the system's clock,
/// sleeps while nothing is due and is woken by calls from other threads. It
/// ends when the application or [`ToolClient::request_close`] closes the main
/// window, or when the runtime is shut down. There are no other windows: a
/// request to detach a view fails.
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
pub fn run_headless(ui: &mut Runtime) -> Result<(), RuntimeError> {
    let wake = Arc::new(Wake::default());
    let deliver = wake.clone();
    ui.set_wake_delivery(move || {
        deliver.set();
        true
    });
    ui.set_capture_support(true);
    let mut renderer = CpuRenderer::new();
    let mut first_error = None;
    let (started, offset) = (Instant::now(), ui.now());
    while !ui.is_closed() {
        let flushed = ui.flush_windows(offset + started.elapsed());
        renderer.serve_captures(ui);
        if answer_window_requests(ui)? {
            break;
        }
        let limit = match flushed {
            Err(error) => {
                first_error.get_or_insert(error);
                Some(RETRY)
            }
            Ok(_) if ui.has_presentation_requests() || ui.has_command_requests() => {
                Some(Duration::ZERO)
            }
            Ok(_) => ui
                .application_deadline()
                .map(|due| due.saturating_sub(offset + started.elapsed())),
        };
        wake.wait(limit);
    }
    first_error.map_or(Ok(()), Err)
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
